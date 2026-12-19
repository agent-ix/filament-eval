// SPDX-License-Identifier: AGPL-3.0-or-later
//! Beginning a clause entry: admission before any charge, binding the first
//! frame, and `Registry::begin_clause`.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;

use filament_checked::NodeKind;
use filament_checked::node::CheckedNode;
use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;

use crate::registry::Registry;
use crate::result::CallFailure;
use crate::session::{Session, SessionLimits};

use crate::interp::admit;
use crate::interp::closure::FunctionClosure;
use crate::interp::coverage::Unhandled;
use crate::interp::dispatch;
use crate::interp::env::ValueEnvironment;
use crate::interp::input::InterpInput;
use crate::interp::machine::fault;
use crate::interp::view::UnitView;
use crate::origins::CheckedOrigins;

use super::request::{ClauseBody, ClauseForm, ClauseRequest};
use super::state::ClauseTask;

/// Admit a clause entry before any charge: the form's root, the coverage of
/// every node it reaches, and for an expression its arguments.
///
/// # Errors
///
/// The pre-charge failure of the request.
pub(crate) fn admit(
    units: &[UnitView<'_>],
    request: &ClauseRequest,
    parameters: &[Value],
    environment: &dyn ValueEnvironment,
    _cursor: &mut Cursor<'_>,
) -> Result<(), CallFailure> {
    let unit = units
        .first()
        .ok_or_else(|| fault("closure-without-units"))?;
    match &request.form {
        ClauseForm::Body(form) => {
            if !root_in_closure(units, form) {
                return Err(fault("clause-root-outside-closure").into());
            }
            if !parameters.is_empty() {
                return Err(InputRefusal::Arity {
                    declared: 0,
                    supplied: parameters.len(),
                }
                .into());
            }
            let root = form.body.node(form.root);
            if let Some(first) = first_unhandled_from(units, root)? {
                return Err(first.entry().into());
            }
            Ok(())
        }
        ClauseForm::Expression(expression) => {
            if let Some(first) = first_unhandled_from(units, expression.body().root())? {
                return Err(first.entry().into());
            }
            admit::admit_arguments(
                unit.scope.types(),
                expression.parameters(),
                parameters,
                environment,
            )
        }
    }
}

/// Whether the body form's root is a node of the closure's own package.
fn root_in_closure(units: &[UnitView<'_>], form: &ClauseBody) -> bool {
    form.unit == 0 && !units.is_empty() && form.root.index() < form.body.len()
}

/// The first node at or below `root` of package 0, in clause-node order, that
/// the evaluator does not handle: pre-order, the operands of a call before its
/// callee's body, each callee once. A `Call` enters a function of its own
/// package, an `ImportedCall` the first function of the closure with its
/// identity, so an imported callee is scanned before any charge.
fn first_unhandled_from<'a>(
    units: &[UnitView<'a>],
    root: CheckedNode<'a>,
) -> Result<Option<Unhandled>, InternalFault> {
    enum Item<'a> {
        Node { unit: usize, node: CheckedNode<'a> },
        Callee { unit: usize, function: usize },
    }
    let mut imported: BTreeMap<NodeKey, (usize, usize)> = BTreeMap::new();
    for (unit, view) in units.iter().enumerate() {
        for (function, checked) in view.functions.functions().iter().enumerate() {
            imported
                .entry(checked.identity().clone())
                .or_insert((unit, function));
        }
    }
    let mut entered = BTreeSet::new();
    let mut pending = alloc::vec![Item::Node {
        unit: 0,
        node: root
    }];
    while let Some(item) = pending.pop() {
        match item {
            Item::Callee { unit, function } => {
                if !entered.insert((unit, function)) {
                    continue;
                }
                let state = units
                    .get(unit)
                    .and_then(|view| view.functions.function_state(function))
                    .ok_or_else(|| fault("callee-outside-closure"))?;
                pending.push(Item::Node {
                    unit,
                    node: state.body(),
                });
            }
            Item::Node { unit, node } => {
                let kind = node.kind();
                if !dispatch::handles(kind) {
                    return Ok(Some(Unhandled {
                        form: dispatch::form_name(kind),
                        location: node.location().clone(),
                    }));
                }
                match kind {
                    NodeKind::Call { function, .. } => {
                        pending.push(Item::Callee {
                            unit,
                            function: *function,
                        });
                    }
                    NodeKind::ImportedCall { callee, .. } => {
                        let (unit, function) = imported
                            .get(callee)
                            .ok_or_else(|| fault("imported-callee-outside-closure"))?;
                        pending.push(Item::Callee {
                            unit: *unit,
                            function: *function,
                        });
                    }
                    _ => {}
                }
                pending.extend(
                    node.children()
                        .into_iter()
                        .rev()
                        .map(|node| Item::Node { unit, node }),
                );
            }
        }
    }
    Ok(None)
}

/// Bind an admitted clause request to its first frame.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn bind(
    _units: &[UnitView<'_>],
    request: &ClauseRequest,
    anchor_capacity: usize,
) -> Result<ClauseTask, InternalFault> {
    Ok(ClauseTask::of(request, anchor_capacity))
}

impl<'g, E: ValueEnvironment + 'static> Registry<FunctionClosure<'g, E>> {
    /// Begin the clause entry for `request`.
    ///
    /// `parameters` are the completed parameter values of an expression-form
    /// request, admitted as the value entry admits them; a body-form request
    /// takes none, since its frame values come from admitted observations or
    /// an earlier session's result. Otherwise as `begin_expression`: the
    /// registry is sealed on success, and the clause entry shares the value
    /// entry's scheduler and charge points.
    ///
    /// # Errors
    ///
    /// The failure of admission, before any charge. A body-form request rooted
    /// outside the closure's own package faults `clause-root-outside-closure`.
    pub fn begin_clause<'a, 'account>(
        &mut self,
        request: ClauseRequest,
        parameters: Vec<Value>,
        limits: SessionLimits,
        environment: &'a E,
        origins: &'a dyn CheckedOrigins,
        cursor: &'a mut Cursor<'account>,
    ) -> Result<Session<'a, 'account, FunctionClosure<'g, E>>, CallFailure> {
        self.begin_expression(
            InterpInput::Clause(Arc::new(request)),
            parameters,
            limits,
            environment,
            origins,
            cursor,
        )
    }
}
