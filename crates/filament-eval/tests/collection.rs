// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cursor-backed collection removal controls (FR-003).

use filament_eval::accounting::{route_event, Account};
use filament_eval::collection::{drop_first, remove_one, CollectionFailure, RemovalOutcome};
use filament_exact::accounting_v2::{Cursor, EventKind};
use filament_exact::{
    form_collection_v2, CardinalityBound, CollectionKind, CollectionType, CollectionValue,
    IllTyped, IllTypedCause, Integer, Location, Origin, Outcome, PathSegment, ScalarLimits, Value,
    ValueType,
};
use filament_semantic_value::declaration::{CompositeDeclaration, CompositeShape, TypeEnvironment};
use ix_trace_rs::trace;

fn account() -> Account {
    let limit = u64::MAX / 2;
    Account::new(
        ScalarLimits {
            integer_bits: limit,
            decimal_digits: limit,
            scale_expansion: limit,
            text_input_bytes: limit,
            text_scalars: limit,
            normalized_scalars: limit,
            unit_edges: limit,
            value_occurrences: limit,
            work_units: 10_000,
            result_units: limit,
            projection_bytes: 0,
        },
        route_event(EventKind::Span, 1, 0),
    )
    .expect("the test accounting stream is valid")
}

fn location() -> Location {
    Location::new(
        filament_exact::NodeKey::new(
            "collection-test",
            vec![PathSegment::Text("fixture".into())],
            1,
        )
        .expect("the test location key is valid"),
        Origin::new("expression".into(), 0),
    )
}

fn pending(ordinal: u64) -> filament_exact::accounting_v2::EventDescriptor {
    route_event(EventKind::Span, 1, ordinal)
}

fn with_cursor<R>(run: impl FnOnce(&mut Cursor<'_>) -> R) -> R {
    let mut account = account();
    let mut cursor = account.cursor();
    run(&mut cursor)
}

fn source(kind: CollectionKind, bound: Option<CardinalityBound>, values: &[bool]) -> Value {
    let collection_type = CollectionType::new(kind, ValueType::Boolean, bound);
    with_cursor(|cursor| {
        form_collection_v2(
            &collection_type,
            values.iter().copied().map(Value::Boolean).collect(),
            cursor,
            &location(),
            pending,
        )
        .expect("typed source")
        .completed()
        .expect("source formation")
    })
}

fn collection(value: &Value) -> &CollectionValue {
    let Value::Collection(value) = value else {
        panic!("collection result")
    };
    value
}

fn bits(value: &Value) -> Vec<bool> {
    collection(value)
        .elements()
        .iter()
        .map(|value| {
            let Value::Boolean(value) = value else {
                panic!("Boolean element")
            };
            *value
        })
        .collect()
}

fn completed(result: Result<Outcome<Value>, CollectionFailure>) -> Value {
    match result.expect("operation admits") {
        Outcome::Completed(value) => value,
        other => panic!("operation completes, got {other:?}"),
    }
}

fn completed_removal(result: Result<RemovalOutcome, CollectionFailure>) -> Value {
    match result.expect("removal completes") {
        RemovalOutcome::Kernel(Outcome::Completed(value)) => value,
        other => panic!("removal completes, got {other:?}"),
    }
}

#[trace("FR-003-AC-2", "FR-003-AC-6")]
#[test]
fn drop_keeps_survivor_order_kind_and_bounds() {
    for (kind, expected) in [
        (CollectionKind::Sequence, vec![false, true]),
        (CollectionKind::OrderedSet, vec![false]),
    ] {
        let input = source(kind, None, &[true, false, true]);
        let result =
            with_cursor(|cursor| drop_first(collection(&input), cursor, &location(), pending));
        let result = completed(result);
        assert_eq!(bits(&result), expected);
        assert_eq!(collection(&result).collection_type().kind(), kind);
        let empty = source(kind, Some(CardinalityBound::at_most(0)), &[]);
        let result =
            with_cursor(|cursor| drop_first(collection(&empty), cursor, &location(), pending));
        assert!(bits(&completed(result)).is_empty());
    }
    for kind in [CollectionKind::Set, CollectionKind::Bag] {
        let input = source(kind, None, &[true, false]);
        let result =
            with_cursor(|cursor| drop_first(collection(&input), cursor, &location(), pending));
        assert_eq!(
            result.unwrap_err(),
            CollectionFailure::IllTyped(IllTyped {
                cause: IllTypedCause::OperatorIneligible
            })
        );
    }
}

#[trace("FR-003-AC-3", "FR-003-AC-4")]
#[test]
fn remove_drops_one_match_and_preserves_misses_for_each_collection_kind() {
    let environment = TypeEnvironment::default();
    for (kind, expected) in [
        (CollectionKind::Sequence, vec![false, true]),
        (CollectionKind::OrderedSet, vec![false]),
        (CollectionKind::Set, vec![false]),
        (CollectionKind::Bag, vec![false, true]),
    ] {
        let input = source(kind, None, &[true, false, true]);
        let result = with_cursor(|cursor| {
            remove_one(
                collection(&input),
                &Value::Boolean(true),
                &environment,
                cursor,
                &location(),
                pending,
            )
        });
        let result = completed_removal(result);
        assert_eq!(bits(&result), expected, "{kind:?}");
        assert_eq!(collection(&result).collection_type().kind(), kind);
        let empty = source(kind, None, &[]);
        let result = with_cursor(|cursor| {
            remove_one(
                collection(&empty),
                &Value::Boolean(false),
                &environment,
                cursor,
                &location(),
                pending,
            )
        });
        assert_eq!(bits(&completed_removal(result)), bits(&empty));
    }
}

#[trace("FR-003-AC-4")]
#[test]
fn removal_bounds_follow_the_operation_and_preserve_unboundedness() {
    for kind in CollectionKind::ALL {
        for (bound, values) in [
            (None, &[true, false][..]),
            (
                Some(CardinalityBound::new(2, 3).unwrap()),
                &[true, false][..],
            ),
            (Some(CardinalityBound::at_most(0)), &[][..]),
            (Some(CardinalityBound::at_most(u64::MAX)), &[][..]),
        ] {
            let input = source(kind, bound, values);
            let result = with_cursor(|cursor| {
                remove_one(
                    collection(&input),
                    &Value::Boolean(true),
                    &TypeEnvironment::default(),
                    cursor,
                    &location(),
                    pending,
                )
            });
            let result = completed_removal(result);
            let actual = collection(&result).collection_type();
            assert_eq!(actual.kind(), kind);
            assert_eq!(actual.element(), &ValueType::Boolean);
            assert_eq!(
                actual.bound(),
                bound.map(|b| {
                    CardinalityBound::new(b.minimum().saturating_sub(1), b.maximum()).unwrap()
                })
            );
            if matches!(kind, CollectionKind::Sequence | CollectionKind::OrderedSet) {
                let result = with_cursor(|cursor| {
                    drop_first(collection(&input), cursor, &location(), pending)
                });
                assert_eq!(
                    collection(&completed(result)).collection_type().bound(),
                    bound.map(|b| {
                        CardinalityBound::new(
                            b.minimum().saturating_sub(1),
                            b.maximum().saturating_sub(1),
                        )
                        .unwrap()
                    })
                );
            }
        }
    }
}

#[trace("FR-003-AC-5")]
#[test]
fn wrong_probe_type_refuses_before_scan_or_formation() {
    let input = source(CollectionKind::Sequence, None, &[true]);
    let result = with_cursor(|cursor| {
        remove_one(
            collection(&input),
            &Value::Integer(Integer::from(1_i64)),
            &TypeEnvironment::default(),
            cursor,
            &location(),
            pending,
        )
    });
    assert_eq!(
        result.unwrap_err(),
        CollectionFailure::IllTyped(IllTyped {
            cause: IllTypedCause::TypeMismatch
        })
    );
}

#[trace("FR-003-AC-5")]
#[test]
fn removal_uses_schema_conformance_instead_of_leaf_membership() {
    let key = |name: &str| {
        filament_exact::NodeKey::new("fixture", vec![PathSegment::Text(name.into())], 0).unwrap()
    };
    let parent = key("parent");
    let child = key("child");
    let environment = TypeEnvironment::new(
        [
            CompositeDeclaration::new(parent.clone(), "Parent", CompositeShape::Record(vec![])),
            CompositeDeclaration::new(child.clone(), "Child", CompositeShape::Record(vec![]))
                .with_supertypes(vec![parent.clone()]),
        ],
        [],
    )
    .expect("the subtype registry admits");
    let value = environment
        .record(child, vec![])
        .expect("the child record admits");
    let input = with_cursor(|cursor| {
        form_collection_v2(
            &CollectionType::new(CollectionKind::Sequence, ValueType::Composite(parent), None),
            vec![value.clone()],
            cursor,
            &location(),
            pending,
        )
        .expect("the admitted subtype forms")
        .completed()
        .expect("formation completes")
    });
    let result = with_cursor(|cursor| {
        remove_one(
            collection(&input),
            &value,
            &environment,
            cursor,
            &location(),
            pending,
        )
    });
    assert!(collection(&completed_removal(result)).elements().is_empty());
}

#[trace("FR-003-AC-8", "FR-003-AC-10")]
#[test]
fn unavailable_occurrence_keeps_its_index_and_is_not_compared() {
    let input = with_cursor(|cursor| {
        form_collection_v2(
            &CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None),
            vec![
                Value::Integer(Integer::from(1_i64)),
                Value::unavailable_sequence_occurrence(),
            ],
            cursor,
            &location(),
            pending,
        )
        .expect("the observed sequence admits")
        .completed()
        .expect("formation completes")
    });
    let result = with_cursor(|cursor| {
        remove_one(
            collection(&input),
            &Value::Integer(Integer::from(2_i64)),
            &TypeEnvironment::default(),
            cursor,
            &location(),
            pending,
        )
    });
    match result.expect("unavailable observation is an evaluation outcome") {
        RemovalOutcome::Incomplete(cause) => assert_eq!(cause.index(), 1),
        other => panic!("expected unavailable occurrence, got {other:?}"),
    }
}
