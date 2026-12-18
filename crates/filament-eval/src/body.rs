// SPDX-License-Identifier: AGPL-3.0-or-later
//! The resumable body contract: how a registered host body, and an
//! interpreted frame, run one finite transition at a time and hand every
//! nested application to the scheduler.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::size_of;

use filament_exact::accounting_v2::{Cursor, EventDescriptor};
use filament_exact::{Cancel, CancelCause, Location, NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{EnvironmentFailure, EnvironmentLimitKind};

use crate::accounting::AccountingStop;
use crate::result::Evaluation;
use crate::LiveContext;

/// A failure returned by a checked body while it is producing one transition.
///
/// FSV environment failures remain distinct from faults in the body's own
/// invariants. The cancellation snapshot is populated only for a `WorkUnits`
/// limit and only when the exact cancellation handle used by that FSV
/// operation reports that a charge saw its cancellation.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum BodyFailure {
    /// Type-environment construction or membership failed in FSV.
    #[error("FSV type environment failed: {failure:?}")]
    FsvEnvironment {
        /// The unchanged FSV failure and its full payload.
        failure: EnvironmentFailure,
        /// The exact cancellation observed by the FSV operation, if any.
        cancellation: Option<CancelCause>,
    },
    /// A genuine invariant fault in the body implementation.
    #[error("internal fault in {}: {}", .0.stage(), .0.invariant())]
    Fault(InternalFault),
}

impl BodyFailure {
    /// Preserve a FSV failure and snapshot cancellation from the same handle
    /// used by the failed operation. Cancellation is meaningful only when a
    /// `WorkUnits` limit was reached; other limit kinds and failure variants
    /// carry no cancellation cause.
    #[must_use]
    pub fn fsv_environment(failure: EnvironmentFailure, cancel: Option<&Cancel>) -> Self {
        let cancellation = match &failure {
            EnvironmentFailure::Limit(limit) if limit.kind() == EnvironmentLimitKind::WorkUnits => {
                cancel.and_then(Cancel::tripped)
            }
            EnvironmentFailure::Limit(_)
            | EnvironmentFailure::Refused(_)
            | EnvironmentFailure::Allocation(_)
            | EnvironmentFailure::Capacity(_) => None,
        };
        Self::FsvEnvironment {
            failure,
            cancellation,
        }
    }
}

impl From<InternalFault> for BodyFailure {
    fn from(fault: InternalFault) -> Self {
        Self::Fault(fault)
    }
}

/// A body's request that the scheduler apply a callee.
///
/// The requesting body is suspended with its saved state as the continuation.
/// The scheduler validates the request, grants `function.call`, runs the
/// callee, and delivers the callee's [`Evaluation`] to that body as
/// [`Resume::Child`] exactly once.
#[derive(Clone, Debug)]
pub struct ChildRequest {
    /// The exact admitted callee, by its kernel node key.
    pub callee: NodeKey,
    /// The completed arguments, in declared parameter order.
    pub arguments: Vec<Value>,
    /// The call site, where a denied grant for this application is located.
    pub site: Location,
}

/// What a body is resumed with.
#[derive(Debug)]
pub enum Resume {
    /// The first resume of a registered host body: the completed arguments
    /// the scheduler admitted for its call.
    Start(Vec<Value>),
    /// The body yielded with [`Transition::Continue`] and is scheduled
    /// again with nothing new to deliver.
    Again,
    /// The matching child's evaluation, delivered once.
    Child(Box<Evaluation>),
}

/// What one finite body transition decided. The body has committed its state
/// before returning this.
#[derive(Debug)]
pub enum Transition {
    /// Still runnable: a scheduling boundary. It is not an outcome, a value or
    /// a charge point.
    Continue,
    /// Apply a callee and resume this body with its evaluation.
    Call(ChildRequest),
    /// This body's application is complete.
    Done(Evaluation),
    /// The accounting stream stopped. Release suspended frames without
    /// executing any further continuation or delivering a partial value.
    Stopped(Box<AccountingStop>),
}

/// The source from which the adapter derives a retained allocation bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundBasis {
    /// A fixed allocation count in the adapter's representation.
    FixedLayout,
    /// A bound derived from the admitted checked body's structure.
    CheckedBody,
    /// A bound derived from the reference cursor over the checked body.
    ReferenceCursor,
    /// A storage bound derived from another caller-configured limit.
    CallerLimit(&'static str),
}

/// One retained allocation's proven capacity and concrete element layout.
/// Capacity includes unused entries and overlapping growth allocations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackingBound {
    entries: usize,
    entry_bytes: usize,
    basis: BoundBasis,
}

impl BackingBound {
    /// Describe an allocation using its actual element type and the capacity
    /// proved for the named source. The adapter must demonstrate this bound
    /// over all of its reachable continuations as part of qualification.
    pub const fn array<T>(entries: usize, basis: BoundBasis) -> Self {
        Self {
            entries,
            entry_bytes: size_of::<T>(),
            basis,
        }
    }

    /// Bytes required for the declared capacity, if representable.
    pub const fn bytes(self) -> Option<usize> {
        if let BoundBasis::CallerLimit(setting) = self.basis {
            if setting.is_empty() {
                return None;
            }
        }
        self.entries.checked_mul(self.entry_bytes)
    }
}

/// The derived heap bound H. Each category accounts for its own retained
/// backing, including excess capacity and transient growth overlap. Payload
/// and slots attributed to separately admitted storage are excluded here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeapBound {
    /// All work-stack backing retained across suspension.
    pub work_stack: BackingBound,
    /// Value-stack backing beyond entries already covered by a paid span or
    /// live occurrence, including spare capacity and growth overlap.
    pub value_stack_extra: BackingBound,
    /// All loss-stack backing not attributed to another admitted payload.
    pub loss_stack: BackingBound,
    /// Additional retained allocations, such as boxed state, read maps,
    /// anchors, captured backing and spare slot capacity.
    pub retained: Vec<BackingBound>,
    /// Owned backing of a pending child evaluation, throughout delivery.
    /// The scheduler accounts for the evaluation's boxed inline payload
    /// separately at the actual target size.
    pub pending_child_backing: Vec<BackingBound>,
}

impl HeapBound {
    /// Sum the independently derived backing capacities and the pending
    /// child's inline box. Overflow refuses the declaration at preflight.
    pub fn bytes(&self) -> Option<usize> {
        let stack_bytes = self
            .work_stack
            .bytes()?
            .checked_add(self.value_stack_extra.bytes()?)?
            .checked_add(self.loss_stack.bytes()?)?;
        self.retained
            .iter()
            .chain(&self.pending_child_backing)
            .try_fold(
                stack_bytes.checked_add(size_of::<Evaluation>())?,
                |total, bound| total.checked_add(bound.bytes()?),
            )
    }
}

/// Auditable upper bound for the continuation retained across a scheduler
/// suspension. An adapter returns a declaration only when it has established
/// the component bounds against its checked plan and representation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContinuationFootprint {
    /// Physical inline bytes for the concrete task or host body.
    pub continuation_bytes: usize,
    /// Proven allocation bounds giving the owned heap allowance H.
    pub heap: HeapBound,
    /// Maximum checked work entries retained by the continuation.
    pub work_items: usize,
    /// Maximum operand/value entries retained by the continuation.
    pub value_entries: usize,
    /// Maximum located loss records retained by the continuation.
    pub loss_records: usize,
    /// Maximum pending call arguments.
    pub pending_arity: usize,
    /// Total declared binding slots, including empty slots and every distinct
    /// retained binding array. Excess capacity and growth overlap belong to H.
    pub binding_slots: usize,
}

impl ContinuationFootprint {
    /// Check the component bounds and require representable layout arithmetic.
    /// A verified heap allowance is derived from the named allocations; the
    /// declaration cannot supply an independent, unconstrained byte total.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.work_items <= self.heap.work_stack.entries
            && self.loss_records <= self.heap.loss_stack.entries
            && self.value_entries.checked_mul(size_of::<Value>()).is_some()
            && self.pending_arity.checked_mul(size_of::<Value>()).is_some()
            && self
                .binding_slots
                .checked_mul(size_of::<Option<Value>>())
                .is_some()
            && self
                .heap
                .bytes()
                .and_then(|heap| heap.checked_add(self.continuation_bytes))
                .is_some()
    }
}

/// The invocation state of one call of a registered host body.
///
/// A body must hand every governed nested application to the scheduler by
/// returning [`Transition::Call`]; it must never enter an evaluator
/// recursively to obtain a child's value. Each transition's local host work
/// must terminate; arbitrary host recursion or blocking I/O is outside the
/// checked evaluation contract.
///
/// A body receives the caller's exclusive cursor for the session's one
/// accounting stream. Failures constructing or querying a FSV type
/// environment are returned as [`BodyFailure::FsvEnvironment`]; they must not
/// be converted to a completed value or an internal fault. Only a broken body
/// invariant is [`BodyFailure::Fault`].
pub trait Body: Send {
    /// Run one finite transition under the application's live-occurrence
    /// count and limit.
    /// Every grant fixes the next pending checked continuation or settlement
    /// descriptor. Return [`Transition::Stopped`] when accounting stops.
    ///
    /// # Errors
    ///
    /// A typed FSV environment failure or a broken invariant of the body.
    fn resume(
        &mut self,
        input: Resume,
        context: &mut LiveContext,
        cursor: &mut Cursor<'_>,
    ) -> Result<Transition, BodyFailure>;
}

/// Supplies fresh invocation state for each call of a registered callable.
///
/// A factory is stored at registration and invoked only when the scheduler
/// applies its callable, once per call.
pub trait BodyFactory: Send + Sync {
    /// The fixed next pending event after the application grant, known
    /// before constructing the body. For a body with no further grants this
    /// is its settlement boundary; for data-dependent work it is the static
    /// continuation at the call boundary.
    fn first_pending(&self, call_site: &Location, ordinal: u64) -> EventDescriptor;

    /// The fresh invocation state of one call.
    fn begin(&self) -> Box<dyn Body>;

    /// The maximum saved footprint of every body this factory can produce.
    /// The adapter returns `None` if its bounds are missing or unproved,
    /// which refuses preflight before the factory is invoked.
    fn continuation_footprint(&self) -> Option<ContinuationFootprint> {
        None
    }
}
