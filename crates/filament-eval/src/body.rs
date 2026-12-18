// SPDX-License-Identifier: AGPL-3.0-or-later
//! The resumable body contract: how a registered host body, and an
//! interpreted frame, run one finite transition at a time and hand every
//! nested application to the scheduler.

use alloc::boxed::Box;
use alloc::vec::Vec;

use filament_exact::accounting_v2::Cursor;
use filament_exact::{Cancel, CancelCause, Meter, NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{EnvironmentFailure, EnvironmentLimitKind};
use filament_semantic_value::location::ExpressionLocation;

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
/// The scheduler validates the request, charges `function.call`, runs the
/// callee, and delivers the callee's [`Evaluation`] to that body as
/// [`Resume::Child`] exactly once.
#[derive(Clone, Debug)]
pub struct ChildRequest {
    /// The exact admitted callee, by its kernel node key.
    pub callee: NodeKey,
    /// The completed arguments, in declared parameter order.
    pub arguments: Vec<Value>,
    /// The call site, where a denied charge for this application is located.
    pub site: ExpressionLocation,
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
}

/// Auditable upper bound for the continuation retained across a scheduler
/// suspension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContinuationFootprint {
    /// Physical inline bytes for the concrete task or host body.
    pub continuation_bytes: usize,
    /// H: all owned continuation backing, including captures and boxed state.
    pub heap_bytes: usize,
    /// Maximum checked work entries retained by the continuation.
    pub work_items: usize,
    /// Maximum operand/value entries retained by the continuation.
    pub value_entries: usize,
    /// Maximum located loss records retained by the continuation.
    pub loss_records: usize,
    /// Maximum pending call arguments.
    pub pending_arity: usize,
    /// Maximum declared binding slots.
    pub binding_slots: usize,
}

impl ContinuationFootprint {
    /// Whether this declaration names a concrete inline representation.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.continuation_bytes > 0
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
/// The v1 [`Body::resume`] method receives the session's meter. V2 bodies use
/// [`Body::resume_v2`] instead and receive the caller's exclusive cursor.
/// Failures constructing or querying a FSV type environment are returned as
/// [`BodyFailure::FsvEnvironment`]; they must not be converted to a completed
/// value or an internal fault. Only a broken body invariant is
/// [`BodyFailure::Fault`].
pub trait Body: Send {
    /// Run one finite v1 transition under the application's live-occurrence
    /// count and limit, with the v1 session meter.
    ///
    /// # Errors
    ///
    /// A typed FSV environment failure or a broken invariant of the body.
    fn resume(
        &mut self,
        input: Resume,
        context: &mut LiveContext,
        meter: &mut Meter,
    ) -> Result<Transition, BodyFailure>;

    /// Run one finite transition under the selected v2 account.
    ///
    /// This separate v2-only boundary receives the caller's exclusive cursor
    /// and no v1 meter. Implementations that support v2 override this method;
    /// the default keeps existing v1-only bodies source-compatible and
    /// refuses to execute them under v2.
    ///
    /// # Errors
    ///
    /// A typed FSV environment failure or a broken invariant, including a
    /// body without a v2 transition.
    fn resume_v2(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        _cursor: &mut Cursor<'_>,
    ) -> Result<Transition, BodyFailure> {
        Err(BodyFailure::Fault(InternalFault::new(
            "filament-eval",
            "v2-body-transition-unavailable",
        )))
    }
}

/// Supplies fresh invocation state for each call of a registered callable.
///
/// A factory is stored at registration and invoked only when the scheduler
/// applies its callable, once per call.
pub trait BodyFactory: Send + Sync {
    /// The fresh invocation state of one call.
    fn begin(&self) -> Box<dyn Body>;

    /// The maximum saved footprint of every body this factory can produce.
    /// `None` means the continuation is undeclared and blocks v2 preflight.
    fn continuation_footprint(&self) -> Option<ContinuationFootprint> {
        None
    }
}
