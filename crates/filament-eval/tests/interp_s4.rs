// SPDX-License-Identifier: AGPL-3.0-or-later
//! Collection nodes (S4): constructors, `size`, `contains`, `dropFirst`,
//! `removeOne`, the queries `map`, `filter`, `forall`, `exists`, `count` and
//! `sum`, `fold` and `reduce`, `flatten` and the `Bytes` reads.
//!
//! Collection results and Cursor limits are exercised together. Assertions
//! focus on semantic outcomes and committed counters, not charge-point history.

#[path = "support_family/collections.rs"]
mod coll;
#[path = "support_family/mod.rs"]
mod family;
#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, Visit};
use filament_checked::NodeKind;
use filament_eval::{
    CallFailure, CheckedOrigin, CheckedOriginMaps, Evaluation, OriginScope, UnsupportedCause,
};
use filament_exact::{
    CollectionKind, Integer, LimitKind, Location, OrderingOperator, Outcome, Refusal, Undefined,
    Value, ValueType,
};
use ix_trace_rs::trace;
use term::{big, evaluate, expression, int_type, Body, Package};

use coll::{
    collection_of, collection_result, contains, drop_first, flatten, fold, integers, literal,
    map_of, map_value_type, nested_of, nested_type, query, remove_one, results, size,
    unavailable_index, unavailable_literal, value_type, work,
};
use family::{bool_result, int_result, undefined};
use filament_eval::accounting::AccountingStop;
use filament_exact::accounting_v2::{Counter, EventDescriptor, EventKind, EventLocus};

fn at(index: usize) -> filament_semantic_value::location::ExpressionLocation {
    filament_semantic_value::location::ExpressionLocation::at(
        filament_semantic_value::location::ExpressionOwner::Expression,
        &[index],
    )
}

fn package() -> Package {
    Package::new(Vec::new())
}

fn checked_root(body: &filament_checked::CheckedBody) -> Location {
    let tables = term::fixture::Tables::new("expression", [body]);
    let origins = CheckedOriginMaps {
        units: &[],
        expression: Some(tables.expression()),
    };
    CheckedOrigin::from_node(OriginScope::Expression, body.root(), &origins)
        .expect("the fixture root has checker-owned provenance")
        .root
}

/// Run `body` over `parameters` (type and value, bound to slots `0..`).
fn run(
    body: Body,
    parameters: Vec<(ValueType, Value)>,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, term::AccountingEvidence) {
    let (types, values): (Vec<_>, Vec<_>) = parameters.into_iter().unzip();
    evaluate(
        &package(),
        expression(types, body.finish()),
        values,
        work_units,
    )
}

// --- constructors ------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn a_sequence_constructor_accounts_for_elements_and_retains_occurrences() {
    // `sequence[7, 8, 7]`: occ = 1 + 3 = 4.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, None, elements);
    let (result, evidence) = run(body, vec![], 1_000);
    let evaluation = result.expect("the constructor evaluates");
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[7, 8, 7])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (3, 4));
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 4);
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_constructor_retains_one_occurrence() {
    let mut body = Body::new();
    literal(&mut body, CollectionKind::Sequence, None, vec![]);
    let (result, evidence) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, vec![]))
    );
    assert_eq!((work(&evidence), results(&evidence)), (0, 1));
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 1);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_set_constructor_visits_members_in_retention_order() {
    // `set[2, 1, 1]`: occurrence 1 (2) is retained with no comparison;
    // occurrence 2 (1) is compared with the retained [2] (not equal) and is
    // retained; occurrence 3 (1) is compared with [2] (not equal), then with
    // [1] (equal) and is dropped. Each comparison of two integers admits
    // one member visit. The set is the
    // members ascending, [1, 2], occ = 3.
    let mut body = Body::new();
    let elements = [2, 1, 1].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Set, Some((1, 3)), elements);
    let (result, evidence) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Set, integers(&[1, 2])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (6, 3));
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 3);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_bag_constructor_keeps_each_occurrence_and_counts_occurrences_for_the_bound() {
    // `bag[3, 3]`: one comparison (equal) groups the second occurrence; the bag
    // lists both, so the bound count is 2 and occ = 3.
    let mut body = Body::new();
    let elements = [3, 3].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Bag, None, elements);
    let (result, evidence) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Bag, integers(&[3, 3])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (3, 3));
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 3);
}

#[test]
#[trace("FR-015-AC-10")]
fn an_ordered_set_constructor_keeps_first_occurrence_order() {
    // `orderedSet[3, 1, 3]`: [3, 1]; the third occurrence equals the first
    // retained member, so it stops after one comparison.
    let mut body = Body::new();
    let elements = [3, 1, 3].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::OrderedSet, None, elements);
    let (result, evidence) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::OrderedSet, integers(&[3, 1])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (5, 3));
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 3);
}

#[test]
#[trace("FR-015-AC-10")]
fn a_bound_violation_refuses_before_retention() {
    // `sequence[7, 8, 7]` at `[0, 2]`: the count 3 is above the maximum.
    // The bound check refuses before retention.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, Some((0, 2)), elements);
    let (result, evidence) = run(body, vec![], 1_000);
    let evaluation = result.expect("evaluates");
    assert!(matches!(
        evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Refused(
            Refusal::CardinalityOutOfBound { .. }
        ))
    ));
    // The refusal is located at the constructor node, the fourth node of the body.
    assert_eq!(evaluation.location, Some(at(3)));
    assert_eq!((work(&evidence), results(&evidence)), (3, 0));
}

#[test]
#[trace("FR-015-AC-10")]
fn a_denied_element_charge_is_incomplete_with_the_admitted_prefix() {
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, None, elements);
    let body = body.finish();
    let root = checked_root(&body);
    let (result, evidence) = evaluate(&package(), expression(Vec::new(), body), Vec::new(), 2);
    let CallFailure::Accounting(stop) = result.expect_err("third element needs work") else {
        panic!("expected typed accounting stop");
    };
    let AccountingStop::Denied(denial) = *stop else {
        panic!("expected work denial");
    };
    assert_eq!(denial.denied.counter, Counter::Work);
    assert_eq!(
        (
            denial.denied.limit,
            denial.denied.consumed,
            denial.denied.next
        ),
        (2, 2, 1)
    );
    assert_eq!(
        denial.event,
        EventDescriptor {
            stream_ordinal: 2,
            kind: EventKind::Span,
            phase_block: None,
            locus: EventLocus::Checked(root),
        }
    );
    assert_eq!(denial.event.stream_ordinal, evidence.pending.stream_ordinal);
    assert_eq!(denial.paid, evidence.paid);
    assert_eq!((work(&evidence), results(&evidence)), (2, 0));
}

// --- size and contains -------------------------------------------------------

fn size_of(kind: CollectionKind, elements: &[i64]) -> (Option<Integer>, term::AccountingEvidence) {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    size(&mut body, source);
    let (result, evidence) = run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        1_000,
    );
    (int_result(&result.expect("size evaluates")), evidence)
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
        assert_eq!(results(&charges), 1, "{kind:?}");
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn size_of_a_map_is_its_entry_count() {
    let mut body = Body::new();
    let source = body.local(0, map_value_type());
    size(&mut body, source);
    let (result, evidence) = run(
        body,
        vec![(map_value_type(), map_of(&[(1, 2), (3, 4)]))],
        1_000,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(2)));
    assert_eq!(results(&evidence), 1);
}

fn contains_run(
    kind: CollectionKind,
    elements: &[i64],
    probe: i64,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, term::AccountingEvidence) {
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
    // Each reached scalar member pays one collection visit.
    let (result, evidence) = contains_run(CollectionKind::Sequence, &[7, 8, 7], 8, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!((work(&evidence), results(&evidence)), (2, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_of_an_absent_value_compares_every_member_then_retains_false() {
    let (result, evidence) = contains_run(CollectionKind::Sequence, &[7, 8, 7], 9, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!((work(&evidence), results(&evidence)), (3, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_visits_each_distinct_bag_member_once() {
    // [3, 3, 5] holds two distinct members; the probe 5 is the second.
    let (result, evidence) = contains_run(CollectionKind::Bag, &[3, 3, 5], 5, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!((work(&evidence), results(&evidence)), (2, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_over_an_empty_collection_retains_false() {
    let (result, evidence) = contains_run(CollectionKind::Set, &[], 1, 1_000);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!((work(&evidence), results(&evidence)), (0, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn a_denied_member_visit_preserves_the_paid_prefix() {
    let kind = CollectionKind::Sequence;
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    let probe = body.int(8);
    contains(&mut body, source, probe);
    let body = body.finish();
    let root = checked_root(&body);
    let (result, evidence) = evaluate(
        &package(),
        expression(vec![value_type(kind)], body),
        vec![collection_of(kind, &[7, 8])],
        1,
    );
    let CallFailure::Accounting(stop) = result.expect_err("second member visit needs work") else {
        panic!("expected typed accounting stop");
    };
    let AccountingStop::Denied(denial) = *stop else {
        panic!("expected work denial");
    };
    assert_eq!(denial.denied.counter, Counter::Work);
    assert_eq!(
        (
            denial.denied.limit,
            denial.denied.consumed,
            denial.denied.next
        ),
        (1, 1, 1)
    );
    assert_eq!(
        denial.event,
        EventDescriptor {
            stream_ordinal: 1,
            kind: EventKind::CollectionVisit,
            phase_block: None,
            locus: EventLocus::Checked(root),
        }
    );
    assert_eq!(denial.event.stream_ordinal, evidence.pending.stream_ordinal);
    assert_eq!(denial.paid, evidence.paid);
    assert_eq!((work(&evidence), results(&evidence)), (1, 0));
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
    let (result, evidence) = run_contains(&[None, Some(1)], 1);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(0));
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
    // [1, u] looking for 2: the comparison with 1 is admitted, none for `u`.
    let (result, evidence) = run_contains(&[Some(1), None], 2);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    assert_eq!((work(&evidence), results(&evidence)), (1, 0));
    // [1, 1, u] looking for 1: the first member decides before `u`.
    let (result, evidence) = run_contains(&[Some(1), Some(1), None], 1);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!((work(&evidence), results(&evidence)), (1, 1));
}

// --- dropFirst and removeOne -------------------------------------------------

fn shrink(
    kind: CollectionKind,
    elements: &[i64],
    probe: Option<i64>,
) -> (Evaluation, term::AccountingEvidence) {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    match probe {
        None => drop_first(&mut body, source, value_type(kind)),
        Some(probe) => {
            let probe = body.int(probe);
            remove_one(&mut body, source, probe, value_type(kind))
        }
    };
    let (result, evidence) = run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
        1_000,
    );
    (result.expect("evaluates"), evidence)
}

#[test]
#[trace("FR-015-AC-10")]
fn drop_first_charges_only_the_formation_of_the_survivors() {
    // [7, 8, 7] -> [8, 7]: bound 2, retain occ = 3.
    let (evaluation, evidence) = shrink(CollectionKind::Sequence, &[7, 8, 7], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[8, 7])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (0, 3));
    // An empty source stays empty: bound 0, retain occ = 1.
    let (evaluation, evidence) = shrink(CollectionKind::OrderedSet, &[], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::OrderedSet, vec![]))
    );
    assert_eq!((work(&evidence), results(&evidence)), (0, 1));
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
    let (evaluation, evidence) = shrink(CollectionKind::Sequence, &[7, 8, 7], Some(7));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[8, 7])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (1, 3));
    // Bag [3, 3, 5] remove 3 reduces the multiplicity by one: [3, 5].
    let (evaluation, evidence) = shrink(CollectionKind::Bag, &[3, 3, 5], Some(3));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Bag, integers(&[3, 5])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (1, 3));
    // Set [1, 2, 3] remove 2: two comparisons, then [1, 3].
    let (evaluation, evidence) = shrink(CollectionKind::Set, &[1, 2, 3], Some(2));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Set, integers(&[1, 3])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (2, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn remove_one_of_a_missing_value_scans_everything_and_keeps_every_occurrence() {
    let (evaluation, evidence) = shrink(CollectionKind::Sequence, &[7, 8], Some(9));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[7, 8])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (2, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn shrinking_keeps_an_unavailable_occurrence_and_stops_a_scan_that_meets_one() {
    // dropFirst of [u, 1] is [1].
    let mut body = Body::new();
    let local = unavailable_literal(&mut body, &[None, Some(1)]);
    drop_first(&mut body, local, value_type(CollectionKind::Sequence));
    let (result, evidence) = run(body, vec![], 1_000);
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[1])))
    );
    assert_eq!((work(&evidence), results(&evidence)), (0, 2));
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
    let (result, evidence) = run(body, vec![], 1_000);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(0));
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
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
) -> (Result<Evaluation, CallFailure>, term::AccountingEvidence) {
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
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (2, 5));
}

#[test]
#[trace("FR-015-AC-10")]
fn map_into_a_set_coalesces_equal_results_with_membership_comparisons() {
    // `map(x in set[1, 2]: 0)`: two visits, then occurrence 2 (0) is compared
    // with the retained [0] (equal), then bound 1 and retain occ = 2.
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (3, 2));
}

#[test]
#[trace("FR-015-AC-10")]
fn filter_forms_the_survivors_with_no_membership_comparison() {
    // `filter(x in [7, 8, 9]: x > 7)`: each visit then one ordering; survivors
    // [8, 9] are formed with bound 2 and retain occ = 3.
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (3, 6));
}

#[test]
#[trace("FR-015-AC-10")]
fn forall_stops_at_the_first_false_and_retains_a_scalar() {
    // `forall(x in [7, 8, 9, 10]: x < 9)`: false at 9, the third occurrence.
    let (result, evidence) = query_run(
        Visit::Forall,
        CollectionKind::Sequence,
        &[7, 8, 9, 10],
        ValueType::Boolean,
        1_000,
        less_than(9),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!((work(&evidence), results(&evidence)), (3, 4));

    // No occurrence fails: every one is visited, the result is true.
    let (result, evidence) = query_run(
        Visit::Forall,
        CollectionKind::Sequence,
        &[7, 8],
        ValueType::Boolean,
        1_000,
        less_than(9),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!((work(&evidence), results(&evidence)), (2, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn exists_stops_at_the_first_true_and_is_false_for_an_empty_source() {
    // `exists(x in [7, 8, 9]: x > 7)`: true at 8, the second occurrence.
    let (result, evidence) = query_run(
        Visit::Exists,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Boolean,
        1_000,
        greater_than(7),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!((work(&evidence), results(&evidence)), (2, 3));
    let (result, evidence) = query_run(
        Visit::Exists,
        CollectionKind::Set,
        &[],
        ValueType::Boolean,
        1_000,
        greater_than(7),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    assert_eq!((work(&evidence), results(&evidence)), (0, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn count_visits_every_occurrence_and_retains_into_its_domain() {
    // `count<Integer>(x in [7, 8, 9]: x > 7)` is 2.
    let (result, evidence) = query_run(
        Visit::Count,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Integer,
        1_000,
        greater_than(7),
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(2)));
    assert_eq!((work(&evidence), results(&evidence)), (3, 4));
    // `count<Int[0, 1]>`: the count 2 is outside its domain, refused with no
    // retain.
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (3, 3));
}

fn summand(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
    body.local(slot, ValueType::Integer)
}

#[test]
#[trace("FR-015-AC-10")]
fn sum_seeds_with_the_first_summand_then_adds_each_later_one() {
    // `sum<Integer>(x in [7, 8, 9]: x)` = 24: visit 7 (seed, no addition),
    // visit 8 + one addition, visit 9 + one addition, then a scalar retain.
    let (result, evidence) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Integer,
        1_000,
        summand,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(24)));
    assert_eq!((work(&evidence), results(&evidence)), (3, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_sum_retains_zero_only_when_its_domain_admits_it() {
    let (result, evidence) = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[],
        ValueType::Integer,
        1_000,
        summand,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(0)));
    assert_eq!((work(&evidence), results(&evidence)), (0, 1));
    // `Int[1, 5]` does not admit 0: undefined at the sum, with no charge.
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
}

#[test]
#[trace("FR-015-AC-10")]
fn a_sum_prefix_outside_its_domain_is_undefined_with_no_later_charge() {
    // `sum<Int[0, 20]>` over [7, 8, 9]: 7 + 8 = 15 is a member, 15 + 9 = 24 is
    // not. The addition charges operands and arithmetic, decides membership,
    // and makes no retain; the sum then makes no later charge.
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (3, 1));
    // A seed outside the domain is undefined at once after its visit.
    let (result, evidence) = query_run(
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
    assert_eq!((work(&evidence), results(&evidence)), (1, 0));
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
    let (result, evidence) = run_over(
        Visit::Map,
        value_type(CollectionKind::Sequence),
        &[Some(1), None],
        plus_one,
    );
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    assert_eq!((work(&evidence), results(&evidence)), (2, 1));
    // `forall(x in [1, u]: x < 2)`: true so far, then incomplete at `u`.
    fn below_two(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
        let x = body.local(slot, ValueType::Integer);
        let limit = body.int(2);
        body.order(OrderingOperator::Less, x, limit)
    }
    let (result, evidence) = run_over(
        Visit::Forall,
        ValueType::Boolean,
        &[Some(1), None],
        below_two,
    );
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    assert_eq!((work(&evidence), results(&evidence)), (2, 1));
    // `exists(x in [1, 1, u]: x < 2)` is decided true at the first occurrence.
    let (result, evidence) = run_over(
        Visit::Exists,
        ValueType::Boolean,
        &[Some(1), Some(1), None],
        below_two,
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    assert_eq!((work(&evidence), results(&evidence)), (1, 2));
}

// --- fold and reduce ---------------------------------------------------------

fn fold_run(
    kind: CollectionKind,
    elements: &[i64],
    with_identity: bool,
) -> (Result<Evaluation, CallFailure>, term::AccountingEvidence) {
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
        let (result, evidence) = fold_run(kind, &[1, 2, 3], true);
        assert_eq!(
            int_result(&result.expect("evaluates")),
            Some(big(6)),
            "{kind:?}"
        );
        assert_eq!((work(&evidence), results(&evidence)), (3, 4));
        // The accumulator 6 retains occ = 1.
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_fold_retains_only_its_identity() {
    let (result, evidence) = fold_run(CollectionKind::Sequence, &[], true);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(0)));
    assert_eq!((work(&evidence), results(&evidence)), (0, 1));
}

#[test]
#[trace("FR-015-AC-10")]
fn reduce_initializes_from_the_first_occurrence_and_steps_the_rest() {
    // [1, 2, 3]: visit 1 (initialize, no step), then visit + step for 2 and 3.
    let (result, evidence) = fold_run(CollectionKind::Sequence, &[1, 2, 3], false);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(6)));
    assert_eq!((work(&evidence), results(&evidence)), (3, 3));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_reduce_is_undefined_without_retention() {
    let (result, evidence) = fold_run(CollectionKind::Sequence, &[], false);
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(Undefined::EmptyReduction)
    );
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
}

// --- flatten -----------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn flatten_visits_each_outer_and_inner_occurrence_and_retains_result() {
    // [[1, 2], [3]]: outer 1, inner 1, inner 2, outer 2, inner 3: five visits;
    // then bound 3 and retain occ = 4.
    let outer = nested_type(CollectionKind::Sequence, CollectionKind::Sequence);
    let mut body = Body::new();
    let source = body.local(0, outer.clone());
    flatten(&mut body, source, value_type(CollectionKind::Sequence));
    let (result, evidence) = run(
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
    assert_eq!((work(&evidence), results(&evidence)), (5, 4));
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
    let (result, evidence) = run(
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
    assert_eq!((work(&evidence), results(&evidence)), (8, 3));
}

// --- bytes -------------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn bytes_length_and_concat_read_octets_without_retention() {
    let mut body = Body::new();
    let left = body.local(0, ValueType::Bytes);
    let right = body.local(1, ValueType::Bytes);
    let joined = body.add(NodeKind::BytesConcat(left, right), ValueType::Bytes);
    body.add(NodeKind::BytesLength(joined), ValueType::Integer);
    let (result, evidence) = run(
        body,
        vec![
            (ValueType::Bytes, Value::Bytes(vec![0x00, 0xff])),
            (ValueType::Bytes, Value::Bytes(vec![0x01])),
        ],
        1_000,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(3)));
    assert_eq!(results(&evidence), 0);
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

fn unsupported_form(
    body: Body,
    parameters: Vec<(ValueType, Value)>,
) -> (String, term::AccountingEvidence) {
    let (result, evidence) = run(body, parameters, 1_000);
    let CallFailure::Unsupported(entry) = result.map(|_| ()).expect_err("typed Unsupported") else {
        panic!("expected Unsupported");
    };
    let UnsupportedCause::Untranslatable { construct, .. } = entry.cause else {
        panic!("expected an untranslatable construct");
    };
    (construct.name().to_owned(), evidence)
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
    let (form, evidence) = unsupported_form(body, vec![]);
    assert_eq!(form, "map");
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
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
    let (form, evidence) = unsupported_form(
        body,
        vec![(
            value_type(CollectionKind::Sequence),
            collection_of(CollectionKind::Sequence, &[1]),
        )],
    );
    assert_eq!(form, "convert_collection");
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
    // The `only` query is not an FR-145 form.
    let mut body = Body::new();
    let source = body.local(0, value_type(CollectionKind::Sequence));
    let inner = body.local(1, ValueType::Integer);
    query(&mut body, Visit::Only, 1, source, inner, ValueType::Integer);
    let (form, evidence) = unsupported_form(
        body,
        vec![(
            value_type(CollectionKind::Sequence),
            collection_of(CollectionKind::Sequence, &[1]),
        )],
    );
    assert_eq!(form, "query");
    assert_eq!((work(&evidence), results(&evidence)), (0, 0));
}

#[test]
#[trace("FR-015-AC-10")]
fn every_collection_kind_gives_its_value_and_accounting_totals() {
    // One run of each listed kind's test: `collection` (sequence, set, bag,
    // ordered set, empty, bound refusal located at the node, denied charge),
    // `size`, `contains`, `drop_first`, `remove_one`, the `query` forms `map`,
    // `filter`, `forall`, `exists`, `count` (with its located domain refusal)
    // and `sum`, `fold` and `reduce`, `flatten`, and `bytes_length` and
    // `bytes_concat`.
    a_sequence_constructor_accounts_for_elements_and_retains_occurrences();
    an_empty_constructor_retains_one_occurrence();
    a_set_constructor_visits_members_in_retention_order();
    a_bag_constructor_keeps_each_occurrence_and_counts_occurrences_for_the_bound();
    an_ordered_set_constructor_keeps_first_occurrence_order();
    a_bound_violation_refuses_before_retention();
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
    flatten_visits_each_outer_and_inner_occurrence_and_retains_result();
    bytes_length_and_concat_read_octets_without_retention();
}
