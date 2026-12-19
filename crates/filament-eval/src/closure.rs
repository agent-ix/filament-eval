// SPDX-License-Identifier: AGPL-3.0-or-later
//! The contract an evaluator implementation supplies for one checked closure.

use alloc::vec::Vec;

use filament_exact::{NodeKey, Stop, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::EnvironmentFailure;
use filament_semantic_value::location::ExpressionLocation;

use crate::body::{BodyFailure, Transition};
use crate::exec::Exec;
use crate::result::{CallFailure, Evaluation};
use crate::signature::Signature;
use crate::LiveContext;

/// Why a body's nested request failed validation (FR-262).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RequestRefusal {
    /// The callee is not admitted, the argument count differs from its
    /// parameter count, or an argument is not a member of its parameter's
    /// type: a broken body. The session ends as a `CallFailure::Fault`.
    NotAdmitted,
    /// A membership check stopped: cancellation, a value limit, a storage
    /// bound or an allocator denial. A cancellation, value limit or storage
    /// bound is a located stop of the application; an allocator denial or an
    /// unrepresentable size ends the session as [`CallFailure::Storage`] with
    /// this parameter index.
    Stopped {
        /// The index of the callee's parameter.
        parameter: usize,
        /// The stop, unchanged.
        stop: Stop,
    },
    /// A membership check reached a structural ceiling or a refusal of the
    /// type environment. The session ends as a [`CallFailure::Body`] carrying
    /// [`crate::BodyFailure::FsvEnvironment`].
    Environment(EnvironmentFailure),
}

/// One checked closure, as an evaluator implementation exposes it to the
/// leaf: the callables its checker admitted, and the interpreted
/// transitions of their bodies.
///
/// The leaf reads the closure only through this trait. It names no checker,
/// package or model type: the checked-expression input, the admitted object
/// environment and the saved state of an interpreted frame are types the
/// implementation chooses, and the leaf moves them without inspecting them.
/// A callable is identified by the structural [`NodeKey`] the checker admitted
/// for it; the leaf resolves no name.
pub trait CheckedClosure {
    /// A checked expression the closure can evaluate with parameters.
    type Expression;
    /// The admitted object environment of an application.
    type Environment;
    /// The saved state of one interpreted frame, between transitions.
    type Task: Send;

    /// Whether `expected` is the admitted signature of `callable`, or `None`
    /// when the identity is not in this closure.
    ///
    /// Only callables a caller may apply by identity are admitted; a
    /// synthesized candidate body that no checked call can name is not.
    fn admits_signature(&self, callable: &NodeKey, expected: &Signature) -> Option<bool>;

    /// The checked body root location of `callable` in its declaring package,
    /// or `None` if the admitted callable has no such location.
    ///
    /// `Begin` treats an absent location after admission as a broken closure
    /// invariant, before sealing the registry.
    fn root_call_site(&self, callable: &NodeKey) -> Option<ExpressionLocation>;

    /// Validate an application of `callable` to `arguments`, before any
    /// dispatch: the callable is in the closure, the arguments are complete and
    /// each is a value of its parameter type.
    ///
    /// `exec` supplies the bounds and storage a supplied-value run uses, so a
    /// cancelled handle ends `Begin` with [`CallFailure::Cancelled`] before
    /// any dispatch.
    ///
    /// # Errors
    ///
    /// The input refusal, or the storage or supplied-value stop, that admission
    /// reports, as [`CallFailure`].
    fn admit_call(
        &self,
        callable: &NodeKey,
        arguments: &[Value],
        environment: &Self::Environment,
        exec: &Exec<'_>,
    ) -> Result<(), CallFailure>;

    /// Validate a body's nested request to apply `callable` to `arguments`:
    /// the callable is in the closure, the argument count is its parameter
    /// count, and each argument is a member of its parameter type.
    ///
    /// This is not [`Self::admit_call`]: it runs no supplied-value run.
    /// [`RequestRefusal::NotAdmitted`] is a broken body, which the session
    /// reports as an internal fault, never as caller input;
    /// [`RequestRefusal::Stopped`] is the stop the membership check raised.
    ///
    /// # Errors
    ///
    /// The refusal above.
    fn admit_request(
        &self,
        callable: &NodeKey,
        arguments: &[Value],
        environment: &Self::Environment,
        exec: &Exec<'_>,
    ) -> Result<(), RequestRefusal>;

    /// Validate an evaluation of `expression` with `parameters`, before any
    /// dispatch.
    ///
    /// # Errors
    ///
    /// As [`Self::admit_call`].
    fn admit_expression(
        &self,
        expression: &Self::Expression,
        parameters: &[Value],
        environment: &Self::Environment,
        exec: &Exec<'_>,
    ) -> Result<(), CallFailure>;

    /// Bind already-admitted `arguments` to the parameters of `callable` and
    /// return its first interpreted frame. It executes no body step.
    ///
    /// # Errors
    ///
    /// A broken invariant.
    fn bind_call(
        &self,
        callable: &NodeKey,
        arguments: Vec<Value>,
        environment: &Self::Environment,
    ) -> Result<Self::Task, InternalFault>;

    /// Bind already-admitted `parameters` to `expression` and return its first
    /// interpreted frame.     ///
    /// # Errors
    ///
    /// A broken invariant.
    fn bind_expression(
        &self,
        expression: &Self::Expression,
        parameters: Vec<Value>,
        environment: &Self::Environment,
        exec: &Exec<'_>,
    ) -> Result<Self::Task, BindFailure>;

    /// Advance an interpreted frame by one finite transition under the
    /// application's live-occurrence count and limit.
    ///
    /// `delivered` is the matching child's evaluation when the frame is
    /// resumed after a [`Transition::Call`], and `None` otherwise. The frame
    /// commits its state in `task` before returning. A source application
    /// is returned as [`Transition::Call`] after its arguments are evaluated
    /// left to right; the frame never recurses into an evaluator for it. A
    /// non-completed child evaluation propagates under the language's
    /// expression rules, without inventing a value.
    ///
    /// # Errors
    ///
    /// A broken invariant, or a failure that is not an outcome ([`BodyFailure`]).
    fn advance(
        &self,
        task: &mut Self::Task,
        delivered: Option<Evaluation>,
        context: &mut LiveContext,
        environment: &Self::Environment,
        exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure>;
}

/// Why binding an admitted entry to its first frame failed.
#[derive(Debug)]
pub enum BindFailure {
    /// A broken invariant.
    Fault(InternalFault),
    /// A kernel stop while copying the entry's values into the frame.
    Stopped(Stop),
}

impl From<InternalFault> for BindFailure {
    fn from(fault: InternalFault) -> Self {
        Self::Fault(fault)
    }
}
