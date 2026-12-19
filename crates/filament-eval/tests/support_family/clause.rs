// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fixtures for the clause-entry tests: a clause environment that answers from
//! maps and records its reports, reference and population builders, and
//! drivers that run a request through `Registry::begin_clause`.
//!
//! Every expected value in the tests is derived by hand or from a direct
//! kernel call, never from a product run.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use filament_checked::key::DeclarationKey;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::NodeId;
use filament_checked::CheckedBody;
use filament_eval::interp::clause::{
    ClauseEnvironment, ClauseForm, ClauseRequest, PopulationRead, Regime, Side,
};
use filament_eval::interp::env::{ClosureEnvironment, ObservedRead, QueryAnswer, ValueEnvironment};
use filament_eval::interp::input::InterpInput;
use filament_eval::interp::view::UnitView;
use filament_eval::interp::FunctionClosure;
use filament_eval::{CallFailure, Evaluation, Registry, SessionLimits};
use filament_eval::Exec;
use filament_exact::{
    Bounds, CollectionKind, CollectionType, EffectiveId, ObjectId, ObjectReference,
    OriginalDeclarationKey, PopulationId, UniverseId, Value, ValueType,
};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};

use super::term::{bounds, exec, key, storage, Package};

/// The location `Body::add` gives the node at arena `index`.
pub fn location(index: usize) -> ExpressionLocation {
    ExpressionLocation::at(ExpressionOwner::Expression, &[index])
}

/// The object type of every fixture reference.
pub fn object_type() -> EffectiveId {
    EffectiveId::construct(
        None,
        OriginalDeclarationKey::construct("p".into(), "Thing".into(), &bounds(), &storage())
            .expect("a fixture declaration"),
        &bounds(),
        &storage(),
    )
    .expect("a fixture object type")
}

/// The reference to the fixture object `name`.
pub fn reference(name: &str) -> ObjectReference {
    ObjectReference::construct(
        UniverseId::construct(key(900), &bounds(), &storage()).expect("a fixture universe"),
        object_type(),
        ObjectId::construct(name.into(), &bounds(), &storage())
            .expect("a fixture object name"),
        &bounds(),
        &storage(),
    )
    .expect("a fixture reference")
}

/// An owned reference to the same fixture object as `reference`.
pub fn copy_reference(object: &ObjectReference) -> ObjectReference {
    self::reference(object.object().as_str())
}

/// `Set<Reference<Thing>>`, the type of a population read.
pub fn population_type() -> ValueType {
    ValueType::collection(
        CollectionType::new(
            CollectionKind::Set,
            ValueType::Reference(object_type()),
            None,
        ),
        &bounds(),
        &storage(),
    )
    .expect("a population type")
}

/// The population declared `name` in the fixture domain package.
pub fn population(name: &str) -> DeclarationKey {
    DeclarationKey {
        package: "domain".into(),
        node: name.into(),
    }
}

/// A clause environment answering from maps, and recording each report.
#[derive(Debug, Default)]
pub struct StubEnvironment {
    own: BTreeMap<DeclarationKey, Vec<ObjectReference>>,
    pre: BTreeMap<DeclarationKey, Vec<ObjectReference>>,
    own_history: BTreeMap<(ObjectReference, String), Value>,
    pre_history: BTreeMap<(ObjectReference, String), Value>,
    reports: Mutex<Vec<(Side, Observation, ObservedRead)>>,
}

impl StubEnvironment {
    /// The own side lists `population` with `members`, in the order given.
    pub fn own_population(
        mut self,
        population: DeclarationKey,
        members: Vec<ObjectReference>,
    ) -> Self {
        self.own.insert(population, members);
        self
    }

    /// The pre side lists `population` with `members`, in the order given.
    pub fn pre_population(
        mut self,
        population: DeclarationKey,
        members: Vec<ObjectReference>,
    ) -> Self {
        self.pre.insert(population, members);
        self
    }

    /// The own side holds `value` in history field `field` of `object`.
    pub fn own_history(mut self, object: ObjectReference, field: &str, value: Value) -> Self {
        self.own_history.insert((object, field.into()), value);
        self
    }

    /// The pre side holds `value` in history field `field` of `object`.
    pub fn pre_history(mut self, object: ObjectReference, field: &str, value: Value) -> Self {
        self.pre_history.insert((object, field.into()), value);
        self
    }

    /// The reports received so far, in order.
    pub fn reports(&self) -> Vec<(Side, Observation, ObservedRead)> {
        self.reports.lock().expect("the report log").clone()
    }
}

impl ClauseEnvironment for StubEnvironment {
    fn has_pre(&self) -> bool {
        !self.pre.is_empty() || !self.pre_history.is_empty()
    }

    fn pre_side(&self) -> Option<&dyn ValueEnvironment> {
        None
    }

    fn population(&self, side: Side, population: &DeclarationKey) -> PopulationRead {
        let listed = match side {
            Side::Own => self.own.get(population),
            Side::Pre => self.pre.get(population),
        };
        listed.map_or(PopulationRead::NotListed, |members| {
            PopulationRead::Listed {
                complete: true,
                members: members.iter().map(copy_reference).collect(),
            }
        })
    }

    fn history(&self, side: Side, object: &ObjectReference, field: &str) -> Option<Value> {
        let map = match side {
            Side::Own => &self.own_history,
            Side::Pre => &self.pre_history,
        };
        match map.get(&(copy_reference(object), field.to_owned()))? {
            Value::Integer(n) => n
                .checked_copy(&bounds(), &storage())
                .ok()
                .map(Value::Integer),
            other => panic!("the stub holds integer history only, not {other:?}"),
        }
    }

    fn pre_anchored(&self, _population: &PopulationId) -> bool {
        false
    }

    fn pre_all_instances(&self, _population: &PopulationId, _exec: &mut Exec<'_>) -> QueryAnswer {
        QueryAnswer::Fault(InternalFault::new("stub", "no-pre-anchor"))
    }

    fn pre_lookup(
        &self,
        _population: &PopulationId,
        _reference: &ObjectReference,
        _absence: AbsenceMode,
        _exec: &mut Exec<'_>,
    ) -> QueryAnswer {
        QueryAnswer::Fault(InternalFault::new("stub", "no-pre-anchor"))
    }

    fn report(&self, side: Side, observation: Observation, read: ObservedRead) {
        self.reports
            .lock()
            .expect("the report log")
            .push((side, observation, read));
    }
}

/// What one run left behind: its result.
#[derive(Debug)]
pub struct Run {
    /// The terminal evaluation or the failure.
    pub result: Result<Evaluation, CallFailure>,
}

impl Run {
    /// The evaluation, or a panic naming the failure.
    pub fn evaluation(&self) -> &Evaluation {
        self.result.as_ref().expect("the run evaluates")
    }

    /// The failure, or a panic naming the evaluation.
    pub fn failure(&self) -> &CallFailure {
        self.result.as_ref().expect_err("the run fails")
    }

    /// A rendering of the result that two equal runs share. An evaluation
    /// holds boxed causes, so it compares through its `Debug` rendering.
    pub fn rendered(&self) -> String {
        format!("{:?}", self.result)
    }
}

/// Run `expression` through the value entry under `bounds`.
pub fn run_value_entry(
    package: &Package,
    expression: &Arc<CheckedExpression>,
    parameters: Vec<Value>,
    bounds: &Bounds,
    session: SessionLimits,
) -> Run {
    let mut registry = package.registry();
    let environment = ClosureEnvironment::default();
    let mut exec = exec(bounds);
    let result = registry
        .begin_expression(
            InterpInput::Checked(Arc::clone(expression)),
            parameters,
            session,
            &environment,
            &mut exec,
        )
        .and_then(filament_eval::Session::run);
    Run { result }
}

/// Run `request` through the clause entry over `package`.
pub fn run_clause_entry(
    package: &Package,
    request: ClauseRequest,
    parameters: Vec<Value>,
    bounds: &Bounds,
    session: SessionLimits,
) -> Run {
    let mut registry = package.registry();
    run_clause_in(&mut registry, request, parameters, bounds, session)
}

/// Run `request` through the clause entry of `registry`.
pub fn run_clause_in<E: ValueEnvironment + Default + 'static>(
    registry: &mut Registry<FunctionClosure<'_, E>>,
    request: ClauseRequest,
    parameters: Vec<Value>,
    bounds: &Bounds,
    session: SessionLimits,
) -> Run {
    let environment = E::default();
    let mut exec = exec(bounds);
    let result = registry
        .begin_clause(request, parameters, session, &environment, &mut exec)
        .and_then(filament_eval::Session::run);
    Run { result }
}

/// A registry over the closure `[root, imported]`: `imported` is an imported
/// library's package.
pub fn two_package_registry<'g>(
    root: &'g Package,
    imported: &'g Package,
) -> Registry<FunctionClosure<'g, ClosureEnvironment>> {
    let units: Vec<UnitView<'g>> = vec![root.unit(), imported.unit()];
    Registry::new(FunctionClosure::new(units))
}

/// An expression-form request.
pub fn expression_request(expression: &Arc<CheckedExpression>, regime: Regime) -> ClauseRequest {
    ClauseRequest::new(ClauseForm::Expression(Arc::clone(expression)), regime)
}

/// A body-form request rooted at the root of `body` in package `unit`.
pub fn body_request(
    unit: usize,
    body: &Arc<CheckedBody>,
    frame: Vec<Option<Value>>,
    slots: usize,
    regime: Regime,
) -> ClauseRequest {
    body_request_at(unit, body, body.root().id(), frame, slots, regime)
}

/// A body-form request rooted at `root`, a node of `body`'s arena or not.
pub fn body_request_at(
    unit: usize,
    body: &Arc<CheckedBody>,
    root: NodeId,
    frame: Vec<Option<Value>>,
    slots: usize,
    regime: Regime,
) -> ClauseRequest {
    ClauseRequest::new(
        ClauseForm::Body(filament_eval::interp::clause::ClauseBody {
            unit,
            body: Arc::clone(body),
            root,
            slots,
            frame,
        }),
        regime,
    )
}
