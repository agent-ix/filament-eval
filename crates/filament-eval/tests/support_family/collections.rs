// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fixtures for the S4 collection-node tests: collection values and types,
//! node builders over [`term::Body`], and readers for the meter.
//!
//! Every expected value and charge list in the tests is derived by hand from
//! `filament.value.accounting/v1` and FR-144/FR-145. None is read from a
//! product run.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use filament_checked::node::{NodeId, Visit};
use filament_checked::NodeKind;
use filament_eval::{Evaluation, FamilyOutcome, FamilyResult};
use filament_exact::{
    from_admitted, from_admitted_map, CardinalityBound, ChargePoint, CollectionKind,
    CollectionType, Integer, LimitKind, MapType, Meter, Outcome, Value, ValueType,
};

use filament_semantic_value::catalog::CatalogCode;

use super::term::{int, Body};

pub const ELEMENT: ChargePoint = ChargePoint::CollectionElement;
pub const VISIT: ChargePoint = ChargePoint::CollectionVisit;
pub const WALK: ChargePoint = ChargePoint::CollectionMemberWalk;
pub const TEST: ChargePoint = ChargePoint::CollectionMemberTest;
pub const BOUND: ChargePoint = ChargePoint::CollectionBound;
pub const RETAIN: ChargePoint = ChargePoint::CollectionResultRetain;

/// The three points of one integer `+`, `-` or `*`.
pub const ARITHMETIC: [ChargePoint; 3] = [
    ChargePoint::IntegerArithmeticOperands,
    ChargePoint::IntegerArithmeticArithmetic,
    ChargePoint::IntegerArithmeticResultRetain,
];

/// The three points of one integer ordering.
pub const ORDERING: [ChargePoint; 3] = [
    ChargePoint::OrderingOperands,
    ChargePoint::OrderingArithmetic,
    ChargePoint::OrderingResultRetain,
];

/// `kind<Integer>` with an optional inclusive bound.
pub fn ty(kind: CollectionKind, bound: Option<(u64, u64)>) -> CollectionType {
    typed(kind, ValueType::Integer, bound)
}

/// `kind<element>` with an optional inclusive bound.
pub fn typed(
    kind: CollectionKind,
    element: ValueType,
    bound: Option<(u64, u64)>,
) -> CollectionType {
    CollectionType::new(
        kind,
        element,
        bound.map(|(low, high)| CardinalityBound::new(low, high).expect("a non-empty bound")),
    )
}

/// The `ValueType` of `kind<Integer>` with no bound.
pub fn value_type(kind: CollectionKind) -> ValueType {
    ValueType::collection(ty(kind, None))
}

/// A collection value of `kind<Integer>`; `elements` must already be in the
/// kind's canonical order.
pub fn collection_of(kind: CollectionKind, elements: &[i64]) -> Value {
    from_admitted(ty(kind, None), elements.iter().map(|n| int(*n)).collect())
}

/// A sequence of `Integer` with an unavailable occurrence at each `None`.
pub fn sequence_with_unavailable(elements: &[Option<i64>]) -> Value {
    from_admitted(
        ty(CollectionKind::Sequence, None),
        elements
            .iter()
            .map(|element| match element {
                Some(n) => int(*n),
                None => Value::UnavailableSequenceOccurrence,
            })
            .collect(),
    )
}

/// A collection of collections, `outer<inner<Integer>>`.
pub fn nested_of(outer: CollectionKind, inner: CollectionKind, members: &[&[i64]]) -> Value {
    let inner_type = ty(inner, None);
    from_admitted(
        typed(outer, ValueType::collection(inner_type.clone()), None),
        members
            .iter()
            .map(|member| {
                from_admitted(inner_type.clone(), member.iter().map(|n| int(*n)).collect())
            })
            .collect(),
    )
}

/// The type of `kind<kind<Integer>>`.
pub fn nested_type(outer: CollectionKind, inner: CollectionKind) -> ValueType {
    ValueType::collection(typed(outer, ValueType::collection(ty(inner, None)), None))
}

/// A `Map<Int[0, 9], Int[0, 9]>` value over `entries` (key, value).
pub fn map_of(entries: &[(i64, i64)]) -> Value {
    let key = super::term::int_type(0, 9);
    let map_type = MapType::new(key.clone(), key, None).expect("a scalar key type");
    from_admitted_map(
        map_type,
        entries.iter().map(|(k, v)| (int(*k), int(*v))).collect(),
    )
    .expect("distinct keys")
}

/// The type of [`map_of`].
pub fn map_value_type() -> ValueType {
    let key = super::term::int_type(0, 9);
    ValueType::Map(
        MapType::new(key.clone(), key, None)
            .expect("a scalar key type")
            .into(),
    )
}

/// `kind[elements..]` over `Integer`.
pub fn literal(
    body: &mut Body,
    kind: CollectionKind,
    bound: Option<(u64, u64)>,
    elements: Vec<NodeId>,
) -> NodeId {
    let collection_type = ty(kind, bound);
    body.add(
        NodeKind::Collection {
            collection_type: collection_type.clone(),
            elements,
        },
        ValueType::collection(collection_type),
    )
}

/// `size(collection)`.
pub fn size(body: &mut Body, collection: NodeId) -> NodeId {
    body.add(NodeKind::Size(collection), ValueType::Integer)
}

/// `contains(collection, probe)`.
pub fn contains(body: &mut Body, collection: NodeId, probe: NodeId) -> NodeId {
    body.add(NodeKind::Contains(collection, probe), ValueType::Boolean)
}

/// `dropFirst(collection)`.
pub fn drop_first(body: &mut Body, collection: NodeId, result: ValueType) -> NodeId {
    body.add(NodeKind::DropFirst(collection), result)
}

/// `removeOne(collection, probe)`.
pub fn remove_one(body: &mut Body, collection: NodeId, probe: NodeId, result: ValueType) -> NodeId {
    body.add(NodeKind::RemoveOne(collection, probe), result)
}

/// A one-binder query `visit(x in source: predicate)` with binder `slot`.
pub fn query(
    body: &mut Body,
    visit: Visit,
    slot: usize,
    source: NodeId,
    predicate: NodeId,
    result: ValueType,
) -> NodeId {
    body.add(
        NodeKind::Query {
            visit,
            slot,
            name: format!("x{slot}"),
            source,
            body: predicate,
        },
        result,
    )
}

/// `fold(acc, x in source: step, identity: i)` (or `reduce` without one).
pub fn fold(
    body: &mut Body,
    accumulator: usize,
    binder: usize,
    source: NodeId,
    step: NodeId,
    identity: Option<NodeId>,
) -> NodeId {
    body.add(
        NodeKind::Fold {
            accumulator,
            binder,
            accumulator_name: format!("acc{accumulator}"),
            binder_name: format!("x{binder}"),
            source,
            step,
            identity,
        },
        ValueType::Integer,
    )
}

/// `flatten(collection)`.
pub fn flatten(body: &mut Body, collection: NodeId, result: ValueType) -> NodeId {
    body.add(NodeKind::Flatten(collection), result)
}

/// The elements of the completed collection an evaluation holds, as integers.
pub fn collection_result(evaluation: &Evaluation) -> Option<(CollectionKind, Vec<Integer>)> {
    let FamilyOutcome::Evaluated(Outcome::Completed(Value::Collection(collection))) =
        &evaluation.outcome
    else {
        return None;
    };
    let elements = collection
        .elements()
        .iter()
        .map(|element| match element {
            Value::Integer(n) => Some(n.clone()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((collection.collection_type().kind(), elements))
}

/// The integers `[n..]`.
pub fn integers(values: &[i64]) -> Vec<Integer> {
    values.iter().map(|n| Integer::from(*n)).collect()
}

/// The occurrence index of an unavailable-observation stop (code
/// `unavailable_observation`, cause `missing-required-valuation`).
pub fn unavailable_index(evaluation: &Evaluation) -> Option<usize> {
    let FamilyOutcome::FamilyEvaluated(FamilyResult::Incomplete(cause)) = &evaluation.outcome
    else {
        return None;
    };
    (cause.catalog_code()
        == CatalogCode::new("unavailable_observation", "missing-required-valuation"))
    .then(|| cause.occurrence_index())
    .flatten()
}

/// The `work_units` the meter consumed.
pub fn work(meter: &Meter) -> u64 {
    meter.consumed(LimitKind::WorkUnits)
}

/// The `result_units` the meter consumed.
pub fn results(meter: &Meter) -> u64 {
    meter.consumed(LimitKind::ResultUnits)
}

/// The admitted charges of `meter` as `(point, value_occurrences)` pairs.
pub fn sized(meter: &Meter) -> Vec<(ChargePoint, Option<u64>)> {
    meter
        .admitted_charges()
        .iter()
        .map(|charge| (charge.point, charge.value_occurrences))
        .collect()
}

/// A literal sequence node holding unavailable occurrences. Argument admission
/// refuses a supplied unavailable occurrence, so a body reaches one only
/// through a literal.
pub fn unavailable_literal(body: &mut Body, elements: &[Option<i64>]) -> NodeId {
    body.literal(
        sequence_with_unavailable(elements),
        value_type(CollectionKind::Sequence),
    )
}
