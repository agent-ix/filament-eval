// SPDX-License-Identifier: AGPL-3.0-or-later
//! Structured nodes (S2b): `Let`, tuples, record field reads, `present` and
//! `value`, unions with `case`, and collection index reads.
//!
//! Every expectation is derived by hand from `filament.value.accounting/v1`:
//! a tuple, record or union construction charges `composite.result-retain`
//! with `occ(result)` after its last argument; an index read charges
//! `collection.element` then `collection.result-retain`; `Let`, a field or
//! position read, `present`, `value` and the choice of a `case` arm charge
//! nothing; an unselected arm is neither evaluated nor charged.

#[path = "support_family/mod.rs"]
mod family;
#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, IndexedKind};
use filament_exact::{
    from_admitted, from_admitted_map, ChargePoint, CollectionKind, CollectionType, Integer,
    LimitKind, MapType, Undefined, Value, ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{big, evaluate, expression, int, Body, Package};

use family::{
    arm, bool_result, case, cfg, field, incomplete, index, int_result, let_in, pair, present,
    project, shape_value, sized, types, undefined, value_of, CIRCLE, EMPTY, RECT,
};

const ARITHMETIC: [ChargePoint; 3] = [
    ChargePoint::IntegerArithmeticOperands,
    ChargePoint::IntegerArithmeticArithmetic,
    ChargePoint::IntegerArithmeticResultRetain,
];

fn package() -> Package {
    Package::with_types(Vec::new(), types())
}

fn at(index: usize) -> ExpressionLocation {
    ExpressionLocation::at(ExpressionOwner::Expression, &[index])
}

#[test]
#[trace("FR-015-AC-8")]
fn let_binds_its_value_and_charges_only_the_body() {
    let mut body = Body::new();
    let five = body.int(5);
    let local = body.local(0, ValueType::Integer);
    let one = body.int(1);
    let sum = body.arithmetic(Arithmetic::Add, local, one);
    let_in(&mut body, 0, five, sum);
    let (result, meter) = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    let evaluation = result.expect("the let evaluates");
    assert_eq!(int_result(&evaluation), Some(big(6)));
    assert_eq!(
        meter
            .admitted_charges()
            .iter()
            .map(|charge| charge.point)
            .collect::<Vec<_>>(),
        ARITHMETIC
    );
}

#[test]
#[trace("FR-015-AC-8")]
fn tuple_construction_charges_one_composite_retain_and_a_position_read_none() {
    // `Pair(true, 7)[1]`: occ(Pair(true, 7)) = 1 + 1 + 1 = 3.
    let mut body = Body::new();
    let flag = body.boolean(true);
    let seven = body.int(7);
    let tuple = pair(&mut body, flag, seven);
    project(&mut body, tuple, family::pair_key(), 1, ValueType::Integer);
    let (result, meter) = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    let evaluation = result.expect("the projection evaluates");
    assert_eq!(int_result(&evaluation), Some(big(7)));
    assert_eq!(
        sized(&meter),
        vec![(ChargePoint::CompositeResultRetain, Some(3))]
    );
}

#[test]
#[trace("FR-015-AC-8")]
fn a_required_field_reads_its_value_and_charges_only_the_construction() {
    // `Cfg { a: 3, b: 4 }.a`: occ = 1 + 2 = 3.
    let mut body = Body::new();
    let three = body.int(3);
    let four = body.int(4);
    let record = cfg(&mut body, three, Some(four));
    field(&mut body, record, "a", false);
    let (result, meter) = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    assert_eq!(
        int_result(&result.expect("the read evaluates")),
        Some(big(3))
    );
    assert_eq!(
        sized(&meter),
        vec![(ChargePoint::CompositeResultRetain, Some(3))]
    );
}

#[test]
#[trace("FR-015-AC-8")]
fn present_and_value_read_an_optional_field() {
    for (slot, present_value, retained) in [(Some(4), true, 3), (None, false, 2)] {
        let mut body = Body::new();
        let three = body.int(3);
        let b = slot.map(|n| body.int(n));
        let record = cfg(&mut body, three, b);
        let optional = field(&mut body, record, "b", true);
        present(&mut body, optional);
        let (result, meter) = evaluate(
            &package(),
            expression(Vec::new(), body.finish()),
            Vec::new(),
            1_000,
        );
        assert_eq!(
            bool_result(&result.expect("present evaluates")),
            Some(present_value)
        );
        assert_eq!(
            sized(&meter),
            vec![(ChargePoint::CompositeResultRetain, Some(retained))]
        );
    }

    let mut body = Body::new();
    let three = body.int(3);
    let four = body.int(4);
    let record = cfg(&mut body, three, Some(four));
    let optional = field(&mut body, record, "b", true);
    value_of(&mut body, optional);
    let (result, _) = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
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
    let (result, _) = evaluate(
        &package(),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    let evaluation = result.expect("the read stops with an outcome");
    assert_eq!(undefined(&evaluation), Some(Undefined::NoneValue));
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
fn case_selects_the_arm_of_the_active_member_and_charges_nothing_for_selection() {
    // (member, payload, area, charges): the construction retains
    // occ = 1 + payload values; each `*` charges the three integer-arithmetic
    // points; unselected arms charge nothing.
    let rows: [(usize, &[i64], i64, usize, usize); 3] = [
        (EMPTY, &[], 0, 1, 0),
        (RECT, &[2, 3], 6, 3, 1),
        (CIRCLE, &[3], 27, 2, 2),
    ];
    for (member, payload, area, retained, multiplications) in rows {
        let (result, meter) = evaluate(
            &package(),
            expression(Vec::new(), area_of(member, payload).finish()),
            Vec::new(),
            1_000,
        );
        assert_eq!(
            int_result(&result.expect("the case evaluates")),
            Some(big(area)),
            "member {member}"
        );
        let mut expected = vec![(ChargePoint::CompositeResultRetain, Some(retained as u64))];
        for _ in 0..multiplications {
            expected.extend(ARITHMETIC.iter().map(|point| (*point, None::<u64>)));
        }
        let actual = sized(&meter);
        assert_eq!(
            actual.iter().map(|(point, _)| *point).collect::<Vec<_>>(),
            expected.iter().map(|(point, _)| *point).collect::<Vec<_>>(),
            "member {member}"
        );
        assert_eq!(actual[0], expected[0], "member {member}");
    }
}

#[test]
#[trace("FR-015-AC-8")]
fn one_work_unit_below_the_rect_case_stops_at_the_last_charge() {
    // Rect(2, 3): one `composite.result-retain` and one multiplication are
    // four work units; with three the last charge is denied.
    let run = |work_units| {
        evaluate(
            &package(),
            expression(Vec::new(), area_of(RECT, &[2, 3]).finish()),
            Vec::new(),
            work_units,
        )
    };
    let (result, meter) = run(4);
    assert_eq!(
        int_result(&result.expect("four work units complete")),
        Some(big(6))
    );
    assert_eq!(meter.admitted_charges().len(), 4);

    let (result, meter) = run(3);
    let evaluation = result.expect("three work units stop with an outcome");
    let Some(record) = incomplete(&evaluation) else {
        panic!("expected incomplete, found {evaluation:?}");
    };
    assert_eq!(record.limit_kind, LimitKind::WorkUnits);
    assert_eq!(
        record.charge_point,
        ChargePoint::IntegerArithmeticResultRetain
    );
    assert_eq!(meter.admitted_charges().len(), 3);
}

fn sequence_type() -> ValueType {
    ValueType::collection(CollectionType::new(
        CollectionKind::Sequence,
        ValueType::Integer,
        None,
    ))
}

fn sequence(values: &[i64]) -> Value {
    from_admitted(
        CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None),
        values.iter().map(|n| int(*n)).collect(),
    )
}

fn read_sequence(position: i64, values: &[i64]) -> (Option<Integer>, Option<Undefined>, usize) {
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
    let (result, meter) = evaluate(
        &package(),
        expression(vec![sequence_type()], body.finish()),
        vec![sequence(values)],
        1_000,
    );
    let evaluation = result.expect("the index evaluates");
    (
        int_result(&evaluation),
        undefined(&evaluation),
        meter.admitted_charges().len(),
    )
}

#[test]
#[trace("FR-015-AC-8")]
fn a_sequence_index_charges_element_then_result_retain() {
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
    let (result, meter) = evaluate(
        &package(),
        expression(vec![sequence_type()], body.finish()),
        vec![sequence(&[10, 20, 30])],
        1_000,
    );
    assert_eq!(
        int_result(&result.expect("the index evaluates")),
        Some(big(20))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (ChargePoint::CollectionElement, None),
            (ChargePoint::CollectionResultRetain, Some(1)),
        ]
    );
}

#[test]
#[trace("FR-015-AC-8")]
fn an_index_outside_the_sequence_is_undefined_no_element_with_no_charge() {
    for position in [3, 100, -1] {
        let (value, outcome, charges) = read_sequence(position, &[10, 20, 30]);
        assert_eq!(value, None, "index {position}");
        assert_eq!(outcome, Some(Undefined::NoElement), "index {position}");
        assert_eq!(charges, 0, "index {position}");
    }
}

#[test]
#[trace("FR-015-AC-8")]
fn a_map_index_finds_its_entry_by_key_and_an_absent_key_is_no_element() {
    let map_type = MapType::new(ValueType::Integer, ValueType::Integer, None)
        .expect("an integer key is a leaf");
    let value_type = ValueType::map(map_type.clone());
    let map = from_admitted_map(map_type, vec![(int(1), int(10)), (int(2), int(20))])
        .expect("distinct keys");
    for (key, expected) in [(2, Some(20)), (5, None)] {
        let mut body = Body::new();
        let collection = body.local(0, value_type.clone());
        let at_key = body.int(key);
        index(
            &mut body,
            collection,
            at_key,
            IndexedKind::Map,
            ValueType::Integer,
        );
        let (result, meter) = evaluate(
            &package(),
            expression(vec![value_type.clone()], body.finish()),
            vec![map.clone()],
            1_000,
        );
        let evaluation = result.expect("the index evaluates");
        match expected {
            Some(found) => {
                assert_eq!(int_result(&evaluation), Some(big(found)));
                assert_eq!(meter.admitted_charges().len(), 2);
            }
            None => {
                assert_eq!(undefined(&evaluation), Some(Undefined::NoElement));
                assert_eq!(meter.admitted_charges().len(), 0);
            }
        }
    }
}
