// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fixtures for the S2b-S5 node-family tests: composite declarations, node
//! builders over [`term::Body`], and readers for an evaluation's outcome.
//!
//! Every expected value in the tests is derived by hand from the FSpec
//! definitions. None is read from a product run.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use filament_checked::node::{CaseArm, IndexedKind, NodeId, RecordField, RecordSlot};
use filament_checked::NodeKind;
use filament_eval::{Evaluation, FamilyOutcome};
use filament_exact::{
    FieldValue, Identifier, Integer, NodeKey, Outcome, Presence, SemanticStop, Stop, Undefined,
    UnionMember, Value, ValueType, VariantId,
};
use filament_semantic_value::declaration::{
    CompositeDeclaration, CompositeShape, FieldDeclaration, TypeEnvironment,
    TypeEnvironmentLimits, UnionMemberDeclaration,
};

use super::term::{bounds, completed_int, int, int_type, key, storage, Body};

/// The tuple `Pair(Boolean, Integer)`.
pub fn pair_key() -> NodeKey {
    key(50)
}

/// The record `Cfg { a: Int[0, 9]; b: Int[0, 9]? }`.
pub fn cfg_key() -> NodeKey {
    key(51)
}

/// The union handle of `Shape`, declared `Empty | Rect(Integer, Integer) |
/// Circle(Integer)`.
pub fn shape_handle() -> NodeKey {
    key(52)
}

/// The sealed final key of `Shape`.
pub fn shape_key() -> NodeKey {
    key(53)
}

/// Member positions of `Shape`, in declaration order.
pub const EMPTY: usize = 0;
pub const RECT: usize = 1;
pub const CIRCLE: usize = 2;

fn ident(name: &str) -> Identifier {
    Identifier::construct(name.into(), &bounds(), &storage()).expect("a fixture identifier")
}

fn binding(name: &str) -> UnionMember {
    UnionMember::construct(shape_key(), name.into(), &bounds(), &storage()).expect("a fixture union member")
}

/// A type environment holding `Pair`, `Cfg` and the sealed union `Shape`.
pub fn types() -> TypeEnvironment {
    let pair = CompositeDeclaration::new(
        pair_key(),
        "Pair",
        CompositeShape::Tuple(vec![ValueType::Boolean, ValueType::Integer]),
    );
    let cfg = CompositeDeclaration::new(
        cfg_key(),
        "Cfg",
        CompositeShape::Record(vec![
            FieldDeclaration::new("a", int_type(0, 9), Presence::Required),
            FieldDeclaration::new("b", int_type(0, 9), Presence::Optional),
        ]),
    );
    let shape = CompositeDeclaration::new(
        shape_handle(),
        "Shape",
        CompositeShape::Union(vec![
            UnionMemberDeclaration::resolved(ident("Empty"), vec![]),
            UnionMemberDeclaration::resolved(
                ident("Rect"),
                vec![ValueType::Integer, ValueType::Integer],
            ),
            UnionMemberDeclaration::resolved(
                ident("Circle"),
                vec![ValueType::Integer],
            ),
        ]),
    );
    let mut types = TypeEnvironment::bounded(
        [pair, cfg, shape],
        [],
        TypeEnvironmentLimits::default(),
        &bounds(),
        &storage(),
    )
    .expect("the declarations admit");
    types
        .seal_union_verified(
            shape_handle(),
            shape_key(),
            vec![binding("Empty"), binding("Rect"), binding("Circle")],
            &bounds(),
            &storage(),
        )
        .expect("the union seals");
    types
}

/// The variant `name` of `Shape`.
pub fn variant(name: &str) -> VariantId {
    VariantId::construct(shape_key(), name.into(), &bounds(), &storage()).expect("a fixture variant")
}

/// `Pair(first, second)`.
pub fn pair(body: &mut Body, first: NodeId, second: NodeId) -> NodeId {
    body.add(
        NodeKind::Tuple {
            declaration: pair_key(),
            arguments: vec![first, second],
        },
        ValueType::Composite(pair_key()),
    )
}

/// `operand[position]` over a tuple.
pub fn project(
    body: &mut Body,
    operand: NodeId,
    declaration: NodeKey,
    position: usize,
    value_type: ValueType,
) -> NodeId {
    body.add(
        NodeKind::TupleProject {
            operand,
            declaration,
            position,
        },
        value_type,
    )
}

/// `Cfg { a: a, b: b }` where `b` is absent when `None`.
pub fn cfg(body: &mut Body, a: NodeId, b: Option<NodeId>) -> NodeId {
    body.add(
        NodeKind::Record {
            declaration: cfg_key(),
            slots: vec![
                RecordSlot::Present(a),
                b.map_or(RecordSlot::Absent, RecordSlot::Present),
            ],
        },
        ValueType::Composite(cfg_key()),
    )
}

/// `operand.name` over `Cfg`.
pub fn field(body: &mut Body, operand: NodeId, name: &str, optional: bool) -> NodeId {
    body.add(
        NodeKind::Field {
            operand,
            field: RecordField::new(cfg_key(), name),
            optional,
        },
        int_type(0, 9),
    )
}

/// `present(operand)`.
pub fn present(body: &mut Body, operand: NodeId) -> NodeId {
    body.add(NodeKind::Present(operand), ValueType::Boolean)
}

/// `value(operand)`.
pub fn value_of(body: &mut Body, operand: NodeId) -> NodeId {
    body.add(NodeKind::Value(operand), int_type(0, 9))
}

/// `Shape::member(arguments..)`.
pub fn shape_value(body: &mut Body, member: usize, arguments: Vec<NodeId>) -> NodeId {
    body.add(
        NodeKind::UnionValue {
            declaration: shape_key(),
            member,
            arguments,
        },
        ValueType::Composite(shape_key()),
    )
}

/// `let slot = value in inner`.
pub fn let_in(body: &mut Body, slot: usize, value: NodeId, inner: NodeId) -> NodeId {
    body.add(
        NodeKind::Let {
            slot,
            name: format!("v{slot}"),
            value,
            body: inner,
        },
        ValueType::Integer,
    )
}

/// One `case` arm of `Shape`.
pub fn arm(member: usize, binders: Vec<usize>, body: NodeId) -> CaseArm {
    CaseArm {
        member,
        names: binders.iter().map(|slot| format!("b{slot}")).collect(),
        binders,
        body,
    }
}

/// `case scrutinee { arms }` over `Shape`, an `Integer` result.
pub fn case(body: &mut Body, scrutinee: NodeId, arms: Vec<CaseArm>) -> NodeId {
    body.add(
        NodeKind::Case {
            scrutinee,
            declaration: shape_key(),
            arms,
        },
        ValueType::Integer,
    )
}

/// `collection[index]`.
pub fn index(
    body: &mut Body,
    collection: NodeId,
    index: NodeId,
    kind: IndexedKind,
    value_type: ValueType,
) -> NodeId {
    body.add(
        NodeKind::Index {
            collection,
            index,
            kind,
        },
        value_type,
    )
}

/// The integer a completed evaluation holds.
pub fn int_result(evaluation: &Evaluation) -> Option<Integer> {
    completed_int(evaluation)
}

/// The Boolean a completed evaluation holds.
pub fn bool_result(evaluation: &Evaluation) -> Option<bool> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(value))) => Some(*value),
        _ => None,
    }
}

/// The undefined reason of an undefined evaluation.
pub fn undefined(evaluation: &Evaluation) -> Option<&Undefined> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            reason,
        )))) => Some(reason),
        _ => None,
    }
}

/// The stop of a stopped evaluation, of any kind.
pub fn stopped(evaluation: &Evaluation) -> Option<&Stop> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(stop)) => Some(stop),
        _ => None,
    }
}

/// A present integer slot value.
pub fn present_int(n: i64) -> FieldValue {
    FieldValue::Present(int(n))
}
