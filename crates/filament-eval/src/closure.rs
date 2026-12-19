// SPDX-License-Identifier: AGPL-3.0-or-later
//! The contract an evaluator implementation supplies for one checked closure.

use alloc::vec::Vec;

use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;

use crate::body::{
    BodyFactory, BodyFailure, ContinuationFootprint, QualifiedContinuation, Transition,
};
use crate::interp::clause::ReadMap;
use crate::origins::{CheckedOrigin, CheckedOrigins};
use crate::result::{CallFailure, Evaluation};
use crate::signature::Signature;
use crate::LiveContext;
use crate::SessionLimits;
use filament_semantic_value::declaration::EnvironmentFailure;

/// Saved-state bounds derived from the admitted checked body's reference
/// cursor, including the actual clause input where one is present. These
/// facts give the qualification authority the source counts for H; heap
/// layouts and retained allocation capacity are still independently checked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceCursorBounds {
    /// Maximum simultaneous reference-cursor work entries.
    pub work_items: usize,
    /// Maximum pending argument vector arity, including nested calls.
    pub pending_arity: usize,
    /// Total reserved binding slots, including distinct retained slot arrays.
    pub binding_slots: usize,
    /// Number of entries in the actual retained clause read map.
    pub read_map_entries: usize,
    /// Maximum simultaneous clause anchors on the reference cursor.
    pub anchor_entries: usize,
}

/// The registry owner's independent continuation qualification authority.
/// Derive the bounds from the actual admitted closure or checked expression,
/// the concrete registered factory (if present), and the bound session
/// limits. The authority must have established each adapter's backing and
/// capacity proof. An adapter's own declaration is insufficient; the
/// authority receives the plan and actual limits and supplies its independently
/// derived facts. Return `None` for an adapter or plan without that proof.
pub trait ContinuationVerifier<C: CheckedClosure>: Send + Sync {
    /// Qualify this checked callable and its selected adapter.
    fn callable(
        &self,
        closure: &C,
        callable: &NodeKey,
        factory: Option<&dyn BodyFactory>,
        reference: Option<&ReferenceCursorBounds>,
        read_map: Option<&ReadMap>,
        limits: SessionLimits,
    ) -> Option<QualifiedContinuation>;

    /// Qualify this actual expression plan and its interpreted adapter.
    fn expression(
        &self,
        closure: &C,
        expression: &C::Expression,
        reference: &ReferenceCursorBounds,
        read_map: Option<&ReadMap>,
        limits: SessionLimits,
    ) -> Option<QualifiedContinuation>;
}

/// Why a body's nested request failed validation (FR-262).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RequestRefusal {
    /// The callee is not admitted, the argument count differs from its
    /// parameter count, or an argument is not a member of its parameter's
    /// type: a broken body. The session ends as a `CallFailure::Fault`.
    NotAdmitted,
    /// A membership check could not decide for want of storage. The session
    /// ends as [`CallFailure::Storage`] with this parameter index.
    Storage {
        /// The index of the callee's parameter.
        parameter: usize,
        /// The kernel's storage failure.
        failure: EnvironmentFailure,
    },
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
    type Task: Send + 'static;

    /// The admitted signature of `callable`, or `None` when the identity is
    /// not in this closure.
    ///
    /// Only callables a caller may apply by identity are admitted; a
    /// synthesized candidate body that no checked call can name is not.
    fn signature(&self, callable: &NodeKey) -> Option<Signature>;

    /// The checked body root occurrence of `callable` in its declaring package,
    /// including generated and imported child callables. The occurrence is
    /// the node and role/ordinal minted by checking that package.
    ///
    /// `Begin` treats an absent location after admission as a broken closure
    /// invariant, before sealing the registry or granting work.
    fn root_call_site(
        &self,
        callable: &NodeKey,
        origins: &dyn CheckedOrigins,
    ) -> Option<CheckedOrigin>;

    /// Checked origin of the actual expression or clause entry, in the
    /// supplied occurrence source. Refuse an absent checked origin.
    fn expression_root_site(
        &self,
        _expression: &Self::Expression,
        _origins: &dyn CheckedOrigins,
    ) -> Option<CheckedOrigin> {
        None
    }

    /// All interpreted callable identities that a session can enter, including
    /// generated or imported child calls. Used for declaration preflight
    /// before choosing any execution plan.
    fn callable_identities(&self) -> impl Iterator<Item = &NodeKey>;

    /// Derive the reference cursor's fixed work depth, pending-call arity
    /// and binding-slot counts in one pass over the checked body using the
    /// node ceiling and operand order. Dynamic Map/Filter entries and child
    /// losses use the paid-grant backing declaration instead of a census.
    /// A missing interpreted bound refuses preflight.
    fn callable_reference_bounds(
        &self,
        _callable: &NodeKey,
        _origins: &dyn CheckedOrigins,
        _limits: SessionLimits,
    ) -> Option<ReferenceCursorBounds> {
        None
    }

    /// The actual admitted read map retained by a callable's continuation,
    /// if present. Its immutable backing is shared with the input plan.
    fn callable_read_map(&self, _callable: &NodeKey) -> Option<&ReadMap> {
        None
    }

    /// Derive the reference cursor's saved-state counts from this actual
    /// expression or clause entry and its applicable caller bounds.
    fn expression_reference_bounds(
        &self,
        _expression: &Self::Expression,
        _origins: &dyn CheckedOrigins,
        _limits: SessionLimits,
    ) -> Option<ReferenceCursorBounds> {
        None
    }

    /// The actual admitted read map retained by this expression or clause
    /// entry, if present. Expose the map itself so that preflight and the
    /// qualifier can inspect every checked key, not just the record count.
    fn expression_read_map<'a>(&'a self, _expression: &'a Self::Expression) -> Option<&'a ReadMap> {
        None
    }

    /// The proved maximum saved footprint for the shipped task created for
    /// `callable`, with capacity derived from the checked body and its
    /// reference cursor and the actual session limits. Missing or unproved
    /// declarations refuse preflight.
    fn continuation_footprint(
        &self,
        _callable: &NodeKey,
        _reference: &ReferenceCursorBounds,
        _limits: SessionLimits,
    ) -> Option<ContinuationFootprint> {
        None
    }

    /// The declared maximum saved footprint for an expression-root task,
    /// derived from its reference cursor and actual session limits.
    fn expression_continuation_footprint(
        &self,
        _expression: &Self::Expression,
        _reference: &ReferenceCursorBounds,
        _limits: SessionLimits,
    ) -> Option<ContinuationFootprint> {
        None
    }

    /// Validate an application of `callable` to `arguments`, before any
    /// grant: the callable is in the closure, the arguments are complete and
    /// each is a value of its parameter type.
    ///
    /// The caller's cursor carries the shared accounting state. This
    /// validation method grants nothing.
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
        cursor: &mut Cursor<'_>,
    ) -> Result<(), CallFailure>;

    /// Validate a body's nested request to apply `callable` to `arguments`:
    /// the callable is in the closure, the argument count is its parameter
    /// count, and each argument is a member of its parameter type.
    ///
    /// This is not [`Self::admit_call`]: it runs no supplied-value run,
    /// grants nothing to the accounting stream or supplied-value budget, and observes
    /// no cancellation. [`RequestRefusal::NotAdmitted`] is a broken body,
    /// which the session reports as an internal fault, never as caller
    /// input; [`RequestRefusal::Storage`] ends the session as
    /// [`CallFailure::Storage`].
    ///
    /// # Errors
    ///
    /// The refusal above.
    fn admit_request(
        &self,
        callable: &NodeKey,
        arguments: &[Value],
        environment: &Self::Environment,
    ) -> Result<(), RequestRefusal>;

    /// Validate an evaluation of `expression` with `parameters`, before any
    /// grant.
    ///
    /// # Errors
    ///
    /// As [`Self::admit_call`].
    fn admit_expression(
        &self,
        expression: &Self::Expression,
        parameters: &[Value],
        environment: &Self::Environment,
        cursor: &mut Cursor<'_>,
    ) -> Result<(), CallFailure>;

    /// Bind already-admitted `arguments` to the parameters of `callable` and
    /// return its first interpreted frame. Runs after the call's
    /// `function.call` grant; it executes no body step.
    ///
    /// # Errors
    ///
    /// A broken invariant.
    fn bind_call(
        &self,
        callable: &NodeKey,
        arguments: Vec<Value>,
        environment: &Self::Environment,
        origin: &CheckedOrigin,
    ) -> Result<Self::Task, InternalFault>;

    /// Bind already-admitted `parameters` to `expression` and return its first
    /// interpreted frame. An expression root incurs no call grant.
    ///
    /// # Errors
    ///
    /// A broken invariant.
    fn bind_expression(
        &self,
        expression: &Self::Expression,
        parameters: Vec<Value>,
        environment: &Self::Environment,
        origin: &CheckedOrigin,
    ) -> Result<Self::Task, InternalFault>;

    /// Advance an interpreted frame by one finite transition under the
    /// application's live-occurrence count and limit and shared cursor.
    ///
    /// `delivered` is the matching child's evaluation when the frame is
    /// resumed after a [`Transition::Call`], and `None` otherwise. The frame
    /// commits its state in `task` before returning. A source application
    /// is returned as [`Transition::Call`] after its arguments are evaluated
    /// left to right; the frame never recurses into an evaluator for it. A
    /// non-completed child evaluation propagates under the language's
    /// expression rules, without inventing a value.
    /// Each logical grant fixes its next pending checked continuation or
    /// settlement descriptor. A denial or cancellation returns
    /// [`Transition::Stopped`]. A checked linked dispatch is granted before
    /// selecting the linked entry; the scheduler grants the resulting call.
    ///
    /// # Errors
    ///
    /// A typed body resource failure or a broken invariant.
    fn advance(
        &self,
        task: &mut Self::Task,
        delivered: Option<Evaluation>,
        context: &mut LiveContext,
        environment: &Self::Environment,
        cursor: &mut Cursor<'_>,
        origin: &CheckedOrigin,
        reference: &ReferenceCursorBounds,
        limits: SessionLimits,
        origins: &dyn CheckedOrigins,
    ) -> Result<Transition, BodyFailure>;
}
