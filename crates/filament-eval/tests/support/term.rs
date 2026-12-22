// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked-term fixtures for the interpreter tests: bodies built node by node
//! through `filament-checked`'s `construct` (a dev-dependency only), packages
//! of functions, and drivers that run an application through the registry.
#![allow(dead_code)] // Each integration test uses a different part of this module.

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
use filament_eval::interp::FunctionClosure;
use filament_eval::interp::env::ClosureEnvironment;
use filament_eval::interp::view::UnitView;
use filament_eval::origins::CheckedOriginMaps;
use filament_eval::{CallFailure, Evaluation, Exec, Registry, SessionLimits, StorageLimits};
use filament_exact::{
    Bounds, Cancel, DivisionProfile, Integer, IntegerInterval, NodeKey, OrderingOperator,
    PathSegment, StorageBudget, StorageClass, Value, ValueLimits, ValueType,
};
use filament_semantic_value::declaration::{EqualityOperand, EqualityOperator, TypeEnvironment};
use filament_semantic_value::enumeration::EnumMemberIndex;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::object_closure::ObjectClosure;

/// Value limits that no fixture reaches.
pub fn limits() -> ValueLimits {
    let limit = u64::MAX / 2;
    ValueLimits {
        integer_bits: limit,
        decimal_digits: limit,
        scale_expansion: limit,
        text_input_bytes: limit,
        text_scalars: limit,
        normalized_scalars: limit,
        unit_edges: limit,
        value_occurrences: limit,
    }
}

/// Generous bounds with a fresh cancellation handle.
pub fn bounds() -> Bounds {
    Bounds::new(limits(), Cancel::new())
}

/// Generous bounds that observe `cancel`.
pub fn bounds_with(cancel: Cancel) -> Bounds {
    Bounds::new(limits(), cancel)
}

/// A fresh execution over `bounds` with no origins and default storage.
pub fn exec(bounds: &Bounds) -> Exec<'_> {
    Exec::new(bounds, &NO_ORIGINS, StorageLimits::default())
}

/// A generous workspace owner for fixture construction.
pub fn storage() -> StorageBudget {
    StorageBudget::new(StorageClass::Workspace, u64::MAX / 2)
}

pub fn key(ordinal: u64) -> NodeKey {
    NodeKey::construct(
        "term".into(),
        vec![PathSegment::Text("pkg".into())],
        ordinal,
        &bounds(),
        &storage(),
    )
    .expect("a fixture node identity is well formed")
}

pub fn int(n: i64) -> Value {
    Value::Integer(Integer::from(n))
}

pub fn interval(low: i64, high: i64) -> IntegerInterval {
    IntegerInterval::construct(
        Integer::from(low),
        Integer::from(high),
        &bounds(),
        &storage(),
    )
    .expect("a non-empty interval")
}

/// An owned copy of `interval`.
pub fn copy_interval(interval: &IntegerInterval) -> IntegerInterval {
    interval
        .checked_copy(&bounds(), &storage())
        .expect("an interval copies")
}

/// An owned copy of `value_type`.
pub fn copy_type(value_type: &ValueType) -> ValueType {
    value_type
        .checked_copy(&bounds(), &storage())
        .expect("a type copies")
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
        let copy = to.checked_copy(&bounds(), &storage()).expect("a copy");
        self.add(NodeKind::Coerce(operand, copy), ValueType::Int(to))
    }

    pub fn equal(&mut self, left: NodeId, right: NodeId) -> NodeId {
        let types = TypeEnvironment::default();
        let checked = types
            .check_equality(
                EqualityOperator::Equal,
                EqualityOperand::typed(ValueType::Integer),
                EqualityOperand::typed(ValueType::Integer),
                &EnumMemberIndex::default(),
                &bounds(),
                &storage(),
            )
            .expect("integer equality checks");
        self.add(
            NodeKind::Equality(
                EqualityOperator::Equal,
                std::sync::Arc::new(checked),
                left,
                right,
            ),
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

    pub fn registry(&self) -> Registry<FunctionClosure<'_, ClosureEnvironment>> {
        self.registry_for()
    }

    pub fn registry_for<E: filament_eval::interp::env::ValueEnvironment + 'static>(
        &self,
    ) -> Registry<FunctionClosure<'_, E>> {
        Registry::new(FunctionClosure::new(vec![self.unit()]))
    }
}

pub fn environment() -> ClosureEnvironment {
    ClosureEnvironment::new(ObjectClosure::default())
}

/// The checked origins of a fixture: none.
pub const NO_ORIGINS: CheckedOriginMaps<'static> = CheckedOriginMaps {
    units: &[],
    expression: None,
};

/// Apply `callable` to `arguments` in `package`.
pub fn call(
    package: &Package,
    callable: &NodeKey,
    arguments: Vec<Value>,
) -> Result<Evaluation, CallFailure> {
    let bounds = bounds();
    let mut exec = Exec::new(&bounds, &NO_ORIGINS, StorageLimits::default());
    call_with(package, callable, arguments, &mut exec)
}

/// Apply `callable` to `arguments` in `package` under `exec`.
pub fn call_with(
    package: &Package,
    callable: &NodeKey,
    arguments: Vec<Value>,
    exec: &mut Exec<'_>,
) -> Result<Evaluation, CallFailure> {
    let mut registry = package.registry();
    let environment = environment();
    registry
        .begin_call(
            callable.clone(),
            arguments,
            SessionLimits::default(),
            &environment,
            exec,
        )
        .and_then(filament_eval::Session::run)
}

/// The integer a completed evaluation holds.
pub fn completed_int(evaluation: &Evaluation) -> Option<Integer> {
    match &evaluation.outcome {
        filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(
            Value::Integer(value),
        )) => value.checked_copy(&bounds(), &storage()).ok(),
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
    let n = body.local(0, ValueType::Int(copy_interval(&domain)));
    let zero = body.int(0);
    let is_zero = body.equal(n, zero);
    let then = body.int(0);
    let n_again = body.local(0, ValueType::Int(copy_interval(&domain)));
    let one = body.int(1);
    let predecessor = body.arithmetic(Arithmetic::Subtract, n_again, one);
    let narrowed = body.coerce(predecessor, copy_interval(&domain));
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

/// Evaluate `expression` with `parameters` in `package`.
pub fn evaluate(
    package: &Package,
    expression: CheckedExpression,
    parameters: Vec<Value>,
) -> Result<Evaluation, CallFailure> {
    evaluate_under(&bounds(), package, expression, parameters)
}

/// Evaluate `expression` under the given `bounds`.
pub fn evaluate_under(
    bounds: &Bounds,
    package: &Package,
    expression: CheckedExpression,
    parameters: Vec<Value>,
) -> Result<Evaluation, CallFailure> {
    let mut exec = Exec::new(bounds, &NO_ORIGINS, StorageLimits::default());
    let mut registry = package.registry();
    let environment = environment();
    registry
        .begin_expression(
            filament_eval::interp::input::InterpInput::Checked(std::sync::Arc::new(expression)),
            parameters,
            SessionLimits::default(),
            &environment,
            &mut exec,
        )
        .and_then(filament_eval::Session::run)
}

/// Run `body` on a thread with a 512 KiB stack.
pub fn on_small_stack<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    on_stack(512 * 1024, body)
}

/// Run `body` on a thread with a stack of `bytes`.
pub fn on_stack<T: Send + 'static>(bytes: usize, body: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(bytes)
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
