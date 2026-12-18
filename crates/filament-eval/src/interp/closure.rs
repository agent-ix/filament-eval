// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluator's implementation of the FR-262 closure contract over checked
//! terms (FR-403).

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::marker::PhantomData;

use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;

use crate::body::Transition;
use crate::closure::{CheckedClosure, RequestRefusal};
use crate::live_context::LiveContext;
use crate::origins::{CheckedOrigin, CheckedOrigins, OriginScope};
use crate::result::{CallFailure, Evaluation};
use crate::signature::Signature;

use super::admit;
use super::clause;
use super::coverage::{self, Entry, Unhandled};
use super::env::ValueEnvironment;
use super::input::InterpInput;
use super::machine::{self, Machine, Source, State, Task, Work, fault};
use super::view::UnitView;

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
            state: frame(state.slots(), arguments, state.body().id()),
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
                    state: frame(checked.slots(), parameters, checked.body().root().id()),
                    root: origin.root.clone(),
                })
            }
            InterpInput::Clause(request) => {
                let task = clause::bind(&self.units, request)?;
                if origin.scope != task.origin_scope() {
                    return Err(fault("clause-origin-mismatch"));
                }
                let state = State {
                    work: alloc::vec![Work {
                        node: task.root(),
                        phase: 0,
                    }],
                    slots: task.frame(parameters),
                    ..State::default()
                };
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
        origins: &dyn CheckedOrigins,
    ) -> Result<Transition, InternalFault> {
        let Task {
            source,
            state,
            root,
        } = task;
        let expression;
        let (body, unit, clause, origin_scope) = match source {
            Source::Function { unit, function } => {
                let view = *self
                    .units
                    .get(*unit)
                    .ok_or_else(|| fault("function-outside-closure"))?;
                let function = view
                    .functions
                    .function_state(*function)
                    .ok_or_else(|| fault("function-outside-closure"))?;
                (function.body().body(), view, None, OriginScope::Unit(*unit))
            }
            Source::Expression(checked) => {
                expression = Arc::clone(checked);
                let view = *self
                    .units
                    .first()
                    .ok_or_else(|| fault("closure-without-units"))?;
                (expression.body(), view, None, OriginScope::Expression)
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
                (body, view, Some(clause), origin_scope)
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
            origin_scope,
            clause,
        };
        machine::run(&mut machine, delivered)
    }
}

/// The first frame of a body: `arguments` in the first slots, `root` entered.
fn frame(slots: usize, arguments: Vec<Value>, root: filament_checked::node::NodeId) -> State {
    let mut bound: Vec<Option<Value>> = Vec::new();
    bound.resize(slots.max(arguments.len()), None);
    for (slot, argument) in bound.iter_mut().zip(arguments) {
        *slot = Some(argument);
    }
    State {
        work: alloc::vec![Work {
            node: root,
            phase: 0,
        }],
        values: Vec::new(),
        slots: bound,
        losses: Vec::new(),
    }
}
