// SPDX-License-Identifier: AGPL-3.0-or-later
//! Structured nodes (S2b): `Let`, tuples, record field reads, `present` and
//! `value`, unions with `case`, and collection index reads.
//!
//! Every expectation is derived by hand from the FSpec definitions.

#[path = "support_family/mod.rs"]
mod family;
#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, IndexedKind};
use filament_exact::{
    form_collection, from_admitted_map, CollectionKind, CollectionType, Integer, MapType, Outcome,
    Undefined, Value, ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{big, bounds, evaluate, expression, int, storage, Body, Package};

use family::{
    arm, bool_result, case, cfg, field, index, int_result, let_in, pair, present, project,
    shape_value, types, undefined, value_of, CIRCLE, EMPTY, RECT,
};

fn package() -> Package {
    Package::with_types(Vec::new(), types())
}

fn at(index: usize) -> ExpressionLocation {
    ExpressionLocation::at(ExpressionOwner::Expression, &[index])
}

#[test]
#[trace("FR-015-AC-8")]
fn let_binds_its_value_for_the_body() {
    let mut body = Body::new();
    let five = body.int(5);
    let local = body.local(0, ValueType::Integer);
    let one = body.int(1);
    let sum = body.arithmetic(Arithmetic::Add, local, one);
    let_in(&mut body, 0, five, sum);
    let result = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    let evaluation = result.expect("the let evaluates");
    assert_eq!(int_result(&evaluation), Some(big(6)));
}

#[test]
#[trace("FR-015-AC-8")]
fn a_tuple_position_read_returns_the_position_value() {
    // `Pair(true, 7)[1]`.
    let mut body = Body::new();
    let flag = body.boolean(true);
    let seven = body.int(7);
    let tuple = pair(&mut body, flag, seven);
    project(&mut body, tuple, family::pair_key(), 1, ValueType::Integer);
    let result = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    let evaluation = result.expect("the projection evaluates");
    assert_eq!(int_result(&evaluation), Some(big(7)));
}

#[test]
#[trace("FR-015-AC-8")]
fn a_required_field_reads_its_value() {
    // `Cfg { a: 3, b: 4 }.a`.
    let mut body = Body::new();
    let three = body.int(3);
    let four = body.int(4);
    let record = cfg(&mut body, three, Some(four));
    field(&mut body, record, "a", false);
    let result = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    assert_eq!(
        int_result(&result.expect("the read evaluates")),
        Some(big(3))
    );
}

#[test]
#[trace("FR-015-AC-8")]
fn present_and_value_read_an_optional_field() {
    for (slot, present_value) in [(Some(4), true), (None, false)] {
        let mut body = Body::new();
        let three = body.int(3);
        let b = slot.map(|n| body.int(n));
        let record = cfg(&mut body, three, b);
        let optional = field(&mut body, record, "b", true);
        present(&mut body, optional);
        let result = evaluate(
            &package(),
            expression(Vec::new(), body.finish()),
            Vec::new(),
        );
        assert_eq!(
            bool_result(&result.expect("present evaluates")),
            Some(present_value)
        );
    }

    let mut body = Body::new();
    let three = body.int(3);
    let four = body.int(4);
    let record = cfg(&mut body, three, Some(four));
    let optional = field(&mut body, record, "b", true);
    value_of(&mut body, optional);
    let result = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    assert_eq!(int_result(&result.expect("value evaluates")), Some(big(4)));
}

#[test]
#[trace("FR-015-AC-8")]
fn value_of_an_absent_field_is_undefined_none_value_at_the_value_node() {
    let mut body = Body::new();
    let three = body.int(3);
    let record = cfg(&mut body, three, None);
    let optional = field(&mut body, record, "b", true);
    let value = value_of(&mut body, optional);
    let result = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    let evaluation = result.expect("the read stops with an outcome");
    assert_eq!(undefined(&evaluation), Some(&Undefined::NoneValue));
    assert_eq!(evaluation.location, Some(at(value.index())));
}

/// `case s { Empty => 0, Rect(w, h) => w * h, Circle(r) => r * r * r }`.
fn area_of(member: usize, arguments: &[i64]) -> Body {
    let mut body = Body::new();
    let arguments = arguments.iter().map(|n| body.int(*n)).collect();
    let scrutinee = shape_value(&mut body, member, arguments);
    let empty = body.int(0);
    let w = body.local(0, ValueType::Integer);
    let h = body.local(1, ValueType::Integer);
    let rect = body.arithmetic(Arithmetic::Multiply, w, h);
    let r = body.local(2, ValueType::Integer);
    let r_again = body.local(2, ValueType::Integer);
    let square = body.arithmetic(Arithmetic::Multiply, r, r_again);
    let r_third = body.local(2, ValueType::Integer);
    let cube = body.arithmetic(Arithmetic::Multiply, square, r_third);
    case(
        &mut body,
        scrutinee,
        vec![
            arm(EMPTY, vec![], empty),
            arm(RECT, vec![0, 1], rect),
            arm(CIRCLE, vec![2], cube),
        ],
    );
    body
}

#[test]
#[trace("FR-015-AC-8")]
fn case_selects_the_arm_of_the_active_member() {
    let rows: [(usize, &[i64], i64); 3] = [(EMPTY, &[], 0), (RECT, &[2, 3], 6), (CIRCLE, &[3], 27)];
    for (member, payload, area) in rows {
        let result = evaluate(
            &package(),
            expression(Vec::new(), area_of(member, payload).finish()),
            Vec::new(),
        );
        assert_eq!(
            int_result(&result.expect("the case evaluates")),
            Some(big(area)),
            "member {member}"
        );
    }
}

fn sequence_type() -> ValueType {
    ValueType::collection(
        CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None),
        &bounds(),
        &storage(),
    )
    .expect("a sequence type")
}

fn sequence(values: &[i64]) -> Value {
    let collection_type = CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None);
    match form_collection(
        &collection_type,
        values.iter().map(|n| int(*n)).collect(),
        &bounds(),
        &storage(),
    ) {
        Outcome::Completed(value) => value,
        Outcome::Stopped(stop) => panic!("a fixture sequence stopped: {stop:?}"),
    }
}

fn read_sequence(position: i64, values: &[i64]) -> (Option<Integer>, bool) {
    let mut body = Body::new();
    let collection = body.local(0, sequence_type());
    let at_position = body.int(position);
    index(
        &mut body,
        collection,
        at_position,
        IndexedKind::Sequence,
        ValueType::Integer,
    );
    let result = evaluate(
        &package(),
        expression(vec![sequence_type()], body.finish()),
        vec![sequence(values)],
    );
    let evaluation = result.expect("the index evaluates");
    (
        int_result(&evaluation),
        undefined(&evaluation) == Some(&Undefined::NoElement),
    )
}

#[test]
#[trace("FR-015-AC-8")]
fn a_sequence_index_reads_the_element_at_the_position() {
    let mut body = Body::new();
    let collection = body.local(0, sequence_type());
    let one = body.int(1);
    index(
        &mut body,
        collection,
        one,
        IndexedKind::Sequence,
        ValueType::Integer,
    );
    let result = evaluate(
        &package(),
        expression(vec![sequence_type()], body.finish()),
        vec![sequence(&[10, 20, 30])],
    );
    assert_eq!(
        int_result(&result.expect("the index evaluates")),
        Some(big(20))
    );
}

#[test]
#[trace("FR-015-AC-8")]
fn an_index_outside_the_sequence_is_undefined_no_element() {
    for position in [3, 100, -1] {
        let (value, no_element) = read_sequence(position, &[10, 20, 30]);
        assert_eq!(value, None, "index {position}");
        assert!(no_element, "index {position}");
    }
}

fn map_type() -> MapType {
    MapType::new(ValueType::Integer, ValueType::Integer, None).expect("an integer key is a leaf")
}

fn map_value_type() -> ValueType {
    ValueType::map(map_type(), &bounds(), &storage()).expect("a map type")
}

fn map() -> Value {
    from_admitted_map(
        map_type(),
        vec![(int(1), int(10)), (int(2), int(20))],
        &bounds(),
        &storage(),
    )
    .expect("distinct keys")
}

#[test]
#[trace("FR-015-AC-8")]
fn a_map_index_finds_its_entry_by_key_and_an_absent_key_is_no_element() {
    for (key, expected) in [(2, Some(20)), (5, None)] {
        let mut body = Body::new();
        let collection = body.local(0, map_value_type());
        let at_key = body.int(key);
        index(
            &mut body,
            collection,
            at_key,
            IndexedKind::Map,
            ValueType::Integer,
        );
        let result = evaluate(
            &package(),
            expression(vec![map_value_type()], body.finish()),
            vec![map()],
        );
        let evaluation = result.expect("the index evaluates");
        match expected {
            Some(found) => assert_eq!(int_result(&evaluation), Some(big(found))),
            None => assert_eq!(undefined(&evaluation), Some(&Undefined::NoElement)),
        }
    }
}
