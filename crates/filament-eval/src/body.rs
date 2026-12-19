// SPDX-License-Identifier: AGPL-3.0-or-later
//! The resumable body contract: how a registered host body, and an
//! interpreted frame, run one finite transition at a time and hand every
//! nested application to the scheduler.

use alloc::boxed::Box;
use alloc::vec::Vec;

use filament_exact::{Needed, NodeKey, PhysicalStop, Stop, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{EnvironmentError, EnvironmentFailure};
use filament_semantic_value::location::ExpressionLocation;

use crate::exec::Exec;
use crate::result::Evaluation;
use crate::LiveContext;

/// A failure returned by a checked body while it is producing one transition.
///
/// Only a failure that is not an outcome is an `Err`. A cancellation, a value
/// limit, a semantic stop or a storage bound is a located stop the body
/// returns through [`Transition::Done`] (see [`settle`]).
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum BodyFailure {
    /// A refusal or structural ceiling of a FSV type environment.
    #[error("FSV type environment failed: {failure:?}")]
    FsvEnvironment {
        /// The unchanged FSV failure and its full payload.
        failure: EnvironmentFailure,
    },
    /// The allocator denied a representable request.
    #[error("the allocator denied {requested_bytes} bytes")]
    Allocation {
        /// Size in bytes of the failed allocation.
        requested_bytes: usize,
    },
    /// A requested size or layout cannot be represented.
    #[error("a requested size is not representable: {requested:?}")]
    Capacity {
        /// Needed bytes if representable.
        requested: Needed,
    },
    /// A genuine invariant fault in the body implementation.
    #[error("internal fault in {}: {}", .0.stage(), .0.invariant())]
    Fault(InternalFault),
}

impl From<InternalFault> for BodyFailure {
    fn from(fault: InternalFault) -> Self {
        Self::Fault(fault)
    }
}

/// The one mapping from a kernel or environment stop to a route.
///
/// An allocator denial and an unrepresentable size are not outcomes: they are
/// the matching [`BodyFailure`]. Every other stop (cancellation, a value
/// limit, a semantic stop, a storage bound) is returned for the body to end
/// its application with, through [`Transition::Done`], as a located stop.
///
/// # Errors
///
/// [`BodyFailure::Allocation`] or [`BodyFailure::Capacity`].
pub fn settle(stop: Stop) -> Result<Stop, BodyFailure> {
    match stop {
        Stop::Physical(PhysicalStop::Allocation { requested_bytes }) => {
            Err(BodyFailure::Allocation { requested_bytes })
        }
        Stop::Physical(PhysicalStop::Capacity { requested }) => {
            Err(BodyFailure::Capacity { requested })
        }
        other => Ok(other),
    }
}

/// [`settle`] for the result of a FSV environment operation: a failure that is
/// not a stop is a [`BodyFailure::FsvEnvironment`].
///
/// # Errors
///
/// The body failure the error is, or that its stop settles to.
pub fn settle_environment(error: EnvironmentError) -> Result<Stop, BodyFailure> {
    match error {
        EnvironmentError::Failure(failure) => Err(BodyFailure::FsvEnvironment { failure }),
        EnvironmentError::Stopped(stop) => settle(stop),
    }
}

/// A body's request that the scheduler apply a callee.
///
/// The requesting body is suspended with its saved state as the continuation.
/// The scheduler validates the request, admits its frame, runs the callee, and
/// delivers the callee's [`Evaluation`] to that body as [`Resume::Child`]
/// exactly once.
#[derive(Clone, Debug)]
pub struct ChildRequest {
    /// The exact admitted callee, by its kernel node key.
    pub callee: NodeKey,
    /// The completed arguments, in declared parameter order.
    pub arguments: Vec<Value>,
    /// The call site, where a refused entry of this application is located.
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
    /// Still runnable: a scheduling boundary. It is not an outcome or a value.
    Continue,
    /// Apply a callee and resume this body with its evaluation.
    Call(ChildRequest),
    /// This body's application is complete.
    Done(Evaluation),
}

/// The invocation state of one call of a registered host body.
///
/// A body must hand every governed nested application to the scheduler by
/// returning [`Transition::Call`]; it must never enter an evaluator
/// recursively to obtain a child's value. Each transition's local host work
/// must terminate; arbitrary host recursion or blocking I/O is outside the
/// checked evaluation contract.
///
/// The `exec` is the execution's one context, lent for this transition. A body
/// runs its kernel work under `exec.bounds()` and `exec.builder()`, and ends its
/// application with a stop an operation returned by passing it to [`settle`] and
/// returning the result through [`Transition::Done`] as a located evaluation.
/// A failure constructing or querying a FSV type environment goes through
/// [`settle_environment`]; it must not be converted to a completed value or an
/// internal fault. Only a broken body invariant is [`BodyFailure::Fault`].
pub trait Body: Send {
    /// Run one finite transition under the application's live-occurrence
    /// count and limit.
    ///
    /// # Errors
    ///
    /// A typed FSV environment failure or a broken invariant of the body.
    fn resume(
        &mut self,
        input: Resume,
        context: &mut LiveContext,
        exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure>;
}

/// Supplies fresh invocation state for each call of a registered callable.
///
/// A factory is stored at registration and invoked only when the scheduler
/// applies its callable, once per call.
pub trait BodyFactory: Send + Sync {
    /// The fresh invocation state of one call.
    fn begin(&self) -> Box<dyn Body>;
}
