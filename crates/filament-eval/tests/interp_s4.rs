// SPDX-License-Identifier: AGPL-3.0-or-later
//! Collection nodes (S4): constructors, `size`, `contains`, `dropFirst`,
//! `removeOne`, the queries `map`, `filter`, `forall`, `exists`, `count` and
//! `sum`, `fold` and `reduce`, `flatten` and the `Bytes` reads.
//!
//! Every expectation is derived by hand from `filament.value.accounting/v1`
//! and FR-144/FR-145 before any run:
//!
//! - a constructor charges `collection.element` before each element, then for
//!   a set, bag or ordered set one `collection.member-walk` and one
//!   `collection.member-test` per comparison with the retained members (in
//!   retention order, stopping at the first equal one), then `collection.bound`
//!   and `collection.result-retain`;
//! - a visit charges `collection.visit` before the binder is bound;
//! - a scalar query result charges `collection.result-retain` with one
//!   occurrence and one result unit, and an accumulator retains `occ(result)`;
//! - `occ` of a collection of `n` integers is `1 + n`, of an integer `1`.

#[path = "support_family/collections.rs"]
mod coll;
#[path = "support_family/mod.rs"]
mod family;
#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, Visit};
use filament_checked::NodeKind;
use filament_eval::{CallFailure, Evaluation, UnsupportedCause};
use filament_exact::{
    CollectionKind, Integer, LimitKind, Meter, OrderingOperator, Outcome, Refusal, Undefined,
    Value, ValueType,
};
use ix_trace_rs::trace;
use term::{big, evaluate, expression, int_type, Body, Package};

use coll::{
    collection_of, collection_result, contains, drop_first, flatten, fold, integers, literal,
    map_of, map_value_type, nested_of, nested_type, query, remove_one, results, size, sized,
    unavailable_index, unavailable_literal, value_type, work, ARITHMETIC, BOUND, ELEMENT, ORDERING,
    RETAIN, TEST, VISIT, WALK,
};
use family::{bool_result, incomplete, int_result, undefined};
use filament_exact::ChargePoint;

fn at(index: usize) -> filament_semantic_value::location::ExpressionLocation {
    filament_semantic_value::location::ExpressionLocation::at(
        filament_semantic_value::location::ExpressionOwner::Expression,
        &[index],
    )
}

fn package() -> Package {
    Package::new(Vec::new())
}

/// Run `body` over `parameters` (type and value, bound to slots `0..`).
fn run(
    body: Body,
    parameters: Vec<(ValueType, Value)>,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, Meter) {
    let (types, values): (Vec<_>, Vec<_>) = parameters.into_iter().unzip();
    evaluate(
        &package(),
        expression(types, body.finish()),
        values,
        work_units,
    )
}

fn points(meter: &Meter) -> Vec<ChargePoint> {
    term::points(meter)
}

/// `points` flattened from groups, for charge lists made of repeated groups.
fn concat(groups: &[&[ChargePoint]]) -> Vec<ChargePoint> {
    groups
        .iter()
        .flat_map(|group| group.iter().copied())
        .collect()
}

// --- constructors ------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn a_sequence_constructor_charges_each_element_then_bound_then_retain() {
    // `sequence[7, 8, 7]`: occ = 1 + 3 = 4.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, None, elements);
    let (result, meter) = run(body, vec![], 1_000);
    let evaluation = result.expect("the constructor evaluates");
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[7, 8, 7])))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (ELEMENT, None),
            (ELEMENT, None),
            (ELEMENT, None),
            (BOUND, Some(3)),
            (RETAIN, Some(4)),
        ]
    );
    // Three elements, bound and retain are one work unit each; the retain adds
    // `occ(result)` result units.
    assert_eq!((work(&meter), results(&meter)), (5, 4));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_constructor_charges_bound_zero_and_retains_one_occurrence() {
    let mut body = Body::new();
    literal(&mut body, CollectionKind::Sequence, None, vec![]);
    let (result, meter) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, vec![]))
    );
    assert_eq!(sized(&meter), vec![(BOUND, Some(0)), (RETAIN, Some(1))]);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_set_constructor_compares_each_later_occurrence_with_the_retained_members_in_retention_order() {
    // `set[2, 1, 1]`: occurrence 1 (2) is retained with no comparison;
    // occurrence 2 (1) is compared with the retained [2] (not equal) and is
    // retained; occurrence 3 (1) is compared with [2] (not equal), then with
    // [1] (equal) and is dropped. Each comparison of two integers walks
    // `1 + 1` occurrences and tests the one planned pair. The set is the
    // members ascending, [1, 2], occ = 3.
    let mut body = Body::new();
    let elements = [2, 1, 1].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Set, Some((1, 3)), elements);
    let (result, meter) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Set, integers(&[1, 2])))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (ELEMENT, None),
            (ELEMENT, None),
            (ELEMENT, None),
            (WALK, Some(1)),
            (TEST, Some(1)),
            (WALK, Some(1)),
            (TEST, Some(1)),
            (WALK, Some(1)),
            (TEST, Some(1)),
            (BOUND, Some(2)),
            (RETAIN, Some(3)),
        ]
    );
    // 3 elements + 3 comparisons of (walk 2 + test 1) + bound + retain.
    assert_eq!((work(&meter), results(&meter)), (14, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn a_bag_constructor_keeps_each_occurrence_and_counts_occurrences_for_the_bound() {
    // `bag[3, 3]`: one comparison (equal) groups the second occurrence; the bag
    // lists both, so the bound count is 2 and occ = 3.
    let mut body = Body::new();
    let elements = [3, 3].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Bag, None, elements);
    let (result, meter) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Bag, integers(&[3, 3])))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (ELEMENT, None),
            (ELEMENT, None),
            (WALK, Some(1)),
            (TEST, Some(1)),
            (BOUND, Some(2)),
            (RETAIN, Some(3)),
        ]
    );
    assert_eq!((work(&meter), results(&meter)), (7, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_ordered_set_constructor_keeps_first_occurrence_order() {
    // `orderedSet[3, 1, 3]`: [3, 1]; the third occurrence equals the first
    // retained member, so it stops after one comparison.
    let mut body = Body::new();
    let elements = [3, 1, 3].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::OrderedSet, None, elements);
    let (result, meter) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::OrderedSet, integers(&[3, 1])))
    );
    assert_eq!(
        points(&meter),
        vec![
            ELEMENT, ELEMENT, ELEMENT, // the three element charges
            WALK, TEST, // 1 against [3]
            WALK, TEST, // 3 against [3]: equal, stop
            BOUND, RETAIN,
        ]
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn a_bound_violation_refuses_after_the_bound_charge_and_never_retains() {
    // `sequence[7, 8, 7]` at `[0, 2]`: the count 3 is above the maximum; the
    // bound charge precedes the uncharged check, and there is no retain.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, Some((0, 2)), elements);
    let (result, meter) = run(body, vec![], 1_000);
    let evaluation = result.expect("evaluates");
    assert!(matches!(
        evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Refused(
            Refusal::CardinalityOutOfBound { .. }
        ))
    ));
    // The refusal is located at the constructor node, the fourth node of the body.
    assert_eq!(evaluation.location, Some(at(3)));
    assert_eq!(points(&meter), vec![ELEMENT, ELEMENT, ELEMENT, BOUND]);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_denied_element_charge_is_incomplete_with_the_admitted_prefix() {
    // Two work units admit two elements; the third `collection.element` needs a
    // third unit.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, None, elements);
    let (result, meter) = run(body, vec![], 2);
    let evaluation = result.expect("evaluates");
    let record = incomplete(&evaluation).expect("incomplete");
    assert_eq!(record.charge_point, ELEMENT);
    assert_eq!(record.limit_kind, LimitKind::WorkUnits);
    assert_eq!((record.limit, record.consumed), (2, 2));
    assert_eq!(record.next_charge, Integer::from(1_u64));
    assert_eq!(points(&meter), vec![ELEMENT, ELEMENT]);
}

// --- size and contains -------------------------------------------------------

fn size_of(
    kind: CollectionKind,
    elements: &[i64],
) -> (Option<Integer>, Vec<(ChargePoint, Option<u64>)>) {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    size(&mut body, source);
    let (result, meter) = run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        1_000,
    );
    (int_result(&result.expect("size evaluates")), sized(&meter))
}

#[test]
#[trace("FR-015-AC-10")]
fn size_is_the_occurrence_or_member_count_and_charges_one_scalar_retain() {
    for (kind, elements, count) in [
        (CollectionKind::Sequence, &[7, 8, 7][..], 3),
        (CollectionKind::Set, &[1, 2][..], 2),
        (CollectionKind::Bag, &[3, 3, 5][..], 3),
        (CollectionKind::OrderedSet, &[4, 5, 6, 7][..], 4),
        (CollectionKind::Sequence, &[][..], 0),
    ] {
        let (value, charges) = size_of(kind, elements);
        assert_eq!(value, Some(big(count)), "{kind:?}");
        assert_eq!(charges, vec![(RETAIN, Some(1))], "{kind:?}");
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn size_of_a_map_is_its_entry_count() {
    let mut body = Body::new();
    let source = body.local(0, map_value_type());
    size(&mut body, source);
    let (result, meter) = run(
        body,
        vec![(map_value_type(), map_of(&[(1, 2), (3, 4)]))],
        1_000,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(2)));
    assert_eq!(sized(&meter), vec![(RETAIN, Some(1))]);
}

fn contains_run(
    kind: CollectionKind,
    elements: &[i64],
    probe: i64,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, Meter) {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    let probe = body.int(probe);
    contains(&mut body, source, probe);
    run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        work_units,
    )
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_scans_in_visiting_order_and_stops_at_the_first_equal_member() {
    // Each comparison: member-walk (work `1 + 1`), member-test (one pair).
    let (result, meter) = contains_run(CollectionKind::Sequence, &[7, 8, 7], 8, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!(
        sized(&meter),
        vec![
            (WALK, Some(1)),
            (TEST, Some(1)),
            (WALK, Some(1)),
            (TEST, Some(1)),
            (RETAIN, Some(1)),
        ]
    );
    // two comparisons of 3 work units each, then the scalar retain.
    assert_eq!((work(&meter), results(&meter)), (7, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_of_an_absent_value_compares_every_member_then_retains_false() {
    let (result, meter) = contains_run(CollectionKind::Sequence, &[7, 8, 7], 9, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!(
        points(&meter),
        concat(&[&[WALK, TEST], &[WALK, TEST], &[WALK, TEST], &[RETAIN]])
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_visits_each_distinct_bag_member_once() {
    // [3, 3, 5] holds two distinct members; the probe 5 is the second.
    let (result, meter) = contains_run(CollectionKind::Bag, &[3, 3, 5], 5, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!(points(&meter), vec![WALK, TEST, WALK, TEST, RETAIN]);
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_over_an_empty_collection_retains_false() {
    let (result, meter) = contains_run(CollectionKind::Set, &[], 1, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!(points(&meter), vec![RETAIN]);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_denied_member_test_is_incomplete_after_the_admitted_walk() {
    // The walk costs two work units and the test one more.
    let (result, meter) = contains_run(CollectionKind::Sequence, &[7], 7, 2);
    let evaluation = result.expect("evaluates");
    let record = incomplete(&evaluation).expect("incomplete");
    assert_eq!(record.charge_point, TEST);
    assert_eq!((record.limit, record.consumed), (2, 2));
    assert_eq!(record.next_charge, Integer::from(1_u64));
    assert_eq!(points(&meter), vec![WALK]);
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_stops_with_the_unavailable_cause_at_the_first_unavailable_occurrence() {
    let run_contains = |elements: &[Option<i64>], probe: i64| {
        let mut body = Body::new();
        let source = unavailable_literal(&mut body, elements);
        let probe = body.int(probe);
        contains(&mut body, source, probe);
        run(body, vec![], 1_000)
    };
    // [u, 1]: incomplete at index 0 with no membership charge.
    let (result, meter) = run_contains(&[None, Some(1)], 1);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(0));
    assert!(points(&meter).is_empty());
    // [1, u] looking for 2: the comparison with 1 is admitted, none for `u`.
    let (result, meter) = run_contains(&[Some(1), None], 2);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    assert_eq!(points(&meter), vec![WALK, TEST]);
    // [1, 1, u] looking for 1: the first member decides before `u`.
    let (result, meter) = run_contains(&[Some(1), Some(1), None], 1);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!(points(&meter), vec![WALK, TEST, RETAIN]);
}

// --- dropFirst and removeOne -------------------------------------------------

fn shrink(kind: CollectionKind, elements: &[i64], probe: Option<i64>) -> (Evaluation, Meter) {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    match probe {
        None => drop_first(&mut body, source, value_type(kind)),
        Some(probe) => {
            let probe = body.int(probe);
            remove_one(&mut body, source, probe, value_type(kind))
        }
    };
    let (result, meter) = run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        1_000,
    );
    (result.expect("evaluates"), meter)
}

#[test]
#[trace("FR-015-AC-10")]
fn drop_first_charges_only_the_formation_of_the_survivors() {
    // [7, 8, 7] -> [8, 7]: bound 2, retain occ = 3.
    let (evaluation, meter) = shrink(CollectionKind::Sequence, &[7, 8, 7], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[8, 7])))
    );
    assert_eq!(sized(&meter), vec![(BOUND, Some(2)), (RETAIN, Some(3))]);
    assert_eq!((work(&meter), results(&meter)), (2, 3));
    // An empty source stays empty: bound 0, retain occ = 1.
    let (evaluation, meter) = shrink(CollectionKind::OrderedSet, &[], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::OrderedSet, vec![]))
    );
    assert_eq!(sized(&meter), vec![(BOUND, Some(0)), (RETAIN, Some(1))]);
    let (evaluation, _) = shrink(CollectionKind::OrderedSet, &[4, 5, 6], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::OrderedSet, integers(&[5, 6])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn remove_one_charges_the_contains_scan_then_the_formation_of_the_survivors() {
    // Sequence [7, 8, 7] remove 7: the first member matches; [8, 7].
    let (evaluation, meter) = shrink(CollectionKind::Sequence, &[7, 8, 7], Some(7));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[8, 7])))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (WALK, Some(1)),
            (TEST, Some(1)),
            (BOUND, Some(2)),
            (RETAIN, Some(3)),
        ]
    );
    // Bag [3, 3, 5] remove 3 reduces the multiplicity by one: [3, 5].
    let (evaluation, meter) = shrink(CollectionKind::Bag, &[3, 3, 5], Some(3));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Bag, integers(&[3, 5])))
    );
    assert_eq!(points(&meter), vec![WALK, TEST, BOUND, RETAIN]);
    // Set [1, 2, 3] remove 2: two comparisons, then [1, 3].
    let (evaluation, meter) = shrink(CollectionKind::Set, &[1, 2, 3], Some(2));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Set, integers(&[1, 3])))
    );
    assert_eq!(points(&meter), vec![WALK, TEST, WALK, TEST, BOUND, RETAIN]);
}

#[test]
#[trace("FR-015-AC-10")]
fn remove_one_of_a_missing_value_scans_everything_and_keeps_every_occurrence() {
    let (evaluation, meter) = shrink(CollectionKind::Sequence, &[7, 8], Some(9));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[7, 8])))
    );
    assert_eq!(points(&meter), vec![WALK, TEST, WALK, TEST, BOUND, RETAIN]);
}

#[test]
#[trace("FR-015-AC-10")]
fn shrinking_keeps_an_unavailable_occurrence_and_stops_a_scan_that_meets_one() {
    // dropFirst of [u, 1] is [1].
    let mut body = Body::new();
    let local = unavailable_literal(&mut body, &[None, Some(1)]);
    drop_first(&mut body, local, value_type(CollectionKind::Sequence));
    let (result, meter) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[1])))
    );
    assert_eq!(points(&meter), vec![BOUND, RETAIN]);
    // removeOne(1) of [u, 1] is incomplete at index 0 with no charge.
    let mut body = Body::new();
    let local = unavailable_literal(&mut body, &[None, Some(1)]);
    let probe = body.int(1);
    remove_one(
        &mut body,
        local,
        probe,
        value_type(CollectionKind::Sequence),
    );
    let (result, meter) = run(body, vec![], 1_000);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(0));
    assert!(points(&meter).is_empty());
}

// --- queries -----------------------------------------------------------------

/// `visit(x in p0: predicate(x))` over a source parameter; the binder is slot 1.
fn query_run(
    visit: Visit,
    kind: CollectionKind,
    elements: &[i64],
    result: ValueType,
    work_units: u64,
    predicate: impl FnOnce(&mut Body, usize) -> filament_checked::node::NodeId,
) -> (Result<Evaluation, CallFailure>, Meter) {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    let inner = predicate(&mut body, 1);
    query(&mut body, visit, 1, source, inner, result);
    run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        work_units,
    )
}

fn plus_one(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
    let x = body.local(slot, ValueType::Integer);
    let one = body.int(1);
    body.arithmetic(Arithmetic::Add, x, one)
}

fn greater_than(threshold: i64) -> impl FnOnce(&mut Body, usize) -> filament_checked::node::NodeId {
    move |body, slot| {
        let x = body.local(slot, ValueType::Integer);
        let limit = body.int(threshold);
        body.order(OrderingOperator::Greater, x, limit)
    }
}

fn less_than(threshold: i64) -> impl FnOnce(&mut Body, usize) -> filament_checked::node::NodeId {
    move |body, slot| {
        let x = body.local(slot, ValueType::Integer);
        let limit = body.int(threshold);
        body.order(OrderingOperator::Less, x, limit)
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn map_visits_each_occurrence_then_forms_the_results() {
    // `map(x in [7, 8]: x + 1)`: visit then `x + 1` for each, then bound 2 and
    // retain occ = 3.
    let (result, meter) = query_run(
        Visit::Map,
        CollectionKind::Sequence,
        &[7, 8],
        value_type(CollectionKind::Sequence),
        1_000,
        plus_one,
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[8, 9])))
    );
    assert_eq!(
        points(&meter),
        concat(&[
            &[VISIT],
            &ARITHMETIC,
            &[VISIT],
            &ARITHMETIC,
            &[BOUND, RETAIN]
        ])
    );
    // 2 visits, 2 x 3 arithmetic points, bound and retain; 2 arithmetic retains
    // and the 3-unit collection retain.
    assert_eq!((work(&meter), results(&meter)), (10, 5));
}

#[test]
#[trace("FR-015-AC-10")]
fn map_into_a_set_coalesces_equal_results_with_membership_comparisons() {
    // `map(x in set[1, 2]: 0)`: two visits, then occurrence 2 (0) is compared
    // with the retained [0] (equal), then bound 1 and retain occ = 2.
    let (result, meter) = query_run(
        Visit::Map,
        CollectionKind::Set,
        &[1, 2],
        value_type(CollectionKind::Set),
        1_000,
        |body, _| body.int(0),
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Set, integers(&[0])))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (VISIT, None),
            (VISIT, None),
            (WALK, Some(1)),
            (TEST, Some(1)),
            (BOUND, Some(1)),
            (RETAIN, Some(2)),
        ]
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn filter_forms_the_survivors_with_no_membership_comparison() {
    // `filter(x in [7, 8, 9]: x > 7)`: each visit then one ordering; survivors
    // [8, 9] are formed with bound 2 and retain occ = 3.
    let (result, meter) = query_run(
        Visit::Filter,
        CollectionKind::Sequence,
        &[7, 8, 9],
        value_type(CollectionKind::Sequence),
        1_000,
        greater_than(7),
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[8, 9])))
    );
    let visit_and_order = concat(&[&[VISIT], &ORDERING]);
    assert_eq!(
        points(&meter),
        concat(&[
            &visit_and_order,
            &visit_and_order,
            &visit_and_order,
            &[BOUND, RETAIN]
        ])
    );
    assert_eq!(
        sized(&meter)[sized(&meter).len() - 2..],
        [(BOUND, Some(2)), (RETAIN, Some(3))]
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn forall_stops_at_the_first_false_and_retains_a_scalar() {
    // `forall(x in [7, 8, 9, 10]: x < 9)`: false at 9, the third occurrence.
    let (result, meter) = query_run(
        Visit::Forall,
        CollectionKind::Sequence,
        &[7, 8, 9, 10],
        ValueType::Boolean,
        1_000,
        less_than(9),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    let visit_and_order = concat(&[&[VISIT], &ORDERING]);
    assert_eq!(
        points(&meter),
        concat(&[
            &visit_and_order,
            &visit_and_order,
            &visit_and_order,
            &[RETAIN]
        ])
    );
    assert_eq!(sized(&meter).last(), Some(&(RETAIN, Some(1))));
    // No occurrence fails: every one is visited, the result is true.
    let (result, meter) = query_run(
        Visit::Forall,
        CollectionKind::Sequence,
        &[7, 8],
        ValueType::Boolean,
        1_000,
        less_than(9),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!(
        points(&meter),
        concat(&[&[VISIT], &ORDERING, &[VISIT], &ORDERING, &[RETAIN]])
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn exists_stops_at_the_first_true_and_is_false_for_an_empty_source() {
    // `exists(x in [7, 8, 9]: x > 7)`: true at 8, the second occurrence.
    let (result, meter) = query_run(
        Visit::Exists,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Boolean,
        1_000,
        greater_than(7),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!(
        points(&meter),
        concat(&[&[VISIT], &ORDERING, &[VISIT], &ORDERING, &[RETAIN]])
    );
    let (result, meter) = query_run(
        Visit::Exists,
        CollectionKind::Set,
        &[],
        ValueType::Boolean,
        1_000,
        greater_than(7),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!(points(&meter), vec![RETAIN]);
}

#[test]
#[trace("FR-015-AC-10")]
fn count_visits_every_occurrence_and_retains_into_its_domain() {
    // `count<Integer>(x in [7, 8, 9]: x > 7)` is 2.
    let (result, meter) = query_run(
        Visit::Count,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Integer,
        1_000,
        greater_than(7),
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(2)));
    let visit_and_order = concat(&[&[VISIT], &ORDERING]);
    assert_eq!(
        points(&meter),
        concat(&[
            &visit_and_order,
            &visit_and_order,
            &visit_and_order,
            &[RETAIN]
        ])
    );
    // `count<Int[0, 1]>`: the count 2 is outside its domain, refused with no
    // retain.
    let (result, meter) = query_run(
        Visit::Count,
        CollectionKind::Sequence,
        &[7, 8, 9],
        int_type(0, 1),
        1_000,
        greater_than(7),
    );
    let evaluation = result.expect("evaluates");
    // The count node is the fifth node: source, `x`, the limit, the ordering, the query.
    assert_eq!(evaluation.location, Some(at(4)));
    assert!(matches!(
        evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Refused(
            Refusal::IntegerOutOfDomain { .. }
        ))
    ));
    assert_eq!(
        points(&meter),
        concat(&[&visit_and_order, &visit_and_order, &visit_and_order])
    );
}

fn summand(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
    body.local(slot, ValueType::Integer)
}

#[test]
#[trace("FR-015-AC-10")]
fn sum_seeds_with_the_first_summand_then_adds_each_later_one() {
    // `sum<Integer>(x in [7, 8, 9]: x)` = 24: visit 7 (seed, no addition),
    // visit 8 + one addition, visit 9 + one addition, then a scalar retain.
    let (result, meter) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Integer,
        1_000,
        summand,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(24)));
    assert_eq!(
        points(&meter),
        concat(&[
            &[VISIT],
            &[VISIT],
            &ARITHMETIC,
            &[VISIT],
            &ARITHMETIC,
            &[RETAIN]
        ])
    );
    assert_eq!(sized(&meter).last(), Some(&(RETAIN, Some(1))));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_sum_retains_zero_only_when_its_domain_admits_it() {
    let (result, meter) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[],
        ValueType::Integer,
        1_000,
        summand,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(0)));
    assert_eq!(points(&meter), vec![RETAIN]);
    // `Int[1, 5]` does not admit 0: undefined at the sum, with no charge.
    let (result, meter) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[],
        int_type(1, 5),
        1_000,
        summand,
    );
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(Undefined::SumOutOfDomain)
    );
    assert!(points(&meter).is_empty());
}

#[test]
#[trace("FR-015-AC-10")]
fn a_sum_prefix_outside_its_domain_is_undefined_with_no_later_charge() {
    // `sum<Int[0, 20]>` over [7, 8, 9]: 7 + 8 = 15 is a member, 15 + 9 = 24 is
    // not. The addition charges operands and arithmetic, decides membership,
    // and makes no retain; the sum then makes no later charge.
    let (result, meter) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[7, 8, 9],
        int_type(0, 20),
        1_000,
        summand,
    );
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(Undefined::SumOutOfDomain)
    );
    assert_eq!(
        points(&meter),
        concat(&[&[VISIT], &[VISIT], &ARITHMETIC, &[VISIT], &ARITHMETIC[..2],])
    );
    // A seed outside the domain is undefined at once after its visit.
    let (result, meter) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[9],
        int_type(0, 5),
        1_000,
        summand,
    );
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(Undefined::SumOutOfDomain)
    );
    assert_eq!(points(&meter), vec![VISIT]);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_query_over_an_unavailable_occurrence_charges_its_visit_and_stops() {
    let run_over = |visit: Visit,
                    result: ValueType,
                    elements: &[Option<i64>],
                    f: fn(&mut Body, usize) -> filament_checked::node::NodeId| {
        let mut body = Body::new();
        let source = unavailable_literal(&mut body, elements);
        let inner = f(&mut body, 1);
        query(&mut body, visit, 1, source, inner, result);
        run(body, vec![], 1_000)
    };
    // `map(x in [1, u]: x + 1)`: the visit of `u` is charged; no formation.
    let (result, meter) = run_over(
        Visit::Map,
        value_type(CollectionKind::Sequence),
        &[Some(1), None],
        plus_one,
    );
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    assert_eq!(points(&meter), concat(&[&[VISIT], &ARITHMETIC, &[VISIT]]));
    // `forall(x in [1, u]: x < 2)`: true so far, then incomplete at `u`.
    fn below_two(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
        let x = body.local(slot, ValueType::Integer);
        let limit = body.int(2);
        body.order(OrderingOperator::Less, x, limit)
    }
    let (result, meter) = run_over(
        Visit::Forall,
        ValueType::Boolean,
        &[Some(1), None],
        below_two,
    );
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    assert_eq!(points(&meter), concat(&[&[VISIT], &ORDERING, &[VISIT]]));
    // `exists(x in [1, 1, u]: x < 2)` is decided true at the first occurrence.
    let (result, meter) = run_over(
        Visit::Exists,
        ValueType::Boolean,
        &[Some(1), Some(1), None],
        below_two,
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!(points(&meter), concat(&[&[VISIT], &ORDERING, &[RETAIN]]));
}

// --- fold and reduce ---------------------------------------------------------

fn fold_run(
    kind: CollectionKind,
    elements: &[i64],
    with_identity: bool,
) -> (Result<Evaluation, CallFailure>, Meter) {
    // `fold(acc, x in p0: acc + x, identity: 0)`; accumulator slot 1, binder 2.
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    let identity = with_identity.then(|| body.int(0));
    let acc = body.local(1, ValueType::Integer);
    let x = body.local(2, ValueType::Integer);
    let step = body.arithmetic(Arithmetic::Add, acc, x);
    fold(&mut body, 1, 2, source, step, identity);
    run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        1_000,
    )
}

#[test]
#[trace("FR-015-AC-10")]
fn fold_visits_and_steps_each_occurrence_then_retains_the_accumulator() {
    for kind in [
        CollectionKind::Sequence,
        CollectionKind::Set,
        CollectionKind::OrderedSet,
    ] {
        let (result, meter) = fold_run(kind, &[1, 2, 3], true);
        assert_eq!(
            int_result(&result.expect("evaluates")),
            Some(big(6)),
            "{kind:?}"
        );
        assert_eq!(
            points(&meter),
            concat(&[
                &[VISIT],
                &ARITHMETIC,
                &[VISIT],
                &ARITHMETIC,
                &[VISIT],
                &ARITHMETIC,
                &[RETAIN]
            ]),
            "{kind:?}"
        );
        // The accumulator 6 retains occ = 1.
        assert_eq!(sized(&meter).last(), Some(&(RETAIN, Some(1))));
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_fold_retains_only_its_identity() {
    let (result, meter) = fold_run(CollectionKind::Sequence, &[], true);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(0)));
    assert_eq!(points(&meter), vec![RETAIN]);
}

#[test]
#[trace("FR-015-AC-10")]
fn reduce_initializes_from_the_first_occurrence_and_steps_the_rest() {
    // [1, 2, 3]: visit 1 (initialize, no step), then visit + step for 2 and 3.
    let (result, meter) = fold_run(CollectionKind::Sequence, &[1, 2, 3], false);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(6)));
    assert_eq!(
        points(&meter),
        concat(&[
            &[VISIT],
            &[VISIT],
            &ARITHMETIC,
            &[VISIT],
            &ARITHMETIC,
            &[RETAIN]
        ])
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_reduce_is_undefined_and_charges_nothing() {
    let (result, meter) = fold_run(CollectionKind::Sequence, &[], false);
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(Undefined::EmptyReduction)
    );
    assert!(points(&meter).is_empty());
}

// --- flatten -----------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn flatten_visits_each_outer_then_each_inner_occurrence_then_forms_the_result() {
    // [[1, 2], [3]]: outer 1, inner 1, inner 2, outer 2, inner 3: five visits;
    // then bound 3 and retain occ = 4.
    let outer = nested_type(CollectionKind::Sequence, CollectionKind::Sequence);
    let mut body = Body::new();
    let source = body.local(0, outer.clone());
    flatten(&mut body, source, value_type(CollectionKind::Sequence));
    let (result, meter) = run(
        body,
        vec![(
            outer,
            nested_of(
                CollectionKind::Sequence,
                CollectionKind::Sequence,
                &[&[1, 2], &[3]],
            ),
        )],
        1_000,
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[1, 2, 3])))
    );
    assert_eq!(
        sized(&meter),
        vec![
            (VISIT, None),
            (VISIT, None),
            (VISIT, None),
            (VISIT, None),
            (VISIT, None),
            (BOUND, Some(3)),
            (RETAIN, Some(4)),
        ]
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn flatten_into_a_set_unions_the_nested_members_with_membership_comparisons() {
    // [[1, 2], [2]] into a set: occurrences [1, 2, 2]. 2 is compared with the
    // retained [1] (not equal) and retained; the third occurrence 2 is compared
    // with 1 (not equal), then with 2 (equal). Bound 2, retain occ = 3.
    let outer = nested_type(CollectionKind::Sequence, CollectionKind::Sequence);
    let mut body = Body::new();
    let source = body.local(0, outer.clone());
    flatten(&mut body, source, value_type(CollectionKind::Set));
    let (result, meter) = run(
        body,
        vec![(
            outer,
            nested_of(
                CollectionKind::Sequence,
                CollectionKind::Sequence,
                &[&[1, 2], &[2]],
            ),
        )],
        1_000,
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Set, integers(&[1, 2])))
    );
    assert_eq!(
        points(&meter),
        concat(&[
            &[VISIT; 5],
            &[WALK, TEST],
            &[WALK, TEST],
            &[WALK, TEST],
            &[BOUND, RETAIN]
        ])
    );
}

// --- bytes -------------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn bytes_length_and_concat_read_octets_and_charge_nothing() {
    let mut body = Body::new();
    let left = body.local(0, ValueType::Bytes);
    let right = body.local(1, ValueType::Bytes);
    let joined = body.add(NodeKind::BytesConcat(left, right), ValueType::Bytes);
    body.add(NodeKind::BytesLength(joined), ValueType::Integer);
    let (result, meter) = run(
        body,
        vec![
            (ValueType::Bytes, Value::Bytes(vec![0x00, 0xff])),
            (ValueType::Bytes, Value::Bytes(vec![0x01])),
        ],
        1_000,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(3)));
    assert!(points(&meter).is_empty());
    // `concat` yields the octets of the left operand then the right.
    let mut body = Body::new();
    let left = body.local(0, ValueType::Bytes);
    let right = body.local(1, ValueType::Bytes);
    body.add(NodeKind::BytesConcat(left, right), ValueType::Bytes);
    let (result, _) = run(
        body,
        vec![
            (ValueType::Bytes, Value::Bytes(vec![0x00, 0xff])),
            (ValueType::Bytes, Value::Bytes(vec![0x01])),
        ],
        1_000,
    );
    assert!(matches!(
        result.expect("evaluates").outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Completed(Value::Bytes(bytes)))
            if bytes == [0x00, 0xff, 0x01]
    ));
}

// --- nodes left typed Unsupported --------------------------------------------

fn unsupported_form(body: Body, parameters: Vec<(ValueType, Value)>) -> (String, Meter) {
    let (result, meter) = run(body, parameters, 1_000);
    let CallFailure::Unsupported(entry) = result.map(|_| ()).expect_err("typed Unsupported") else {
        panic!("expected Unsupported");
    };
    let UnsupportedCause::Untranslatable { construct, .. } = entry.cause else {
        panic!("expected an untranslatable construct");
    };
    (construct.name().to_owned(), meter)
}

#[test]
#[trace("FR-015-AC-10")]
fn map_conversion_and_only_stay_typed_unsupported_with_no_charge() {
    // A map literal: no charge order is stated for it.
    let mut body = Body::new();
    let map_value = map_value_type();
    let map_type = match &map_value {
        ValueType::Map(map_type) => (**map_type).clone(),
        _ => unreachable!("a map type"),
    };
    body.add(
        NodeKind::Map {
            map_type,
            entries: vec![],
        },
        map_value_type(),
    );
    let (form, meter) = unsupported_form(body, vec![]);
    assert_eq!(form, "map");
    assert!(points(&meter).is_empty());
    // A kind conversion: the conversion's loss has no `ValueLoss` variant.
    let mut body = Body::new();
    let source = body.local(0, value_type(CollectionKind::Sequence));
    body.add(
        NodeKind::ConvertCollection {
            target: coll::ty(CollectionKind::Set, None),
            operand: source,
        },
        value_type(CollectionKind::Set),
    );
    let (form, meter) = unsupported_form(
        body,
        vec![(
            value_type(CollectionKind::Sequence),
            collection_of(CollectionKind::Sequence, &[1]),
        )],
    );
    assert_eq!(form, "convert_collection");
    assert!(points(&meter).is_empty());
    // The `only` query is not an FR-145 form.
    let mut body = Body::new();
    let source = body.local(0, value_type(CollectionKind::Sequence));
    let inner = body.local(1, ValueType::Integer);
    query(&mut body, Visit::Only, 1, source, inner, ValueType::Integer);
    let (form, meter) = unsupported_form(
        body,
        vec![(
            value_type(CollectionKind::Sequence),
            collection_of(CollectionKind::Sequence, &[1]),
        )],
    );
    assert_eq!(form, "query");
    assert!(points(&meter).is_empty());
}

#[trace("FR-015-AC-10")]
#[test]
#[trace("FR-015-AC-10")]
fn every_collection_kind_gives_its_hand_derived_value_and_charge_list() {
    // One run of each listed kind's test: `collection` (sequence, set, bag,
    // ordered set, empty, bound refusal located at the node, denied charge),
    // `size`, `contains`, `drop_first`, `remove_one`, the `query` forms `map`,
    // `filter`, `forall`, `exists`, `count` (with its located domain refusal)
    // and `sum`, `fold` and `reduce`, `flatten`, and `bytes_length` and
    // `bytes_concat`.
    a_sequence_constructor_charges_each_element_then_bound_then_retain();
    an_empty_constructor_charges_bound_zero_and_retains_one_occurrence();
    a_set_constructor_compares_each_later_occurrence_with_the_retained_members_in_retention_order();
    a_bag_constructor_keeps_each_occurrence_and_counts_occurrences_for_the_bound();
    an_ordered_set_constructor_keeps_first_occurrence_order();
    a_bound_violation_refuses_after_the_bound_charge_and_never_retains();
    size_is_the_occurrence_or_member_count_and_charges_one_scalar_retain();
    size_of_a_map_is_its_entry_count();
    contains_scans_in_visiting_order_and_stops_at_the_first_equal_member();
    contains_of_an_absent_value_compares_every_member_then_retains_false();
    contains_visits_each_distinct_bag_member_once();
    drop_first_charges_only_the_formation_of_the_survivors();
    remove_one_charges_the_contains_scan_then_the_formation_of_the_survivors();
    remove_one_of_a_missing_value_scans_everything_and_keeps_every_occurrence();
    map_visits_each_occurrence_then_forms_the_results();
    filter_forms_the_survivors_with_no_membership_comparison();
    forall_stops_at_the_first_false_and_retains_a_scalar();
    exists_stops_at_the_first_true_and_is_false_for_an_empty_source();
    count_visits_every_occurrence_and_retains_into_its_domain();
    sum_seeds_with_the_first_summand_then_adds_each_later_one();
    fold_visits_and_steps_each_occurrence_then_retains_the_accumulator();
    reduce_initializes_from_the_first_occurrence_and_steps_the_rest();
    flatten_visits_each_outer_then_each_inner_occurrence_then_forms_the_result();
    bytes_length_and_concat_read_octets_and_charge_nothing();
}
