// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fixtures for the clause-entry tests: a clause environment that answers from
//! maps and records its reports, reference and population builders, and
//! drivers that run a request through `Registry::begin_clause`.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use filament_checked::key::DeclarationKey;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::NodeId;
use filament_checked::CheckedBody;
use filament_eval::accounting::{checked_event, route_event, Account};
use filament_eval::interp::clause::{
    ClauseEnvironment, ClauseForm, ClauseRequest, PopulationRead, Regime, Side,
};
use filament_eval::interp::env::{ClosureEnvironment, ObservedRead, QueryAnswer, ValueEnvironment};
use filament_eval::interp::input::InterpInput;
use filament_eval::interp::view::UnitView;
use filament_eval::interp::{FunctionClosure, FunctionContinuationVerifier};
use filament_eval::{
    CallFailure, CheckedClosure, CheckedOriginMaps, Evaluation, Registry, SessionLimits,
};
use filament_exact::accounting_v2::{Cursor, EventKind};
use filament_exact::{
    CollectionKind, CollectionType, EffectiveId, LimitKind, ObjectId, ObjectReference,
    OriginalDeclarationKey, PopulationId, ScalarLimits, UniverseId, Value, ValueType,
};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};

use super::term::{fixture, key, AccountingEvidence, Package};

/// The scalar limits every run of a comparison shares: `work_units` as given,
/// every other counter generous.
pub fn limits(work_units: u64) -> ScalarLimits {
    let limit = u64::MAX / 2;
    ScalarLimits {
        integer_bits: limit,
        decimal_digits: limit,
        scale_expansion: limit,
        text_input_bytes: limit,
        text_scalars: limit,
        normalized_scalars: limit,
        unit_edges: limit,
        value_occurrences: limit,
        work_units,
        result_units: limit,
        projection_bytes: 0,
    }
}

/// The location `Body::add` gives the node at arena `index`.
pub fn location(index: usize) -> ExpressionLocation {
    ExpressionLocation::at(ExpressionOwner::Expression, &[index])
}

/// The object type of every fixture reference.
pub fn object_type() -> EffectiveId {
    EffectiveId::new(None, OriginalDeclarationKey::new("p", "Thing"))
}

/// The reference to the fixture object `name`.
pub fn reference(name: &str) -> ObjectReference {
    ObjectReference::new(
        UniverseId::new(key(900)),
        object_type(),
        ObjectId::new(name).expect("a fixture object name"),
    )
}

/// `Set<Reference<Thing>>`, the type of a population read.
pub fn population_type() -> ValueType {
    ValueType::collection(CollectionType::new(
        CollectionKind::Set,
        ValueType::Reference(object_type()),
        None,
    ))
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
                members: members.clone(),
            }
        })
    }

    fn history(&self, side: Side, object: &ObjectReference, field: &str) -> Option<Value> {
        let map = match side {
            Side::Own => &self.own_history,
            Side::Pre => &self.pre_history,
        };
        map.get(&(object.clone(), field.to_owned())).cloned()
    }

    fn pre_anchored(&self, _population: &PopulationId) -> bool {
        false
    }

    fn pre_all_instances(
        &self,
        _population: &PopulationId,
        _cursor: &mut Cursor<'_>,
    ) -> QueryAnswer {
        QueryAnswer::Fault(InternalFault::new("stub", "no-pre-anchor"))
    }

    fn pre_lookup(
        &self,
        _population: &PopulationId,
        _reference: &ObjectReference,
        _absence: AbsenceMode,
        _cursor: &mut Cursor<'_>,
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

/// What one run left behind: its result and the Cursor's paid and pending state.
#[derive(Debug)]
pub struct Run {
    /// The terminal evaluation or the failure.
    pub result: Result<Evaluation, CallFailure>,
    /// The actual caller-owned accounting snapshot.
    pub evidence: AccountingEvidence,
}

impl Run {
    /// Read a counter from the actual Cursor snapshot.
    pub fn consumed(&self, counter: LimitKind) -> u64 {
        self.evidence.consumed(counter)
    }

    /// Whether no logical grant was committed during the run.
    pub fn has_no_paid_counters(&self) -> bool {
        LimitKind::ALL
            .iter()
            .all(|counter| self.evidence.consumed(*counter) == 0)
    }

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

/// Run `expression` through the value entry.
pub fn run_value_entry(
    package: &Package,
    expression: &CheckedExpression,
    parameters: Vec<Value>,
    scalar: ScalarLimits,
    session: SessionLimits,
) -> Run {
    let mut registry = package.registry();
    let environment = ClosureEnvironment::default();
    let graph = package.graph();
    let units = [&graph];
    let tables = fixture::Tables::new("expression", [expression.body()]);
    let origins = CheckedOriginMaps {
        units: &units,
        expression: Some(tables.expression()),
    };
    let input = InterpInput::Checked(Arc::new(expression.clone()));
    let first = registry
        .closure()
        .expression_root_site(&input, &origins)
        .map_or_else(
            || route_event(EventKind::Span, 1, 0),
            |origin| checked_event(EventKind::Span, origin.root, 0),
        );
    let mut account = Account::new(scalar, first).expect("valid clause fixture account");
    let mut cursor = account.cursor();
    let result = registry
        .begin_expression(
            input,
            parameters,
            session,
            &environment,
            &origins,
            &mut cursor,
        )
        .and_then(filament_eval::Session::run);
    Run {
        result,
        evidence: AccountingEvidence::at(&cursor),
    }
}

/// Run `request` through the clause entry over `package`.
pub fn run_clause_entry(
    package: &Package,
    request: ClauseRequest,
    parameters: Vec<Value>,
    scalar: ScalarLimits,
    session: SessionLimits,
) -> Run {
    let mut registry = package.registry();
    run_clause_in(
        &mut registry,
        &[package],
        request,
        parameters,
        scalar,
        session,
    )
}

/// Run `request` through the clause entry of `registry`.
pub fn run_clause_in<E: ValueEnvironment + Default + 'static>(
    registry: &mut Registry<FunctionClosure<'_, E>>,
    packages: &[&Package],
    request: ClauseRequest,
    parameters: Vec<Value>,
    scalar: ScalarLimits,
    session: SessionLimits,
) -> Run {
    let environment = E::default();
    let body = match request.form() {
        ClauseForm::Body(body) => Some((body.unit, body.body.as_ref())),
        ClauseForm::Expression(_) => None,
    };
    let graphs: Vec<_> = packages
        .iter()
        .enumerate()
        .map(|(index, package)| {
            let extra = body
                .filter(|(unit, _)| *unit == index)
                .map(|(_, body)| body);
            fixture::graph(&package.functions, &package.scope, &package.dispatch, extra)
        })
        .collect();
    let units: Vec<_> = graphs.iter().collect();
    let tables = match request.form() {
        ClauseForm::Expression(expression) => {
            Some(fixture::Tables::new("expression", [expression.body()]))
        }
        ClauseForm::Body(_) => None,
    };
    let origins = CheckedOriginMaps {
        units: &units,
        expression: tables.as_ref().map(fixture::Tables::expression),
    };
    let input = InterpInput::Clause(Arc::new(request.clone()));
    let first = registry
        .closure()
        .expression_root_site(&input, &origins)
        .map_or_else(
            || route_event(EventKind::Span, 1, 0),
            |origin| checked_event(EventKind::Span, origin.root, 0),
        );
    let mut account = Account::new(scalar, first).expect("valid clause fixture account");
    let mut cursor = account.cursor();
    let result = registry
        .begin_clause(
            request,
            parameters,
            session,
            &environment,
            &origins,
            &mut cursor,
        )
        .and_then(filament_eval::Session::run);
    Run {
        result,
        evidence: AccountingEvidence::at(&cursor),
    }
}

/// A registry over the closure `[root, imported]`: `imported` is an imported
/// library's package.
pub fn two_package_registry<'g>(
    root: &'g Package,
    imported: &'g Package,
) -> Registry<FunctionClosure<'g, ClosureEnvironment>> {
    let units: Vec<UnitView<'g>> = vec![root.unit(), imported.unit()];
    Registry::qualified(FunctionClosure::new(units), FunctionContinuationVerifier)
}

/// An expression-form request.
pub fn expression_request(expression: &CheckedExpression, regime: Regime) -> ClauseRequest {
    ClauseRequest::new(ClauseForm::Expression(Arc::new(expression.clone())), regime)
}

/// A body-form request rooted at the root of `body` in package `unit`.
pub fn body_request(
    unit: usize,
    body: &CheckedBody,
    frame: Vec<Option<Value>>,
    slots: usize,
    regime: Regime,
) -> ClauseRequest {
    body_request_at(unit, body, body.root().id(), frame, slots, regime)
}

/// A body-form request rooted at `root`, a node of `body`'s arena or not.
pub fn body_request_at(
    unit: usize,
    body: &CheckedBody,
    root: NodeId,
    frame: Vec<Option<Value>>,
    slots: usize,
    regime: Regime,
) -> ClauseRequest {
    ClauseRequest::new(
        ClauseForm::Body(filament_eval::interp::clause::ClauseBody {
            unit,
            body: Arc::new(body.clone()),
            root,
            slots,
            frame: frame.into(),
        }),
        regime,
    )
}
