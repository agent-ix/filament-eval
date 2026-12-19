// SPDX-License-Identifier: AGPL-3.0-or-later
//! Collection nodes (S4): constructors, `size`, `contains`, `dropFirst`,
//! `removeOne`, the queries `map`, `filter`, `forall`, `exists`, `count` and
//! `sum`, `fold` and `reduce`, `flatten` and the `Bytes` reads.
//!
//! Every expectation is derived by hand from FR-144/FR-145 before any run.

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
    Bounds, Cancel, CollectionKind, Integer, LimitKind, Needed, OrderingOperator, Outcome, Refusal,
    SemanticStop, Stop, Undefined, Value, ValueLimits, ValueType,
};
use ix_trace_rs::trace;
use term::{big, bounds, copy_type, evaluate, expression, int_type, storage, Body, Package};

use coll::{
    collection_of, collection_result, contains, drop_first, flatten, fold, integers, literal,
    map_of, map_value_type, nested_of, nested_type, query, remove_one, size, unavailable_index,
    unavailable_literal, value_type,
};
use family::{bool_result, int_result, undefined};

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
fn run(body: Body, parameters: Vec<(ValueType, Value)>) -> Result<Evaluation, CallFailure> {
    let (types, values): (Vec<_>, Vec<_>) = parameters.into_iter().unzip();
    evaluate(&package(), expression(types, body.finish()), values)
}

/// Whether `evaluation` ended refused with a refusal `matches` accepts.
fn refused_with(evaluation: &Evaluation, matches: impl Fn(&Refusal) -> bool) -> bool {
    matches!(
        &evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(
            SemanticStop::Refused(refusal)
        ))) if matches(refusal)
    )
}

// --- constructors ------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn a_sequence_constructor_keeps_every_occurrence_in_order() {
    // `sequence[7, 8, 7]`.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, None, elements);
    let evaluation = run(body, vec![]).expect("the constructor evaluates");
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[7, 8, 7])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_constructor_forms_an_empty_collection() {
    let mut body = Body::new();
    literal(&mut body, CollectionKind::Sequence, None, vec![]);
    assert_eq!(
        collection_result(&run(body, vec![]).expect("evaluates")),
        Some((CollectionKind::Sequence, vec![]))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn a_set_constructor_keeps_the_distinct_members_ascending() {
    // `set[2, 1, 1]` is the members ascending, [1, 2].
    let mut body = Body::new();
    let elements = [2, 1, 1].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Set, Some((1, 3)), elements);
    assert_eq!(
        collection_result(&run(body, vec![]).expect("evaluates")),
        Some((CollectionKind::Set, integers(&[1, 2])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn a_bag_constructor_keeps_each_occurrence() {
    // `bag[3, 3]` lists both occurrences.
    let mut body = Body::new();
    let elements = [3, 3].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Bag, None, elements);
    assert_eq!(
        collection_result(&run(body, vec![]).expect("evaluates")),
        Some((CollectionKind::Bag, integers(&[3, 3])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn an_ordered_set_constructor_keeps_first_occurrence_order() {
    // `orderedSet[3, 1, 3]`: [3, 1].
    let mut body = Body::new();
    let elements = [3, 1, 3].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::OrderedSet, None, elements);
    assert_eq!(
        collection_result(&run(body, vec![]).expect("evaluates")),
        Some((CollectionKind::OrderedSet, integers(&[3, 1])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn a_bound_violation_refuses_at_the_constructor_node_and_never_retains() {
    // `sequence[7, 8, 7]` at `[0, 2]`: the count 3 is above the maximum.
    let mut body = Body::new();
    let elements = [7, 8, 7].map(|n| body.int(n)).to_vec();
    literal(&mut body, CollectionKind::Sequence, Some((0, 2)), elements);
    let evaluation = run(body, vec![]).expect("evaluates");
    assert!(refused_with(&evaluation, |refusal| matches!(
        refusal,
        Refusal::CardinalityOutOfBound { .. }
    )));
    // The refusal is located at the constructor node, the fourth node of the body.
    assert_eq!(evaluation.location, Some(at(3)));
}

// --- size and contains -------------------------------------------------------

fn size_of(kind: CollectionKind, elements: &[i64]) -> Option<Integer> {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    size(&mut body, source);
    let result = run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
    );
    int_result(&result.expect("size evaluates"))
}

#[test]
#[trace("FR-015-AC-10")]
fn size_is_the_occurrence_or_member_count() {
    for (kind, elements, count) in [
        (CollectionKind::Sequence, &[7, 8, 7][..], 3),
        (CollectionKind::Set, &[1, 2][..], 2),
        (CollectionKind::Bag, &[3, 3, 5][..], 3),
        (CollectionKind::OrderedSet, &[4, 5, 6, 7][..], 4),
        (CollectionKind::Sequence, &[][..], 0),
    ] {
        assert_eq!(size_of(kind, elements), Some(big(count)), "{kind:?}");
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn size_of_a_map_is_its_entry_count() {
    let mut body = Body::new();
    let source = body.local(0, map_value_type());
    size(&mut body, source);
    let result = run(body, vec![(map_value_type(), map_of(&[(1, 2), (3, 4)]))]);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(2)));
}

fn contains_run(
    kind: CollectionKind,
    elements: &[i64],
    probe: i64,
) -> Result<Evaluation, CallFailure> {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    let probe = body.int(probe);
    contains(&mut body, source, probe);
    run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
    )
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_finds_a_member_in_visiting_order() {
    let result = contains_run(CollectionKind::Sequence, &[7, 8, 7], 8);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_of_an_absent_value_is_false() {
    let result = contains_run(CollectionKind::Sequence, &[7, 8, 7], 9);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_visits_each_distinct_bag_member() {
    // [3, 3, 5] holds two distinct members; the probe 5 is the second.
    let result = contains_run(CollectionKind::Bag, &[3, 3, 5], 5);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_over_an_empty_collection_is_false() {
    let result = contains_run(CollectionKind::Set, &[], 1);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
}

#[test]
#[trace("FR-015-AC-10")]
fn contains_stops_with_the_unavailable_cause_at_the_first_unavailable_occurrence() {
    let run_contains = |elements: &[Option<i64>], probe: i64| {
        let mut body = Body::new();
        let source = unavailable_literal(&mut body, elements);
        let probe = body.int(probe);
        contains(&mut body, source, probe);
        run(body, vec![])
    };
    // [u, 1]: incomplete at index 0.
    let result = run_contains(&[None, Some(1)], 1);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(0));
    // [1, u] looking for 2: the comparison with 1 is made, none for `u`.
    let result = run_contains(&[Some(1), None], 2);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    // [1, 1, u] looking for 1: the first member decides before `u`.
    let result = run_contains(&[Some(1), Some(1), None], 1);
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
}

// --- dropFirst and removeOne -------------------------------------------------

fn shrink(kind: CollectionKind, elements: &[i64], probe: Option<i64>) -> Evaluation {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    match probe {
        None => drop_first(&mut body, source, value_type(kind)),
        Some(probe) => {
            let probe = body.int(probe);
            remove_one(&mut body, source, probe, value_type(kind))
        }
    };
    run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
    )
    .expect("evaluates")
}

#[test]
#[trace("FR-015-AC-10")]
fn drop_first_forms_the_survivors() {
    // [7, 8, 7] -> [8, 7].
    let evaluation = shrink(CollectionKind::Sequence, &[7, 8, 7], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[8, 7])))
    );
    // An empty source stays empty.
    let evaluation = shrink(CollectionKind::OrderedSet, &[], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::OrderedSet, vec![]))
    );
    let evaluation = shrink(CollectionKind::OrderedSet, &[4, 5, 6], None);
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::OrderedSet, integers(&[5, 6])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn remove_one_forms_the_survivors_after_the_first_match() {
    // Sequence [7, 8, 7] remove 7: the first member matches; [8, 7].
    let evaluation = shrink(CollectionKind::Sequence, &[7, 8, 7], Some(7));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[8, 7])))
    );
    // Bag [3, 3, 5] remove 3 reduces the multiplicity by one: [3, 5].
    let evaluation = shrink(CollectionKind::Bag, &[3, 3, 5], Some(3));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Bag, integers(&[3, 5])))
    );
    // Set [1, 2, 3] remove 2: [1, 3].
    let evaluation = shrink(CollectionKind::Set, &[1, 2, 3], Some(2));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Set, integers(&[1, 3])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn remove_one_of_a_missing_value_keeps_every_occurrence() {
    let evaluation = shrink(CollectionKind::Sequence, &[7, 8], Some(9));
    assert_eq!(
        collection_result(&evaluation),
        Some((CollectionKind::Sequence, integers(&[7, 8])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn shrinking_keeps_an_unavailable_occurrence_and_stops_a_scan_that_meets_one() {
    // dropFirst of [u, 1] is [1].
    let mut body = Body::new();
    let local = unavailable_literal(&mut body, &[None, Some(1)]);
    drop_first(&mut body, local, value_type(CollectionKind::Sequence));
    assert_eq!(
        collection_result(&run(body, vec![]).expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[1])))
    );
    // removeOne(1) of [u, 1] is incomplete at index 0.
    let mut body = Body::new();
    let local = unavailable_literal(&mut body, &[None, Some(1)]);
    let probe = body.int(1);
    remove_one(
        &mut body,
        local,
        probe,
        value_type(CollectionKind::Sequence),
    );
    let result = run(body, vec![]);
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(0));
}

// --- queries -----------------------------------------------------------------

/// `visit(x in p0: predicate(x))` over a source parameter; the binder is slot 1.
fn query_run(
    visit: Visit,
    kind: CollectionKind,
    elements: &[i64],
    result: ValueType,
    predicate: impl FnOnce(&mut Body, usize) -> filament_checked::node::NodeId,
) -> Result<Evaluation, CallFailure> {
    let mut body = Body::new();
    let source = body.local(0, value_type(kind));
    let inner = predicate(&mut body, 1);
    query(&mut body, visit, 1, source, inner, result);
    run(
        body,
        vec![(value_type(kind), collection_of(kind, elements))],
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
    // `map(x in [7, 8]: x + 1)`.
    let result = query_run(
        Visit::Map,
        CollectionKind::Sequence,
        &[7, 8],
        value_type(CollectionKind::Sequence),
        plus_one,
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[8, 9])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn map_into_a_set_coalesces_equal_results() {
    // `map(x in set[1, 2]: 0)`: the two zeros coalesce into one member.
    let result = query_run(
        Visit::Map,
        CollectionKind::Set,
        &[1, 2],
        value_type(CollectionKind::Set),
        |body, _| body.int(0),
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Set, integers(&[0])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn filter_forms_the_survivors() {
    // `filter(x in [7, 8, 9]: x > 7)`: survivors [8, 9].
    let result = query_run(
        Visit::Filter,
        CollectionKind::Sequence,
        &[7, 8, 9],
        value_type(CollectionKind::Sequence),
        greater_than(7),
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[8, 9])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn forall_is_false_at_the_first_false_and_true_when_no_occurrence_fails() {
    // `forall(x in [7, 8, 9, 10]: x < 9)`: false at 9, the third occurrence.
    let result = query_run(
        Visit::Forall,
        CollectionKind::Sequence,
        &[7, 8, 9, 10],
        ValueType::Boolean,
        less_than(9),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
    // No occurrence fails: the result is true.
    let result = query_run(
        Visit::Forall,
        CollectionKind::Sequence,
        &[7, 8],
        ValueType::Boolean,
        less_than(9),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
}

#[test]
#[trace("FR-015-AC-10")]
fn exists_is_true_at_the_first_true_and_false_for_an_empty_source() {
    // `exists(x in [7, 8, 9]: x > 7)`: true at 8, the second occurrence.
    let result = query_run(
        Visit::Exists,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Boolean,
        greater_than(7),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
    let result = query_run(
        Visit::Exists,
        CollectionKind::Set,
        &[],
        ValueType::Boolean,
        greater_than(7),
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(false));
}

#[test]
#[trace("FR-015-AC-10")]
fn count_counts_every_matching_occurrence_into_its_domain() {
    // `count<Integer>(x in [7, 8, 9]: x > 7)` is 2.
    let result = query_run(
        Visit::Count,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Integer,
        greater_than(7),
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(2)));
    // `count<Int[0, 1]>`: the count 2 is outside its domain, refused.
    let result = query_run(
        Visit::Count,
        CollectionKind::Sequence,
        &[7, 8, 9],
        int_type(0, 1),
        greater_than(7),
    );
    let evaluation = result.expect("evaluates");
    // The count node is the fifth node: source, `x`, the limit, the ordering, the query.
    assert_eq!(evaluation.location, Some(at(4)));
    assert!(refused_with(&evaluation, |refusal| matches!(
        refusal,
        Refusal::IntegerOutOfDomain { .. }
    )));
}

fn summand(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
    body.local(slot, ValueType::Integer)
}

#[test]
#[trace("FR-015-AC-10")]
fn sum_seeds_with_the_first_summand_then_adds_each_later_one() {
    // `sum<Integer>(x in [7, 8, 9]: x)` = 24.
    let result = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[7, 8, 9],
        ValueType::Integer,
        summand,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(24)));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_sum_is_zero_only_when_its_domain_admits_it() {
    let result = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[],
        ValueType::Integer,
        summand,
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(0)));
    // `Int[1, 5]` does not admit 0: undefined at the sum.
    let result = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[],
        int_type(1, 5),
        summand,
    );
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(&Undefined::SumOutOfDomain)
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn a_sum_prefix_outside_its_domain_is_undefined() {
    // `sum<Int[0, 20]>` over [7, 8, 9]: 7 + 8 = 15 is a member, 15 + 9 = 24 is
    // not.
    let result = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[7, 8, 9],
        int_type(0, 20),
        summand,
    );
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(&Undefined::SumOutOfDomain)
    );
    // A seed outside the domain is undefined at once after its visit.
    let result = query_run(
        Visit::Sum,
        CollectionKind::Sequence,
        &[9],
        int_type(0, 5),
        summand,
    );
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(&Undefined::SumOutOfDomain)
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn a_query_over_an_unavailable_occurrence_stops_at_it() {
    let run_over = |visit: Visit,
                    result: ValueType,
                    elements: &[Option<i64>],
                    f: fn(&mut Body, usize) -> filament_checked::node::NodeId| {
        let mut body = Body::new();
        let source = unavailable_literal(&mut body, elements);
        let inner = f(&mut body, 1);
        query(&mut body, visit, 1, source, inner, result);
        run(body, vec![])
    };
    // `map(x in [1, u]: x + 1)`: incomplete at `u`; no formation.
    let result = run_over(
        Visit::Map,
        value_type(CollectionKind::Sequence),
        &[Some(1), None],
        plus_one,
    );
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    // `forall(x in [1, u]: x < 2)`: true so far, then incomplete at `u`.
    fn below_two(body: &mut Body, slot: usize) -> filament_checked::node::NodeId {
        let x = body.local(slot, ValueType::Integer);
        let limit = body.int(2);
        body.order(OrderingOperator::Less, x, limit)
    }
    let result = run_over(
        Visit::Forall,
        ValueType::Boolean,
        &[Some(1), None],
        below_two,
    );
    assert_eq!(unavailable_index(&result.expect("evaluates")), Some(1));
    // `exists(x in [1, 1, u]: x < 2)` is decided true at the first occurrence.
    let result = run_over(
        Visit::Exists,
        ValueType::Boolean,
        &[Some(1), Some(1), None],
        below_two,
    );
    assert_eq!(bool_result(&result.expect("evaluates")), Some(true));
}

// --- fold and reduce ---------------------------------------------------------

fn fold_run(
    kind: CollectionKind,
    elements: &[i64],
    with_identity: bool,
) -> Result<Evaluation, CallFailure> {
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
    )
}

#[test]
#[trace("FR-015-AC-10")]
fn fold_steps_each_occurrence_into_the_accumulator() {
    for kind in [
        CollectionKind::Sequence,
        CollectionKind::Set,
        CollectionKind::OrderedSet,
    ] {
        let result = fold_run(kind, &[1, 2, 3], true);
        assert_eq!(
            int_result(&result.expect("evaluates")),
            Some(big(6)),
            "{kind:?}"
        );
    }
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_fold_is_its_identity() {
    let result = fold_run(CollectionKind::Sequence, &[], true);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(0)));
}

#[test]
#[trace("FR-015-AC-10")]
fn reduce_initializes_from_the_first_occurrence_and_steps_the_rest() {
    // [1, 2, 3]: initialize with 1, then step 2 and 3.
    let result = fold_run(CollectionKind::Sequence, &[1, 2, 3], false);
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(6)));
}

#[test]
#[trace("FR-015-AC-10")]
fn an_empty_reduce_is_undefined() {
    let result = fold_run(CollectionKind::Sequence, &[], false);
    assert_eq!(
        undefined(&result.expect("evaluates")),
        Some(&Undefined::EmptyReduction)
    );
}

// --- flatten -----------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn flatten_forms_the_nested_occurrences_in_order() {
    // [[1, 2], [3]] flattens to [1, 2, 3].
    let outer = nested_type(CollectionKind::Sequence, CollectionKind::Sequence);
    let mut body = Body::new();
    let source = body.local(0, copy_type(&outer));
    flatten(&mut body, source, value_type(CollectionKind::Sequence));
    let result = run(
        body,
        vec![(
            outer,
            nested_of(
                CollectionKind::Sequence,
                CollectionKind::Sequence,
                &[&[1, 2], &[3]],
            ),
        )],
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Sequence, integers(&[1, 2, 3])))
    );
}

#[test]
#[trace("FR-015-AC-10")]
fn flatten_into_a_set_unions_the_nested_members() {
    // [[1, 2], [2]] into a set: the occurrences [1, 2, 2] keep {1, 2}.
    let outer = nested_type(CollectionKind::Sequence, CollectionKind::Sequence);
    let mut body = Body::new();
    let source = body.local(0, copy_type(&outer));
    flatten(&mut body, source, value_type(CollectionKind::Set));
    let result = run(
        body,
        vec![(
            outer,
            nested_of(
                CollectionKind::Sequence,
                CollectionKind::Sequence,
                &[&[1, 2], &[2]],
            ),
        )],
    );
    assert_eq!(
        collection_result(&result.expect("evaluates")),
        Some((CollectionKind::Set, integers(&[1, 2])))
    );
}

// --- bytes -------------------------------------------------------------------

#[test]
#[trace("FR-015-AC-10")]
fn bytes_length_and_concat_read_octets() {
    let mut body = Body::new();
    let left = body.local(0, ValueType::Bytes);
    let right = body.local(1, ValueType::Bytes);
    let joined = body.add(NodeKind::BytesConcat(left, right), ValueType::Bytes);
    body.add(NodeKind::BytesLength(joined), ValueType::Integer);
    let result = run(
        body,
        vec![
            (ValueType::Bytes, bytes(&[0x00, 0xff])),
            (ValueType::Bytes, bytes(&[0x01])),
        ],
    );
    assert_eq!(int_result(&result.expect("evaluates")), Some(big(3)));
    // `concat` yields the octets of the left operand then the right.
    let mut body = Body::new();
    let left = body.local(0, ValueType::Bytes);
    let right = body.local(1, ValueType::Bytes);
    body.add(NodeKind::BytesConcat(left, right), ValueType::Bytes);
    let result = run(
        body,
        vec![
            (ValueType::Bytes, bytes(&[0x00, 0xff])),
            (ValueType::Bytes, bytes(&[0x01])),
        ],
    );
    assert!(matches!(
        result.expect("evaluates").outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Completed(Value::Bytes(bytes)))
            if bytes.as_slice() == [0x00, 0xff, 0x01]
    ));
}

/// Evaluate `left ++ right` with at most `limit` text-input bytes per value.
fn concat_under_limit(limit: u64, left: &[u8], right: &[u8]) -> Evaluation {
    let mut body = Body::new();
    let left_node = body.local(0, ValueType::Bytes);
    let right_node = body.local(1, ValueType::Bytes);
    body.add(
        NodeKind::BytesConcat(left_node, right_node),
        ValueType::Bytes,
    );
    let bounds = Bounds::new(
        ValueLimits {
            text_input_bytes: limit,
            ..term::limits()
        },
        Cancel::new(),
    );
    let (types, values): (Vec<_>, Vec<_>) = [
        (ValueType::Bytes, bytes(left)),
        (ValueType::Bytes, bytes(right)),
    ]
    .into_iter()
    .unzip();
    term::evaluate_under(
        &bounds,
        &package(),
        expression(types, body.finish()),
        values,
    )
    .expect("evaluates")
}

#[test]
#[trace("FR-015-AC-10")]
fn bytes_concat_over_the_text_limit_stops_with_the_needed_length() {
    let evaluation = concat_under_limit(4, &[0, 1, 2], &[3, 4]);
    assert!(matches!(
        evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::TextInputBytes,
            bound: 4,
            needed: Needed::Exact(5),
        }))
    ));
}

#[test]
#[trace("FR-015-AC-10")]
fn bytes_concat_that_exactly_fits_the_text_limit_completes() {
    let evaluation = concat_under_limit(4, &[0, 1], &[2, 3]);
    assert!(matches!(
        evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Completed(Value::Bytes(joined)))
            if joined.as_slice() == [0, 1, 2, 3]
    ));
}

#[test]
#[trace("FR-015-AC-10")]
fn bytes_concat_one_byte_over_the_text_limit_stops() {
    let evaluation = concat_under_limit(3, &[0, 1], &[2, 3]);
    assert!(matches!(
        evaluation.outcome,
        filament_eval::FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::TextInputBytes,
            bound: 3,
            needed: Needed::Exact(4),
        }))
    ));
}

// --- nodes left typed Unsupported --------------------------------------------

fn unsupported_form(body: Body, parameters: Vec<(ValueType, Value)>) -> String {
    let result = run(body, parameters);
    let CallFailure::Unsupported(entry) = result.map(|_| ()).expect_err("typed Unsupported") else {
        panic!("expected Unsupported");
    };
    let UnsupportedCause::Untranslatable { construct, .. } = entry.cause else {
        panic!("expected an untranslatable construct");
    };
    construct.name().to_owned()
}

#[test]
#[trace("FR-015-AC-10")]
fn map_conversion_and_only_stay_typed_unsupported() {
    // A map literal: no evaluation order is stated for it.
    let mut body = Body::new();
    let map_value = map_value_type();
    let map_type = match &map_value {
        ValueType::Map(map_type) => map_type
            .checked_copy(&term::bounds(), &term::storage())
            .expect("a map type copies"),
        _ => unreachable!("a map type"),
    };
    body.add(
        NodeKind::Map {
            map_type,
            entries: vec![],
        },
        map_value_type(),
    );
    assert_eq!(unsupported_form(body, vec![]), "map");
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
    let form = unsupported_form(
        body,
        vec![(
            value_type(CollectionKind::Sequence),
            collection_of(CollectionKind::Sequence, &[1]),
        )],
    );
    assert_eq!(form, "convert_collection");
    // The `only` query is not an FR-145 form.
    let mut body = Body::new();
    let source = body.local(0, value_type(CollectionKind::Sequence));
    let inner = body.local(1, ValueType::Integer);
    query(&mut body, Visit::Only, 1, source, inner, ValueType::Integer);
    let form = unsupported_form(
        body,
        vec![(
            value_type(CollectionKind::Sequence),
            collection_of(CollectionKind::Sequence, &[1]),
        )],
    );
    assert_eq!(form, "query");
}

fn bytes(octets: &[u8]) -> Value {
    Value::bytes(octets, &bounds(), &storage()).expect("the fixture bytes are admitted")
}
