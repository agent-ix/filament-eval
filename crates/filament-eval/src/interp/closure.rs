// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluator's implementation of the FR-262 closure contract over checked
//! terms (FR-403).

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::marker::PhantomData;
use core::mem::size_of;

use filament_checked::node::{CheckedBody, CheckedNode, NodeKind};
use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;

use crate::body::{
    BackingBound, BodyFailure, BoundBasis, ContinuationFootprint, HeapBound, QualifiedContinuation,
    Transition,
};
use crate::closure::{CheckedClosure, ContinuationVerifier, ReferenceCursorBounds, RequestRefusal};
use crate::live_context::LiveContext;
use crate::origins::{CheckedOrigin, CheckedOrigins, OriginScope};
use crate::result::{CallFailure, Evaluation};
use crate::signature::Signature;

use super::admit;
use super::clause;
use super::coverage::{self, Entry, Unhandled};
use super::env::ValueEnvironment;
use super::input::InterpInput;
use super::machine::{self, fault, Machine, Source, State, Task, Work};
use super::view::UnitView;

/// Independent qualification authority for the shipped interpreter task.
#[derive(Clone, Copy, Debug, Default)]
pub struct FunctionContinuationVerifier;

impl<'g, E: ValueEnvironment + 'static> ContinuationVerifier<FunctionClosure<'g, E>>
    for FunctionContinuationVerifier
{
    fn callable(
        &self,
        closure: &FunctionClosure<'_, E>,
        callable: &NodeKey,
        factory: Option<&dyn crate::body::BodyFactory>,
        reference: Option<&ReferenceCursorBounds>,
        read_map: Option<&clause::ReadMap>,
        limits: crate::SessionLimits,
    ) -> Option<QualifiedContinuation> {
        // Host factories need their own concrete TypeId-qualified verifier.
        if factory.is_some() {
            return None;
        }
        // The proof is numeric-limit independent: the admitted body already
        // passed the S3 node ceiling, fixed backing uses its actual arena
        // length, and dynamic backing is attributed per grant on this same
        // cursor. Still derive against this exact invocation's limits below;
        // a future limit-dependent component cannot be silently skipped.
        let reference = reference?;
        let declared = closure.continuation_footprint(callable, reference, limits)?;
        let located = closure.callables.callable(callable)?;
        let state = closure.state_of(located).ok()?;
        let derived = reference_bounds(state.body().body(), state.slots(), 0)?;
        if reference != &derived
            || declared.work_items < derived.work_items
            || declared.pending_arity < derived.pending_arity
            || declared.binding_slots < derived.binding_slots
            || derived.read_map_entries != read_map.map_or(0, clause::ReadMap::len)
        {
            return None;
        }
        Some(QualifiedContinuation::interpreted::<Task, Work>(
            declared, limits,
        ))
    }

    fn expression(
        &self,
        closure: &FunctionClosure<'_, E>,
        expression: &InterpInput,
        reference: &ReferenceCursorBounds,
        read_map: Option<&clause::ReadMap>,
        limits: crate::SessionLimits,
    ) -> Option<QualifiedContinuation> {
        let declared = closure.expression_continuation_footprint(expression, reference, limits)?;
        let (body, slots, read_map_entries, _) = expression_parts(expression)?;
        let derived = reference_bounds(body, slots, read_map_entries)?;
        if reference != &derived
            || declared.work_items < derived.work_items
            || declared.pending_arity < derived.pending_arity
            || declared.binding_slots < derived.binding_slots
            || derived.read_map_entries != read_map.map_or(0, clause::ReadMap::len)
        {
            return None;
        }
        Some(QualifiedContinuation::interpreted::<Task, Work>(
            declared, limits,
        ))
    }
}

/// Where a function of the closure lives.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Located {
    pub(crate) unit: usize,
    pub(crate) function: usize,
    /// Whether a caller may apply it by identity.
    pub(crate) callable: bool,
}

/// Every function of the closure by its identity.
#[derive(Debug, Default)]
pub(crate) struct Callables {
    by_identity: BTreeMap<NodeKey, Located>,
}

impl Callables {
    /// The function with `identity`, whether or not a caller may apply it.
    pub(crate) fn resolve(&self, identity: &NodeKey) -> Option<&Located> {
        self.by_identity.get(identity)
    }

    /// The function a caller may apply by `identity`.
    fn callable(&self, identity: &NodeKey) -> Option<&Located> {
        self.resolve(identity).filter(|located| located.callable)
    }
}

/// One checked closure over the packages' checked views, evaluated by the
/// interpreter, with `E` as the environment of its applications.
pub struct FunctionClosure<'g, E> {
    units: Vec<UnitView<'g>>,
    callables: Callables,
    /// The first unhandled construct of each callable, found once at
    /// construction.
    unhandled: BTreeMap<NodeKey, Unhandled>,
    environment: PhantomData<fn(&E)>,
}

impl<'g, E: ValueEnvironment> FunctionClosure<'g, E> {
    /// A closure over `units`: `units[0]` is the root package and the rest
    /// are its dependency closure.
    #[must_use]
    pub fn new(units: Vec<UnitView<'g>>) -> Self {
        let mut callables = Callables::default();
        for (unit, view) in units.iter().enumerate() {
            for (function, checked) in view.functions.functions().iter().enumerate() {
                callables
                    .by_identity
                    .entry(checked.identity().clone())
                    .or_insert(Located {
                        unit,
                        function,
                        callable: checked.callable_by_name(),
                    });
            }
        }
        let mut unhandled = BTreeMap::new();
        for (identity, located) in &callables.by_identity {
            let entry = Entry::Function {
                unit: located.unit,
                function: located.function,
            };
            if let Some(first) = coverage::first_unhandled(&units, &callables, entry) {
                unhandled.insert(identity.clone(), first);
            }
        }
        Self {
            units,
            callables,
            unhandled,
            environment: PhantomData,
        }
    }

    fn located(&self, callable: &NodeKey) -> Result<&Located, CallFailure> {
        self.callables
            .callable(callable)
            .ok_or_else(|| InputRefusal::UnknownFunction(alloc::format!("{callable}")).into())
    }

    fn state_of(
        &self,
        located: &Located,
    ) -> Result<filament_checked::model::function::FunctionState<'g>, InternalFault> {
        self.units
            .get(located.unit)
            .and_then(|unit| unit.functions.function_state(located.function))
            .ok_or_else(|| fault("function-outside-closure"))
    }
}

impl<E: ValueEnvironment + 'static> CheckedClosure for FunctionClosure<'_, E> {
    type Expression = InterpInput;
    type Environment = E;
    type Task = Task;

    fn signature(&self, callable: &NodeKey) -> Option<Signature> {
        let located = self.callables.callable(callable)?;
        let state = self.state_of(located).ok()?;
        let function = self
            .units
            .get(located.unit)?
            .functions
            .functions()
            .get(located.function)?;
        Some(Signature::new(
            state
                .parameters()
                .iter()
                .map(|(_, ty)| ty.clone())
                .collect::<Vec<_>>(),
            function.result().clone(),
        ))
    }

    fn root_call_site(
        &self,
        callable: &NodeKey,
        origins: &dyn CheckedOrigins,
    ) -> Option<CheckedOrigin> {
        let located = self.callables.resolve(callable)?;
        let state = self.state_of(located).ok()?;
        CheckedOrigin::from_node(OriginScope::Unit(located.unit), state.body(), origins)
    }

    fn expression_root_site(
        &self,
        expression: &InterpInput,
        origins: &dyn CheckedOrigins,
    ) -> Option<CheckedOrigin> {
        let (scope, root) = match expression {
            InterpInput::Checked(checked) => (OriginScope::Expression, checked.body().root()),
            InterpInput::Clause(request) => match request.form() {
                clause::ClauseForm::Expression(checked) => {
                    (OriginScope::Expression, checked.body().root())
                }
                clause::ClauseForm::Body(form) => {
                    if form.root.index() >= form.body.len() || self.units.get(form.unit).is_none() {
                        return None;
                    }
                    (OriginScope::Unit(form.unit), form.body.node(form.root))
                }
            },
        };
        CheckedOrigin::from_node(scope, root, origins)
    }

    fn expression_read_map<'a>(
        &'a self,
        expression: &'a InterpInput,
    ) -> Option<&'a clause::ReadMap> {
        match expression {
            InterpInput::Checked(_) => None,
            InterpInput::Clause(request) => Some(request.read_map()),
        }
    }

    fn callable_identities(&self) -> impl Iterator<Item = &NodeKey> {
        self.callables
            .by_identity
            .iter()
            .filter_map(|(identity, located)| located.callable.then_some(identity))
    }

    fn callable_reference_bounds(
        &self,
        callable: &NodeKey,
        origins: &dyn CheckedOrigins,
        _limits: crate::SessionLimits,
    ) -> Option<ReferenceCursorBounds> {
        let located = self.callables.callable(callable)?;
        let state = self.state_of(located).ok()?;
        let body = state.body().body();
        reference_bounds_checked(
            body,
            state.slots(),
            0,
            OriginScope::Unit(located.unit),
            origins,
        )
    }

    fn continuation_footprint(
        &self,
        _callable: &NodeKey,
        reference: &ReferenceCursorBounds,
        _limits: crate::SessionLimits,
    ) -> Option<ContinuationFootprint> {
        Some(interpreter_footprint(*reference))
    }

    fn callable_read_map(&self, _callable: &NodeKey) -> Option<&clause::ReadMap> {
        None
    }

    fn expression_reference_bounds(
        &self,
        expression: &InterpInput,
        origins: &dyn CheckedOrigins,
        _limits: crate::SessionLimits,
    ) -> Option<ReferenceCursorBounds> {
        let (body, slots, read_map_entries, scope) = expression_parts(expression)?;
        reference_bounds_checked(body, slots, read_map_entries, scope, origins)
    }

    fn expression_continuation_footprint(
        &self,
        _expression: &InterpInput,
        reference: &ReferenceCursorBounds,
        _limits: crate::SessionLimits,
    ) -> Option<ContinuationFootprint> {
        Some(interpreter_footprint(*reference))
    }

    fn admit_call(
        &self,
        callable: &NodeKey,
        arguments: &[Value],
        environment: &E,
        _cursor: &mut Cursor<'_>,
    ) -> Result<(), CallFailure> {
        let located = self.located(callable)?;
        if let Some(first) = self.unhandled.get(callable) {
            return Err(first.entry().into());
        }
        let state = self.state_of(located)?;
        admit::admit_arguments(
            self.units[located.unit].scope.types(),
            state.parameters(),
            arguments,
            environment,
        )
    }

    fn admit_request(
        &self,
        callable: &NodeKey,
        arguments: &[Value],
        environment: &E,
    ) -> Result<(), RequestRefusal> {
        let located = self
            .callables
            .resolve(callable)
            .ok_or(RequestRefusal::NotAdmitted)?;
        let state = self
            .state_of(located)
            .map_err(|_| RequestRefusal::NotAdmitted)?;
        admit::admit_request(
            self.units[located.unit].scope.types(),
            state.parameters(),
            arguments,
            environment,
        )
    }

    fn admit_expression(
        &self,
        expression: &InterpInput,
        parameters: &[Value],
        environment: &E,
        cursor: &mut Cursor<'_>,
    ) -> Result<(), CallFailure> {
        match expression {
            InterpInput::Checked(checked) => {
                if coverage::outside_value_family(checked.body()) {
                    return Err(fault("outside-value-family").into());
                }
                let entry = Entry::Body {
                    unit: 0,
                    body: checked.body(),
                };
                if let Some(first) = coverage::first_unhandled(&self.units, &self.callables, entry)
                {
                    return Err(first.entry().into());
                }
                let unit = self
                    .units
                    .first()
                    .ok_or_else(|| fault("closure-without-units"))?;
                admit::admit_arguments(
                    unit.scope.types(),
                    checked.parameters(),
                    parameters,
                    environment,
                )
            }
            InterpInput::Clause(request) => {
                clause::admit(&self.units, request, parameters, environment, cursor)
            }
        }
    }

    fn bind_call(
        &self,
        callable: &NodeKey,
        arguments: Vec<Value>,
        _environment: &E,
        origin: &CheckedOrigin,
    ) -> Result<Task, InternalFault> {
        let located = self
            .callables
            .resolve(callable)
            .ok_or_else(|| fault("callable-outside-closure"))?;
        let state = self.state_of(located)?;
        if origin.scope != OriginScope::Unit(located.unit)
            || &origin.root_path != state.body().location()
        {
            return Err(fault("callable-origin-mismatch"));
        }
        Ok(Task {
            source: Source::Function {
                unit: located.unit,
                function: located.function,
            },
            state: frame(
                state.slots(),
                arguments,
                state.body().id(),
                state.body().body().len(),
            ),
            root: origin.root.clone(),
        })
    }

    fn bind_expression(
        &self,
        expression: &InterpInput,
        parameters: Vec<Value>,
        _environment: &E,
        origin: &CheckedOrigin,
    ) -> Result<Task, InternalFault> {
        match expression {
            InterpInput::Checked(checked) => {
                if origin.scope != OriginScope::Expression
                    || &origin.root_path != checked.body().root().location()
                {
                    return Err(fault("expression-origin-mismatch"));
                }
                Ok(Task {
                    source: Source::Expression(Arc::clone(checked)),
                    state: frame(
                        checked.slots(),
                        parameters,
                        checked.body().root().id(),
                        checked.body().len(),
                    ),
                    root: origin.root.clone(),
                })
            }
            InterpInput::Clause(request) => {
                let (body, slots) = match request.form() {
                    clause::ClauseForm::Expression(checked) => (checked.body(), checked.slots()),
                    clause::ClauseForm::Body(form) => {
                        (form.body.as_ref(), form.slots.max(form.frame.len()))
                    }
                };
                let bounds = reference_bounds(body, slots, request.read_map().len())
                    .ok_or_else(|| fault("clause-reference-bounds-unavailable"))?;
                let body_len = body.len();
                let task = clause::bind(&self.units, request, bounds.anchor_entries)?;
                if origin.scope != task.origin_scope() {
                    return Err(fault("clause-origin-mismatch"));
                }
                let mut state =
                    State::with_capacities(body_len.max(1), body_len.max(1), bounds.binding_slots);
                state.work.push(Work {
                    node: task.root(),
                    phase: 0,
                });
                state.slots = task.frame(parameters);
                Ok(Task {
                    source: Source::Clause(task),
                    state,
                    root: origin.root.clone(),
                })
            }
        }
    }

    fn advance(
        &self,
        task: &mut Task,
        delivered: Option<Evaluation>,
        _context: &mut LiveContext,
        _environment: &E,
        cursor: &mut Cursor<'_>,
        origin: &crate::origins::CheckedOrigin,
        _reference: &crate::closure::ReferenceCursorBounds,
        _limits: crate::SessionLimits,
        origins: &dyn CheckedOrigins,
    ) -> Result<Transition, BodyFailure> {
        let Task {
            source,
            state,
            root,
        } = task;
        let expression;
        let (body, unit, clause) = match source {
            Source::Function { unit, function } => {
                let view = *self
                    .units
                    .get(*unit)
                    .ok_or_else(|| fault("function-outside-closure"))?;
                let function = view
                    .functions
                    .function_state(*function)
                    .ok_or_else(|| fault("function-outside-closure"))?;
                (function.body().body(), view, None)
            }
            Source::Expression(checked) => {
                expression = Arc::clone(checked);
                let view = *self
                    .units
                    .first()
                    .ok_or_else(|| fault("closure-without-units"))?;
                (expression.body(), view, None)
            }
            Source::Clause(task) => {
                let origin_scope = task.origin_scope();
                let unit = match origin_scope {
                    OriginScope::Unit(unit) => unit,
                    OriginScope::Expression => 0,
                };
                let view = *self
                    .units
                    .get(unit)
                    .ok_or_else(|| fault("closure-without-units"))?;
                let (body, clause) = task.parts();
                (body, view, Some(clause))
            }
        };
        let mut machine = Machine {
            body,
            unit,
            state,
            root,
            cursor,
            origin,
            span: crate::accounting::PaidSpan::default(),
            origins,
            clause,
        };
        machine::run(&mut machine, delivered)
    }
}

/// The fixed task and stack layouts plus growth attributable to paid grants.
fn interpreter_footprint(reference: ReferenceCursorBounds) -> ContinuationFootprint {
    let fixed = BoundBasis::FixedLayout;
    let paid_values = BoundBasis::PaidGrants {
        // Vec growth can retain spare capacity and briefly retain both the
        // old and new buffers. A doubling growth step therefore accounts for
        // at most three entries per grant that caused a push.
        entries_per_grant: 3,
    };
    ContinuationFootprint {
        continuation_bytes: size_of::<Task>(),
        heap: HeapBound {
            work_stack: BackingBound::array::<Work>(reference.work_items, fixed),
            value_stack_extra: BackingBound::array::<Value>(reference.work_items, fixed),
            loss_stack: BackingBound::array::<filament_semantic_value::loss::LocatedLoss>(
                0,
                paid_values,
            ),
            retained: alloc::vec![
                BackingBound::array::<Option<Value>>(reference.binding_slots, fixed),
                BackingBound::array::<Value>(reference.pending_arity, fixed),
                BackingBound::array::<clause::state::ClauseState>(1, fixed),
                BackingBound::array::<clause::state::Anchor>(reference.anchor_entries, fixed),
                // Map/Filter result values are pushed only after their
                // collection.visit grant. This covers overflow growth beyond
                // the fixed body-sized value stack, including spare capacity
                // and a reallocation's transient overlap.
                BackingBound::array::<Value>(0, paid_values),
            ],
            pending_child_backing: Vec::new(),
        },
        work_items: reference.work_items,
        pending_arity: reference.pending_arity,
        binding_slots: reference.binding_slots,
    }
}

/// Derive the fixed reference cursor bounds from one bounded pass over the
/// admitted body. A checked body has already passed the S3 node ceiling, so
/// its actual arena length is the traversal ceiling; the checked-body API
/// charges once for initial admission, once for every node, and once for the
/// terminal check before returning.
fn reference_bounds(
    body: &CheckedBody,
    binding_slots: usize,
    read_map_entries: usize,
) -> Option<ReferenceCursorBounds> {
    reference_bounds_with_origin(body, binding_slots, read_map_entries, |_| true)
}

/// The origin-aware form used by preflight. Every actual arena node visited
/// by the reference pass must resolve through the checker-minted provenance
/// source in the body's scope.
fn reference_bounds_checked(
    body: &CheckedBody,
    binding_slots: usize,
    read_map_entries: usize,
    scope: OriginScope,
    origins: &dyn CheckedOrigins,
) -> Option<ReferenceCursorBounds> {
    reference_bounds_with_origin(body, binding_slots, read_map_entries, |node| {
        CheckedOrigin::from_node(scope, node, origins).is_some()
    })
}

fn reference_bounds_with_origin(
    body: &CheckedBody,
    binding_slots: usize,
    read_map_entries: usize,
    mut has_origin: impl FnMut(CheckedNode<'_>) -> bool,
) -> Option<ReferenceCursorBounds> {
    let traversal_ceiling = u64::try_from(body.len()).ok()?.checked_add(2)?;
    let mut remaining = traversal_ceiling;
    let mut pending_arity = 0usize;
    let mut anchor_entries = 0usize;
    body.try_for_each_node_with_work(
        &mut |work| {
            remaining = remaining.checked_sub(work).ok_or(())?;
            Ok::<(), ()>(())
        },
        &mut |node| {
            if !has_origin(node) {
                return Err(());
            }
            match node.kind() {
                NodeKind::Call { arguments, .. } | NodeKind::ImportedCall { arguments, .. } => {
                    pending_arity = pending_arity.max(arguments.len());
                }
                NodeKind::Pre(_) => {
                    anchor_entries = anchor_entries.checked_add(1).ok_or(())?;
                }
                _ => {}
            }
            Ok::<(), ()>(())
        },
    )
    .ok()?;
    if remaining != 0 {
        return None;
    }
    Some(ReferenceCursorBounds {
        // A frame cannot retain more outstanding work entries than there
        // are nodes in its checked body. This plan-size upper bound includes
        // siblings already scheduled while a nested operand is evaluated.
        work_items: body.len().max(1),
        pending_arity,
        binding_slots,
        read_map_entries,
        // Every simultaneous Pre anchor corresponds to a distinct Pre node.
        // The count is a conservative checked-plan upper bound.
        anchor_entries,
    })
}

/// Resolve the actual checked plan, its frame size, retained read-map size,
/// and occurrence scope for one expression entry.
fn expression_parts(expression: &InterpInput) -> Option<(&CheckedBody, usize, usize, OriginScope)> {
    match expression {
        InterpInput::Checked(checked) => {
            Some((checked.body(), checked.slots(), 0, OriginScope::Expression))
        }
        InterpInput::Clause(request) => {
            let footprint = request.footprint();
            match request.form() {
                clause::ClauseForm::Expression(checked) => Some((
                    checked.body(),
                    checked.slots(),
                    footprint.read_map_entries,
                    OriginScope::Expression,
                )),
                clause::ClauseForm::Body(form) => {
                    if form.root.index() >= form.body.len() {
                        return None;
                    }
                    Some((
                        &form.body,
                        footprint.frame_slots?.max(footprint.frame_entries),
                        footprint.read_map_entries,
                        OriginScope::Unit(form.unit),
                    ))
                }
            }
        }
    }
}

/// The first frame of a body: `arguments` in the first slots, `root` entered.
fn frame(
    slots: usize,
    arguments: Vec<Value>,
    root: filament_checked::node::NodeId,
    body_len: usize,
) -> State {
    let capacity = slots.max(arguments.len());
    let mut bound: Vec<Option<Value>> = Vec::with_capacity(capacity);
    bound.resize(capacity, None);
    for (slot, argument) in bound.iter_mut().zip(arguments) {
        *slot = Some(argument);
    }
    let mut state = State::with_capacities(body_len.max(1), body_len.max(1), capacity);
    state.work.push(Work {
        node: root,
        phase: 0,
    });
    state.slots = bound;
    state
}
