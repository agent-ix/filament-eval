// SPDX-License-Identifier: AGPL-3.0-or-later
//! The explicit-frame machine: one [`Task`] per application, one heap work
//! stack and one heap value stack per task, and a [`Flow`] for each node step.
//!
//! A task never holds a borrowed checked node: it names its body by index (or
//! holds the checked expression it owns) and stores node ids, so it is `Send`
//! and survives the scheduler's suspension. A transition runs to the next
//! source application or to the end of the body; every step consumes one
//! checked node or one metered charge, so no yield bound is needed.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use filament_checked::CheckedBody;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::node::{CheckedNode, NodeId};
use filament_exact::accounting_v2::{
    AdmissionResult, Cursor, EventDescriptor, EventKind, EventLocus, PreflightStop, SizeIncrement,
};
use filament_exact::{LimitKind, Location, Outcome, Reservation, ReservationDenied, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::loss::LocatedLoss;

use crate::accounting::{self, AccountingStop, PaidSpan};
use crate::body::{BodyFailure, ChildRequest, Transition};
use crate::origins::{CheckedOrigin, CheckedOrigins};
use crate::result::{Evaluation, FamilyOutcome};

use super::clause::{ClauseState, ClauseTask};
use super::dispatch;
use super::view::UnitView;

/// Exact's native allocation hook. FSL has no runtime byte cap: the shared
/// Cursor accounts logical work, while the allocator reports physical
/// failures through Exact's result type.
pub(crate) struct Permit;

impl Reservation for Permit {
    fn reserve(&mut self, _bytes: usize) -> Result<(), ReservationDenied> {
        Ok(())
    }
}

/// What a body was bound from.
pub(crate) enum Source {
    /// A function of the closure: its unit and its index in that unit.
    Function { unit: usize, function: usize },
    /// A checked expression of the root unit.
    Expression(Arc<CheckedExpression>),
    /// A clause entry (FR-406).
    Clause(ClauseTask),
}

/// One unevaluated step: the node, and the phase of its evaluation.
///
/// Phase 0 enters the node. A family chooses the meaning of every later phase
/// for its own nodes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Work {
    pub(crate) node: NodeId,
    pub(crate) phase: u32,
}

/// The mutable state of one frame.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) work: Vec<Work>,
    pub(crate) values: Vec<Value>,
    pub(crate) slots: Vec<Option<Value>>,
    pub(crate) losses: Vec<LocatedLoss>,
}

impl State {
    /// Allocate the fixed stacks at the checked-plan bound before execution.
    pub(crate) fn with_capacities(
        work_items: usize,
        value_items: usize,
        binding_slots: usize,
    ) -> Self {
        Self {
            work: Vec::with_capacity(work_items),
            values: Vec::with_capacity(value_items),
            slots: Vec::with_capacity(binding_slots),
            losses: Vec::new(),
        }
    }
}

/// The saved frame of one interpreted application, between transitions.
pub struct Task {
    pub(crate) source: Source,
    pub(crate) state: State,
    /// The admitted checked root, used as the terminal continuation anchor.
    pub(crate) root: Location,
}

/// A non-completed end of a frame, at the node it came from.
#[derive(Debug)]
pub(crate) struct Stop {
    pub(crate) outcome: FamilyOutcome<Value>,
    pub(crate) location: ExpressionLocation,
}

/// What one node step asks the machine to do next.
#[derive(Debug)]
pub(crate) enum Flow {
    /// The step updated the stacks; run the next step.
    Continue,
    /// A source application: the scheduler enters the callee, and the value
    /// it delivers is pushed on this frame's value stack.
    Call(ChildRequest),
    /// The shared accounting cursor stopped at the exact reached event.
    AccountingStop(Box<AccountingStop>),
    /// A semantic body operation failed without an accounting stop.
    Failed(BodyFailure),
    /// The frame ends without a value.
    Stop(Stop),
}

/// Preserve a Cursor preflight stop as the session's typed accounting result.
pub(super) fn stop_from_preflight(stop: PreflightStop, cursor: &Cursor<'_>) -> AccountingStop {
    match stop {
        PreflightStop::Cancelled(status) => AccountingStop::Cancelled {
            policy: status.policy,
            cause: status.cause,
            pending: cursor.pending().clone(),
            paid: status.paid,
        },
        PreflightStop::Denied(denial) => AccountingStop::Denied(denial),
        PreflightStop::Invalid(invalid) => AccountingStop::Invalid(invalid),
    }
}

/// Preserve a Cursor admission result as the session's typed accounting result.
pub(super) fn stop_from_admission(
    result: AdmissionResult,
    cursor: &Cursor<'_>,
) -> Result<(), AccountingStop> {
    match result {
        AdmissionResult::Granted(_) => Ok(()),
        AdmissionResult::Denied(denial) => Err(AccountingStop::Denied(denial)),
        AdmissionResult::Cancelled(status) => Err(AccountingStop::Cancelled {
            policy: status.policy,
            cause: status.cause,
            pending: cursor.pending().clone(),
            paid: status.paid,
        }),
        AdmissionResult::Invalid(invalid) => Err(AccountingStop::Invalid(invalid)),
    }
}

/// The borrowed view of one frame that a node step reads and writes.
pub(crate) struct Machine<'m, 'account> {
    /// The body the frame's node ids index.
    pub(crate) body: &'m CheckedBody,
    /// The checked views of the package that declares this body.
    pub(crate) unit: UnitView<'m>,
    pub(crate) state: &'m mut State,
    /// The admitted root occurrence for terminal continuation descriptors.
    pub(crate) root: &'m Location,
    /// The session's exclusive caller-owned accounting cursor.
    pub(crate) cursor: &'m mut Cursor<'account>,
    /// The checker-minted root whose occurrence scope authenticates this frame.
    pub(crate) origin: &'m CheckedOrigin,
    /// The paid ordinary span in this finite frame transition. A body-root
    /// entry and a resumption after a child both start empty.
    pub(crate) span: PaidSpan,
    /// The admitted checked occurrence source for this task's expression paths.
    pub(crate) origins: &'m dyn CheckedOrigins,
    /// The clause context, present only in a clause entry.
    pub(crate) clause: Option<&'m mut ClauseState>,
}

impl Machine<'_, '_> {
    /// Whether the next reached scalar action needs its span grant. The
    /// reference owner fixes the actual next descriptor before such a grant.
    pub(crate) const fn needs_span(&self) -> bool {
        self.span.needs_grant()
    }

    /// Admit a reached scalar action before performing it. Only a new span
    /// invokes the continuation producer; other actions within the same paid
    /// span add no W. The producer supplies the canonical fixed next slot.
    pub(crate) fn scalar_checkpoint(
        &mut self,
        site: Location,
        continuation: impl FnOnce(u64) -> EventDescriptor,
    ) -> Result<(), AccountingStop> {
        self.span.reach(self.cursor, site, continuation)
    }

    /// Record one reached scalar action, charging a span only when this frame
    /// has exhausted its 64-action quantum.
    pub(crate) fn scalar_action(
        &mut self,
        node: CheckedNode<'_>,
    ) -> Result<Option<Flow>, InternalFault> {
        let site = self.checked_location(node)?;
        let next = if self.needs_span() {
            let ordinal = match accounting::next_ordinal(self.cursor) {
                Ok(ordinal) => ordinal,
                Err(stop) => return Ok(Some(Flow::AccountingStop(Box::new(stop)))),
            };
            self.next_pending(ordinal)?
        } else {
            self.cursor.pending().clone()
        };
        match self.scalar_checkpoint(site, |_| next) {
            Ok(()) => Ok(None),
            Err(stop) => Ok(Some(Flow::AccountingStop(Box::new(stop)))),
        }
    }

    /// End a paid span before a reached branch or short-circuit decision,
    /// or before crossing another canonical checkpoint. This adds no event.
    pub(crate) fn end_span(&mut self) {
        self.span.end();
    }

    /// Grant the actual linked-entry selection before choosing the callee.
    /// The linked candidate count is the S gate; the selected application's
    /// separate call grant is owned by the Session.
    pub(crate) fn dispatch_checkpoint(
        &mut self,
        site: Location,
        linked_candidates: u64,
        next_pending: EventDescriptor,
    ) -> Result<(), AccountingStop> {
        self.end_span();
        accounting::grant_checkpoint(
            self.cursor,
            EventKind::Dispatch,
            site,
            next_pending,
            alloc::vec![SizeIncrement {
                kind: LimitKind::ValueOccurrences,
                amount: linked_candidates,
            }],
        )?;
        Ok(())
    }

    /// Grant one canonical collection visit before visiting the reached
    /// element, including a rejected filter item. A later scalar body starts
    /// a new span; no helper repeats the visit grant.
    pub(crate) fn collection_visit_checkpoint(
        &mut self,
        site: Location,
        next_pending: EventDescriptor,
    ) -> Result<(), AccountingStop> {
        self.end_span();
        accounting::grant_checkpoint(
            self.cursor,
            EventKind::CollectionVisit,
            site,
            next_pending,
            Vec::new(),
        )?;
        Ok(())
    }

    /// The fixed continuation after the current operation: the next checked
    /// work item, or the admitted root's settlement boundary when the frame
    /// has no more work.
    pub(crate) fn next_pending(&self, ordinal: u64) -> Result<EventDescriptor, InternalFault> {
        let locus = match self.state.work.last() {
            Some(work) => EventLocus::Checked(self.checked_location(self.body.node(work.node))?),
            None => EventLocus::Settlement(self.root.clone()),
        };
        Ok(EventDescriptor {
            kind: EventKind::Span,
            stream_ordinal: ordinal,
            phase_block: None,
            locus,
        })
    }

    /// The checked Exact location of the actual arena node and its selected
    /// expression occurrence, even when other records share the path.
    pub(crate) fn checked_location(
        &self,
        node: CheckedNode<'_>,
    ) -> Result<Location, InternalFault> {
        self.origin
            .location_of(self.origins, node)
            .ok_or_else(|| fault("checked-occurrence-absent-or-ambiguous"))
    }
    /// Schedule `node` at `phase`, to run after everything scheduled later.
    pub(crate) fn schedule(&mut self, node: NodeId, phase: u32) {
        self.state.work.push(Work { node, phase });
    }

    /// Schedule `node`'s own `phase`, then each operand in `operands` entered
    /// left to right, so the operands run first and their values lie on the
    /// value stack in operand order when `phase` runs.
    pub(crate) fn schedule_operands(
        &mut self,
        node: NodeId,
        phase: u32,
        operands: &[CheckedNode<'_>],
    ) {
        self.schedule(node, phase);
        for operand in operands.iter().rev() {
            self.schedule(operand.id(), 0);
        }
    }

    /// Push a completed value.
    pub(crate) fn push(&mut self, value: Value) {
        self.state.values.push(value);
    }

    /// Pop the most recent value.
    ///
    /// # Errors
    ///
    /// A broken invariant when the stack is empty.
    pub(crate) fn pop(&mut self) -> Result<Value, InternalFault> {
        self.state
            .values
            .pop()
            .ok_or_else(|| fault("value-stack-empty"))
    }

    /// Pop the `count` most recent values, in the order they were pushed.
    ///
    /// # Errors
    ///
    /// A broken invariant when fewer values are on the stack.
    pub(crate) fn pop_many(&mut self, count: usize) -> Result<Vec<Value>, InternalFault> {
        let at = self
            .state
            .values
            .len()
            .checked_sub(count)
            .ok_or_else(|| fault("value-stack-empty"))?;
        Ok(self.state.values.split_off(at))
    }

    /// The value in local `slot`.
    ///
    /// # Errors
    ///
    /// A broken invariant when the slot is outside the frame or unbound.
    pub(crate) fn read_slot(&self, slot: usize) -> Result<Value, InternalFault> {
        self.state
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .cloned()
            .ok_or_else(|| fault("unbound-slot"))
    }

    /// Bind local `slot` to `value`, returning what it held before.
    ///
    /// # Errors
    ///
    /// A broken invariant when the slot is outside the frame.
    pub(crate) fn bind_slot(
        &mut self,
        slot: usize,
        value: Option<Value>,
    ) -> Result<Option<Value>, InternalFault> {
        let held = self
            .state
            .slots
            .get_mut(slot)
            .ok_or_else(|| fault("slot-outside-frame"))?;
        Ok(core::mem::replace(held, value))
    }

    /// Finish `node` with a kernel outcome: a completed value is pushed, any
    /// other outcome ends the frame located at `node`.
    pub(crate) fn finish(&mut self, node: CheckedNode<'_>, outcome: Outcome<Value>) -> Flow {
        match outcome {
            Outcome::Completed(value) => {
                self.push(value);
                Flow::Continue
            }
            stopped => stop(node, stopped),
        }
    }
}

/// End the frame at `node` with a non-completed kernel `outcome`.
pub(crate) fn stop(node: CheckedNode<'_>, outcome: Outcome<Value>) -> Flow {
    Flow::Stop(Stop {
        outcome: FamilyOutcome::Evaluated(outcome),
        location: node.location().clone(),
    })
}

/// The kernel outcome with its completed value mapped, every other arm kept.
pub(crate) fn map_outcome<T>(outcome: Outcome<T>, map: impl FnOnce(T) -> Value) -> Outcome<Value> {
    match outcome {
        Outcome::Completed(value) => Outcome::Completed(map(value)),
        Outcome::Undefined(reason) => Outcome::Undefined(reason),
        Outcome::Refused(reason) => Outcome::Refused(reason),
        Outcome::Incomplete(record) => Outcome::Incomplete(record),
    }
}

/// A broken interpreter invariant.
pub(crate) fn fault(invariant: &'static str) -> InternalFault {
    InternalFault::new("filament-eval", invariant)
}

/// Run `machine` to the frame's next source application or to its end.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn run(
    machine: &mut Machine<'_, '_>,
    delivered: Option<Evaluation>,
) -> Result<Transition, BodyFailure> {
    if let Some(evaluation) = delivered {
        let completed = matches!(
            &evaluation.outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(_))
        );
        if !completed {
            // A non-completed child propagates unchanged, without a value.
            return Ok(Transition::Done(evaluation));
        }
        let Evaluation {
            outcome, losses, ..
        } = evaluation;
        if let FamilyOutcome::Evaluated(Outcome::Completed(value)) = outcome {
            machine.push(value);
            machine.state.losses.extend(losses);
        }
    }
    let body = machine.body;
    loop {
        let Some(work) = machine.state.work.pop() else {
            let value = machine.pop()?;
            let losses = core::mem::take(&mut machine.state.losses);
            return Ok(Transition::Done(Evaluation {
                outcome: FamilyOutcome::Evaluated(Outcome::Completed(value)),
                location: None,
                losses,
                frame_depth: 0,
                peak_live_occurrences: 0,
            }));
        };
        let node = body.node(work.node);
        match dispatch::step(machine, node, work.phase)? {
            Flow::Continue => {}
            Flow::Call(request) => return Ok(Transition::Call(request)),
            Flow::AccountingStop(stop) => return Ok(Transition::Stopped(stop)),
            Flow::Failed(failure) => return Err(failure),
            Flow::Stop(Stop { outcome, location }) => {
                return Ok(Transition::Done(Evaluation {
                    outcome,
                    location: Some(location),
                    losses: Vec::new(),
                    frame_depth: 0,
                    peak_live_occurrences: 0,
                }));
            }
        }
    }
}
