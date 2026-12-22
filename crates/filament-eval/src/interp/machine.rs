// SPDX-License-Identifier: AGPL-3.0-or-later
//! The explicit-frame machine: one [`Task`] per application, one heap work
//! stack and one heap value stack per task, and a [`Flow`] for each node step.
//!
//! A task never holds a borrowed checked node: it names its body by index (or
//! holds the checked expression it owns) and stores node ids, so it is `Send`
//! and survives the scheduler's suspension. A transition runs to the next
//! source application or to the end of the body; every step consumes one
//! checked node, so no yield bound is needed.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;

use filament_checked::CheckedBody;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::node::{CheckedNode, NodeId};
use filament_exact::{Outcome, SemanticStop, Stop as KernelStop, StorageLease, Undefined, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::loss::LocatedLoss;

use crate::body::{BodyFailure, ChildRequest, Transition, settle};
use crate::exec::Exec;
use crate::origins::{OriginScope, checked_location};
use crate::result::{Evaluation, FamilyOutcome};

use super::clause::{ClauseState, ClauseTask};
use super::dispatch;
use super::view::UnitView;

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
    /// The frame's storage on the pending budget: the high-water of its
    /// logical bytes, released with the frame.
    pub(crate) lease: Option<StorageLease>,
    /// The node whose source application the frame is suspended on, so a
    /// storage denial while its result is delivered stops at that node.
    pub(crate) call_node: Option<NodeId>,
}

impl State {
    /// The logical bytes of the work, value, slot and loss stacks.
    fn logical_bytes(&self) -> usize {
        self.work
            .len()
            .saturating_mul(mem::size_of::<Work>())
            .saturating_add(self.values.len().saturating_mul(mem::size_of::<Value>()))
            .saturating_add(
                self.slots
                    .len()
                    .saturating_mul(mem::size_of::<Option<Value>>()),
            )
            .saturating_add(
                self.losses
                    .len()
                    .saturating_mul(mem::size_of::<LocatedLoss>()),
            )
    }
}

/// The saved frame of one interpreted application, between transitions.
pub struct Task {
    pub(crate) source: Source,
    pub(crate) state: State,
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
    /// The frame ends without a value.
    Stop(Stop),
}

/// The borrowed view of one frame that a node step reads and writes.
pub(crate) struct Machine<'m, 'e> {
    /// The body the frame's node ids index.
    pub(crate) body: &'m CheckedBody,
    /// The checked views of the package that declares this body.
    pub(crate) unit: UnitView<'m>,
    pub(crate) state: &'m mut State,
    pub(crate) exec: &'m mut Exec<'e>,
    /// The origin scope the body's nodes are located in.
    pub(crate) scope: OriginScope,
    /// The first pending-storage denial of the dispatch in progress.
    pub(crate) denied: Option<KernelStop>,
    /// The clause context, present only in a clause entry.
    pub(crate) clause: Option<&'m mut ClauseState>,
}

impl Machine<'_, '_> {
    /// Schedule `node` at `phase`, to run after everything scheduled later.
    pub(crate) fn schedule(&mut self, node: NodeId, phase: u32) {
        if self.reserve(mem::size_of::<Work>()) {
            self.state.work.push(Work { node, phase });
        }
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
        if self.reserve(mem::size_of::<Value>()) {
            self.state.values.push(value);
        }
    }

    /// Record the loss of the operation at the current node.
    pub(crate) fn push_loss(&mut self, loss: LocatedLoss) {
        if self.reserve(mem::size_of::<LocatedLoss>()) {
            self.state.losses.push(loss);
        }
    }

    /// Make the frame's pending-storage lease cover its logical bytes and
    /// `extra` more, before the stacks grow. A denial is kept as this
    /// dispatch's stop and the growth does not happen.
    pub(crate) fn reserve(&mut self, extra: usize) -> bool {
        if self.denied.is_some() {
            return false;
        }
        let need =
            u64::try_from(self.state.logical_bytes().saturating_add(extra)).unwrap_or(u64::MAX);
        let granted = match &mut self.state.lease {
            Some(lease) if lease.bytes() >= need => return true,
            Some(lease) => lease.resize(need),
            None => self.exec.pending().reserve(need).map(|lease| {
                self.state.lease = Some(lease);
            }),
        };
        match granted {
            Ok(()) => true,
            Err(stop) => {
                self.denied = Some(stop);
                false
            }
        }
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
    pub(crate) fn read_slot(&self, slot: usize) -> Result<Outcome<Value>, InternalFault> {
        let value = self
            .state
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or_else(|| fault("unbound-slot"))?;
        Ok(self.copy(value))
    }

    /// An owned copy of `value` under this application's bounds and storage.
    pub(crate) fn copy(&self, value: &Value) -> Outcome<Value> {
        match self.duplicate(value) {
            Ok(copy) => Outcome::Completed(copy),
            Err(stop) => Outcome::Stopped(stop),
        }
    }

    /// An owned copy of `value`, or the kernel stop that denied it.
    pub(crate) fn duplicate(&self, value: &Value) -> Result<Value, KernelStop> {
        value.checked_copy(self.exec.bounds(), self.exec.builder())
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

/// The kernel outcome of an operation that has no value: `reason` is undefined.
pub(crate) fn undefined(reason: Undefined) -> Outcome<Value> {
    Outcome::Stopped(KernelStop::Semantic(SemanticStop::Undefined(reason)))
}

/// The kernel outcome with its completed value mapped, every other arm kept.
pub(crate) fn map_outcome<T>(outcome: Outcome<T>, map: impl FnOnce(T) -> Value) -> Outcome<Value> {
    match outcome {
        Outcome::Completed(value) => Outcome::Completed(map(value)),
        Outcome::Stopped(stop) => Outcome::Stopped(stop),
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
            if machine.reserve(losses.len().saturating_mul(mem::size_of::<LocatedLoss>())) {
                machine.state.losses.extend(losses);
            }
        }
        // A denied delivery ends the frame at the node that made the call,
        // whether or not any work is left.
        if let Some(reason) = machine.denied.take() {
            let Some(call) = machine.state.call_node.take() else {
                return Err(fault("delivery-without-call-node").into());
            };
            let node = machine.body.node(call);
            let Flow::Stop(ended) = stopped(node, reason) else {
                return Err(fault("stopped-flow-expected").into());
            };
            return end_frame(machine, node, ended);
        }
        machine.state.call_node = None;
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
                stop: None,
                peak_live_occurrences: 0,
            }));
        };
        let node = body.node(work.node);
        let flow = match dispatch_at(machine, node, work.phase) {
            Ok(flow) => flow,
            Err(failure) => match machine.denied.take() {
                Some(stop) => stopped(node, stop),
                None => return Err(failure),
            },
        };
        match flow {
            Flow::Continue => {}
            Flow::Call(request) => {
                let site = checked_location(
                    machine.exec.origins(),
                    machine.scope,
                    node,
                    machine.exec.entry_bounds(),
                    machine.exec.builder(),
                );
                machine.exec.set_call_site(site);
                machine.state.call_node = Some(work.node);
                return Ok(Transition::Call(request));
            }
            Flow::Stop(ended) => return end_frame(machine, node, ended),
        }
    }
}

/// End the frame at `node` with its stop and the stop record. The checked
/// location is resolved under the entry bounds: a tripped cancel must not
/// hide the location of the stop it caused.
fn end_frame(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    Stop { outcome, location }: Stop,
) -> Result<Transition, BodyFailure> {
    let outcome = match outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(stop)) => {
            FamilyOutcome::Evaluated(Outcome::Stopped(settle(stop)?))
        }
        other => other,
    };
    let at = checked_location(
        machine.exec.origins(),
        machine.scope,
        node,
        machine.exec.entry_bounds(),
        machine.exec.builder(),
    );
    let stop_record = match &outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(stop)) => {
            machine.exec.stop_record(stop.clone(), at)
        }
        _ => None,
    };
    Ok(Transition::Done(Evaluation {
        outcome,
        location: Some(location),
        losses: Vec::new(),
        stop: stop_record.map(alloc::boxed::Box::new),
        peak_live_occurrences: 0,
    }))
}

/// One dispatch of `node`: take its number, stop at it when a replay asks to,
/// poll cancellation, admit the storage the stacks need, then run the step.
/// A stop raised by any of these, or by the step's own growth, ends the frame
/// at `node`.
fn dispatch_at(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, BodyFailure> {
    if let Err(stop) = machine.exec.begin_dispatch() {
        return Ok(stopped(node, stop));
    }
    if !machine.reserve(0) {
        if let Some(stop) = machine.denied.take() {
            return Ok(stopped(node, stop));
        }
    }
    let flow = dispatch::step(machine, node, phase)?;
    match machine.denied.take() {
        Some(stop) => Ok(stopped(node, stop)),
        None => Ok(flow),
    }
}

/// End the frame at `node` with the kernel stop `stop`.
fn stopped(node: CheckedNode<'_>, reason: KernelStop) -> Flow {
    stop(node, Outcome::Stopped(reason))
}

/// An owned copy of a value, or the frame ends with the stop that denied it.
macro_rules! copied {
    ($machine:expr, $node:expr, $value:expr) => {
        match $machine.duplicate($value) {
            Ok(copy) => copy,
            Err(stop) => return Ok($machine.finish($node, Outcome::Stopped(stop))),
        }
    };
}
pub(crate) use copied;

/// The value of a kernel call that may stop, or the frame ends with that stop.
/// For a function that returns `Result<Flow, InternalFault>`.
macro_rules! or_stop {
    ($machine:expr, $node:expr, $call:expr) => {
        match $call {
            Ok(value) => value,
            Err(stop) => return Ok($machine.finish($node, Outcome::Stopped(stop))),
        }
    };
}
pub(crate) use or_stop;
