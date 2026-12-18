// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked-term fixtures for the interpreter tests: bodies built node by node
//! through `filament-checked`'s `construct` (a dev-dependency only), packages
//! of functions, and drivers that run an application through the registry.
#![allow(dead_code)] // Each integration test uses a different part of this module.

#[path = "fixture.rs"]
pub mod fixture;

use std::collections::BTreeMap;

use filament_checked::construct;
use filament_checked::integer_division::AdmittedIntegerDivision;
use filament_checked::model::dispatch::DispatchTable;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::function::{CheckedFunction, CheckedFunctions, FormedUnits};
use filament_checked::model::scope::CheckedScopeView;
use filament_checked::node::{
    Arithmetic, CheckedLiteral, Connective, ConnectiveOrigin, IntegerDivisionOperator, Node,
    NodeId, OrderedKind,
};
use filament_checked::{CheckedBody, NodeKind};
use filament_eval::accounting::{checked_event, route_event};
use filament_eval::interp::env::ClosureEnvironment;
use filament_eval::interp::view::UnitView;
use filament_eval::interp::{FunctionClosure, FunctionContinuationVerifier};
use filament_eval::{
    CallFailure, CheckedClosure, CheckedOriginMaps, Evaluation, Registry, SessionLimits,
};
use filament_exact::accounting_v2::EventKind;
use filament_exact::{
    DivisionProfile, Integer, IntegerInterval, NodeKey, OrderingOperator, PathSegment, Value,
    ValueType,
};
use filament_semantic_value::declaration::{EqualityOperand, EqualityOperator, TypeEnvironment};
use filament_semantic_value::enumeration::EnumMemberIndex;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::object_closure::ObjectClosure;

pub use fixture::AccountingEvidence;

pub fn key(ordinal: u64) -> NodeKey {
    NodeKey::new("term", vec![PathSegment::Text("pkg".into())], ordinal)
        .expect("a fixture node identity is well formed")
}

pub fn int(n: i64) -> Value {
    Value::Integer(Integer::from(n))
}

pub fn interval(low: i64, high: i64) -> IntegerInterval {
    IntegerInterval::new(Integer::from(low), Integer::from(high)).expect("a non-empty interval")
}

pub fn int_type(low: i64, high: i64) -> ValueType {
    ValueType::Int(interval(low, high))
}

/// A body under construction: children are added before their parents and the
/// last node added is the root.
#[derive(Default)]
pub struct Body {
    nodes: Vec<Node>,
}

impl Body {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, kind: NodeKind<NodeId>, value_type: ValueType) -> NodeId {
        let index = self.nodes.len();
        let location = ExpressionLocation::at(ExpressionOwner::Expression, &[index]);
        self.nodes.push(construct::node(kind, value_type, location));
        construct::node_id(index)
    }

    pub fn literal(&mut self, value: Value, value_type: ValueType) -> NodeId {
        self.add(NodeKind::Literal(CheckedLiteral(value)), value_type)
    }

    pub fn int(&mut self, n: i64) -> NodeId {
        self.literal(int(n), ValueType::Integer)
    }

    pub fn boolean(&mut self, b: bool) -> NodeId {
        self.literal(Value::Boolean(b), ValueType::Boolean)
    }

    pub fn local(&mut self, slot: usize, value_type: ValueType) -> NodeId {
        self.add(NodeKind::Local(slot), value_type)
    }

    pub fn arithmetic(&mut self, op: Arithmetic, left: NodeId, right: NodeId) -> NodeId {
        self.add(NodeKind::Arithmetic(op, left, right), ValueType::Integer)
    }

    pub fn negate(&mut self, operand: NodeId) -> NodeId {
        self.add(NodeKind::Negate(operand), ValueType::Integer)
    }

    pub fn division(
        &mut self,
        operator: IntegerDivisionOperator,
        profile: DivisionProfile,
        left: NodeId,
        right: NodeId,
    ) -> NodeId {
        let selection: Option<AdmittedIntegerDivision> = match operator {
            IntegerDivisionOperator::Mod => None,
            IntegerDivisionOperator::Div | IntegerDivisionOperator::Rem => {
                Some(construct::admitted_integer_division(profile))
            }
        };
        self.add(
            NodeKind::IntegerDivision {
                operator,
                selection,
                left,
                right,
            },
            ValueType::Integer,
        )
    }

    pub fn coerce(&mut self, operand: NodeId, to: IntegerInterval) -> NodeId {
        self.add(NodeKind::Coerce(operand, to.clone()), ValueType::Int(to))
    }

    pub fn equal(&mut self, left: NodeId, right: NodeId) -> NodeId {
        let types = TypeEnvironment::default();
        let checked = types
            .check_equality(
                EqualityOperator::Equal,
                EqualityOperand::typed(ValueType::Integer),
                EqualityOperand::typed(ValueType::Integer),
                &EnumMemberIndex::default(),
            )
            .expect("integer equality checks");
        self.add(
            NodeKind::Equality(EqualityOperator::Equal, Box::new(checked), left, right),
            ValueType::Boolean,
        )
    }

    pub fn order(&mut self, op: OrderingOperator, left: NodeId, right: NodeId) -> NodeId {
        self.add(
            NodeKind::Order(op, OrderedKind::Integers, left, right),
            ValueType::Boolean,
        )
    }

    pub fn connective(&mut self, op: Connective, left: NodeId, right: NodeId) -> NodeId {
        self.add(
            NodeKind::Connective(op, ConnectiveOrigin::Authored, left, right),
            ValueType::Boolean,
        )
    }

    pub fn not(&mut self, operand: NodeId) -> NodeId {
        self.add(NodeKind::Not(operand), ValueType::Boolean)
    }

    pub fn if_(&mut self, condition: NodeId, then: NodeId, otherwise: NodeId) -> NodeId {
        self.add(
            NodeKind::If {
                condition,
                then,
                otherwise,
            },
            ValueType::Integer,
        )
    }

    pub fn call(&mut self, function: usize, arguments: Vec<NodeId>) -> NodeId {
        self.add(
            NodeKind::Call {
                function,
                arguments,
            },
            ValueType::Integer,
        )
    }

    pub fn finish(self) -> CheckedBody {
        construct::checked_body(construct::body_identity(), self.nodes).expect("a non-empty body")
    }
}

pub fn function(
    identity: NodeKey,
    name: &str,
    parameters: Vec<ValueType>,
    result: ValueType,
    body: CheckedBody,
) -> CheckedFunction {
    let slots = body.frame_slots(parameters.len());
    let parameters = parameters
        .into_iter()
        .enumerate()
        .map(|(index, value_type)| (format!("p{index}"), value_type))
        .collect();
    construct::checked_function(
        identity,
        name.into(),
        parameters,
        result,
        body,
        slots,
        FormedUnits::default(),
        true,
        true,
    )
}

pub fn expression(parameters: Vec<ValueType>, body: CheckedBody) -> CheckedExpression {
    let slots = body.frame_slots(parameters.len());
    let parameters = parameters
        .into_iter()
        .enumerate()
        .map(|(index, value_type)| (format!("p{index}"), value_type))
        .collect();
    construct::checked_expression(parameters, body, slots, construct::formed_units(Vec::new()))
}

/// One checked package: its functions, an empty scope and no dispatch table.
pub struct Package {
    pub functions: CheckedFunctions,
    pub scope: CheckedScopeView,
    pub dispatch: Vec<DispatchTable>,
}

impl Package {
    pub fn new(functions: Vec<CheckedFunction>) -> Self {
        Self::with_types(functions, TypeEnvironment::default())
    }

    pub fn with_types(functions: Vec<CheckedFunction>, types: TypeEnvironment) -> Self {
        let scope = construct::checked_scope_view(
            types,
            Vec::new(),
            Vec::new(),
            construct::operation_table(),
            BTreeMap::new(),
            false,
            EnumMemberIndex::default(),
            Vec::new(),
            Vec::new(),
        );
        Self {
            functions: construct::checked_functions(functions),
            scope,
            dispatch: Vec::new(),
        }
    }

    pub fn unit(&self) -> UnitView<'_> {
        UnitView {
            functions: &self.functions,
            scope: &self.scope,
            dispatch: &self.dispatch,
        }
    }

    pub fn graph(&self) -> filament_checked::CheckedGraph {
        fixture::graph(&self.functions, &self.scope, &self.dispatch, [])
    }

    pub fn registry(&self) -> Registry<FunctionClosure<'_, ClosureEnvironment>> {
        self.registry_for()
    }

    pub fn registry_for<E: filament_eval::interp::env::ValueEnvironment + 'static>(
        &self,
    ) -> Registry<FunctionClosure<'_, E>> {
        Registry::qualified(
            FunctionClosure::new(vec![self.unit()]),
            FunctionContinuationVerifier,
        )
    }
}

pub fn environment() -> ClosureEnvironment {
    ClosureEnvironment::new(ObjectClosure::default())
}

pub fn call_account<C: CheckedClosure>(
    registry: &Registry<C>,
    origins: &dyn filament_eval::CheckedOrigins,
    callable: &NodeKey,
    work_units: u64,
) -> filament_eval::accounting::Account {
    let first = registry
        .closure()
        .root_call_site(callable, origins)
        .map_or_else(
            || route_event(EventKind::FunctionCall, 1, 0),
            |origin| checked_event(EventKind::FunctionCall, origin.root, 0),
        );
    fixture::account(work_units, first)
}

/// Apply `callable` to `arguments` in `package` at `work_units`.
pub fn call(
    package: &Package,
    callable: &NodeKey,
    arguments: Vec<Value>,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, AccountingEvidence) {
    let mut registry = package.registry();
    let environment = environment();
    let graph = package.graph();
    let units = [&graph];
    let origins = CheckedOriginMaps {
        units: &units,
        expression: None,
    };
    let mut account = call_account(&registry, &origins, callable, work_units);
    let mut cursor = account.cursor();
    let result = registry
        .begin_call(
            callable.clone(),
            arguments,
            SessionLimits::default(),
            &environment,
            &origins,
            &mut cursor,
        )
        .and_then(filament_eval::Session::run);
    (result, AccountingEvidence::at(&cursor))
}

/// The integer a completed evaluation holds.
pub fn completed_int(evaluation: &Evaluation) -> Option<Integer> {
    match &evaluation.outcome {
        filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(
            Value::Integer(value),
        )) => Some(value.clone()),
        _ => None,
    }
}

/// `function count(n: Int[0, limit]): Integer = if n = 0 then 0 else count(n - 1) + 1`.
pub fn count_function(identity: NodeKey, limit: i64) -> CheckedFunction {
    count_function_at(identity, limit, 0)
}

/// As [`count_function`], for a function that sits at `index` in its package.
pub fn count_function_at(identity: NodeKey, limit: i64, index: usize) -> CheckedFunction {
    let domain = interval(0, limit);
    let mut body = Body::new();
    let n = body.local(0, ValueType::Int(domain.clone()));
    let zero = body.int(0);
    let is_zero = body.equal(n, zero);
    let then = body.int(0);
    let n_again = body.local(0, ValueType::Int(domain.clone()));
    let one = body.int(1);
    let predecessor = body.arithmetic(Arithmetic::Subtract, n_again, one);
    let narrowed = body.coerce(predecessor, domain.clone());
    let recursive = body.call(index, vec![narrowed]);
    let plus_one = body.int(1);
    let sum = body.arithmetic(Arithmetic::Add, recursive, plus_one);
    body.if_(is_zero, then, sum);
    function(
        identity,
        "count",
        vec![ValueType::Int(domain)],
        ValueType::Integer,
        body.finish(),
    )
}

/// Evaluate `expression` with `parameters` in `package` at `work_units`.
pub fn evaluate(
    package: &Package,
    expression: CheckedExpression,
    parameters: Vec<Value>,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, AccountingEvidence) {
    let mut registry = package.registry();
    let environment = environment();
    let graph = package.graph();
    let units = [&graph];
    let tables = fixture::Tables::new("expression", [expression.body()]);
    let origins = CheckedOriginMaps {
        units: &units,
        expression: Some(tables.expression()),
    };
    let input = filament_eval::interp::input::InterpInput::Checked(std::sync::Arc::new(expression));
    let first = registry
        .closure()
        .expression_root_site(&input, &origins)
        .map_or_else(
            || route_event(EventKind::Span, 1, 0),
            |origin| checked_event(EventKind::Span, origin.root, 0),
        );
    let mut account = fixture::account(work_units, first);
    let mut cursor = account.cursor();
    let result = registry
        .begin_expression(
            input,
            parameters,
            SessionLimits::default(),
            &environment,
            &origins,
            &mut cursor,
        )
        .and_then(filament_eval::Session::run);
    (result, AccountingEvidence::at(&cursor))
}

/// Run `body` on a thread with a 512 KiB stack.
pub fn on_small_stack<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(body)
        .expect("a thread spawns")
        .join()
        .expect("the run neither overflows the stack nor panics")
}

pub fn big(n: i64) -> Integer {
    Integer::from(n)
}

/// As [`function`], with the by-name flag chosen: a function no plain named
/// call resolves, which a checked call node still names by identity.
pub fn function_by_name(
    identity: NodeKey,
    name: &str,
    parameters: Vec<ValueType>,
    result: ValueType,
    body: CheckedBody,
    callable_by_name: bool,
) -> CheckedFunction {
    let slots = body.frame_slots(parameters.len());
    let parameters = parameters
        .into_iter()
        .enumerate()
        .map(|(index, value_type)| (format!("p{index}"), value_type))
        .collect();
    construct::checked_function(
        identity,
        name.into(),
        parameters,
        result,
        body,
        slots,
        FormedUnits::default(),
        callable_by_name,
        true,
    )
}
