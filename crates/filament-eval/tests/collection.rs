// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native shared-kernel collection removal controls (FR-003).

mod support;

use filament_eval::collection::{
    drop_first, drop_first_with_bounds, remove_one, remove_one_admitted, remove_one_with_bounds,
    CollectionFailure, RemovalOutcome,
};
use filament_exact::{
    form_collection, form_grouped, Bounds, Cancel, CancelCause, CardinalityBound, CollectionKind,
    CollectionType, CollectionValue, FloatType, IeeeValue, IeeeWidth, IllTyped, IllTypedCause,
    NodeKey, Outcome, PathSegment, Stop, Value, ValueType,
};
use filament_semantic_value::declaration::{
    CompositeDeclaration, CompositeShape, TypeEnvironment, TypeEnvironmentLimits,
};
use ix_trace_rs::trace;
use support::{bounds, bounds_with, exec, workspace};

fn source(kind: CollectionKind, bound: Option<CardinalityBound>, values: &[bool]) -> Value {
    form_collection(
        &CollectionType::new(kind, ValueType::Boolean, bound),
        values.iter().copied().map(Value::Boolean).collect(),
        &bounds(),
        &workspace(),
    )
    .completed()
    .expect("source formation")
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
    match result.expect("removal admits") {
        RemovalOutcome::Kernel(outcome) => completed(Ok(outcome)),
        other => panic!("removal completes, got {other:?}"),
    }
}

/// Bounds whose cancellation handle is already tripped.
fn tripped_bounds() -> Bounds {
    let cancel = Cancel::new();
    cancel.cancel(CancelCause::Requested);
    bounds_with(cancel)
}

fn is_cancelled(outcome: &Outcome<Value>) -> bool {
    matches!(
        outcome,
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Requested
        })
    )
}

#[trace("FR-003-AC-2", "FR-003-AC-6")]
#[test]
fn drop_keeps_survivor_order_and_the_formed_kind() {
    let b = bounds();
    let run = exec(&b);
    for (kind, expected) in [
        (CollectionKind::Sequence, vec![false, true]),
        (CollectionKind::OrderedSet, vec![false]),
    ] {
        let input = source(kind, None, &[true, false, true]);
        let result = completed(drop_first(collection(&input), &run));
        assert_eq!(bits(&result), expected);
        assert_eq!(collection(&result).collection_type().kind(), kind);
        let target = CollectionType::new(kind, ValueType::Boolean, None);
        let formed = form_grouped(
            &target,
            expected.iter().copied().map(Value::Boolean).collect(),
            &b,
            &workspace(),
        )
        .completed()
        .expect("the same survivors form directly");
        assert_eq!(bits(&formed), bits(&result));
        let empty = source(kind, Some(CardinalityBound::at_most(0)), &[]);
        assert!(bits(&completed(drop_first(collection(&empty), &run))).is_empty());
    }
    for kind in [CollectionKind::Set, CollectionKind::Bag] {
        let input = source(kind, None, &[true, false]);
        assert_eq!(
            drop_first(collection(&input), &run).unwrap_err(),
            CollectionFailure::IllTyped(IllTyped {
                cause: IllTypedCause::OperatorIneligible
            })
        );
    }
}

#[trace("FR-003-AC-3")]
#[test]
fn remove_drops_only_one_match_and_preserves_misses_and_empty_inputs() {
    let environment = TypeEnvironment::default();
    let b = bounds();
    let run = exec(&b);
    for (kind, expected) in [
        (CollectionKind::Sequence, vec![false, true]),
        (CollectionKind::OrderedSet, vec![false]),
        (CollectionKind::Set, vec![false]),
        (CollectionKind::Bag, vec![false, true]),
    ] {
        let input = source(kind, None, &[true, false, true]);
        let result = completed_removal(remove_one(
            collection(&input),
            &Value::Boolean(true),
            &environment,
            &run,
        ));
        assert_eq!(bits(&result), expected, "{kind:?}");
        assert_eq!(collection(&result).collection_type().kind(), kind);
        for values in [&[true, true][..], &[][..]] {
            let input = source(kind, None, values);
            let result = completed_removal(remove_one(
                collection(&input),
                &Value::Boolean(false),
                &environment,
                &run,
            ));
            assert_eq!(bits(&result), bits(&input), "miss for {kind:?}");
        }
    }
}

#[trace("FR-003-AC-4")]
#[test]
fn result_bounds_follow_the_operation_and_preserve_unboundedness() {
    let b = bounds();
    let run = exec(&b);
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
            let result = completed_removal(remove_one(
                collection(&input),
                &Value::Boolean(true),
                &TypeEnvironment::default(),
                &run,
            ));
            let actual = collection(&result).collection_type();
            assert_eq!(actual.kind(), kind);
            assert_eq!(actual.element(), &ValueType::Boolean);
            assert_eq!(
                actual.bound(),
                bound.map(
                    |b| CardinalityBound::new(b.minimum().saturating_sub(1), b.maximum()).unwrap()
                )
            );
            if matches!(kind, CollectionKind::Sequence | CollectionKind::OrderedSet) {
                let result = completed(drop_first(collection(&input), &run));
                assert_eq!(
                    collection(&result).collection_type().bound(),
                    bound.map(|b| CardinalityBound::new(
                        b.minimum().saturating_sub(1),
                        b.maximum().saturating_sub(1)
                    )
                    .unwrap())
                );
            }
        }
    }
}

#[trace("FR-003-AC-5")]
#[test]
fn a_wrong_probe_type_refuses_before_scan_or_formation() {
    let input = source(CollectionKind::Sequence, None, &[true]);
    let b = bounds();
    let run = exec(&b);
    assert_eq!(
        remove_one(
            collection(&input),
            &Value::Integer(1_i64.into()),
            &TypeEnvironment::default(),
            &run
        )
        .unwrap_err(),
        CollectionFailure::IllTyped(IllTyped {
            cause: IllTypedCause::TypeMismatch
        })
    );
}

#[trace("FR-003-AC-5", "FR-003-AC-12")]
#[test]
fn removal_uses_schema_conformance_instead_of_exact_leaf_membership() {
    let (b, ws) = (bounds(), workspace());
    let key = |name: &str| {
        NodeKey::construct(
            "fixture".into(),
            vec![PathSegment::Text(name.into())],
            0,
            &b,
            &ws,
        )
        .unwrap()
    };
    let parent = key("parent");
    let child = key("child");
    let environment = TypeEnvironment::bounded(
        [
            CompositeDeclaration::new(parent.clone(), "Parent", CompositeShape::Record(vec![])),
            CompositeDeclaration::new(child.clone(), "Child", CompositeShape::Record(vec![]))
                .with_supertypes(vec![parent.clone()]),
        ],
        [],
        TypeEnvironmentLimits::default(),
        &b,
        &ws,
    )
    .expect("the subtype registry admits");
    let record = || {
        environment
            .record(child.clone(), vec![], &b, &ws)
            .expect("the child record admits")
    };
    let value = record();
    let element_type = ValueType::Composite(parent);
    assert_eq!(
        element_type.admits(&value, &b, &ws),
        Ok(false),
        "exact membership is insufficient"
    );
    assert_eq!(environment.admits(&element_type, &value, &b, &ws), Ok(true));
    let ty = CollectionType::new(CollectionKind::Sequence, element_type, None);
    let input = form_grouped(&ty, vec![record()], &b, &ws)
        .completed()
        .unwrap();
    let run = exec(&b);
    let result = completed_removal(remove_one(collection(&input), &value, &environment, &run));
    assert!(collection(&result).elements().is_empty());
    assert_eq!(collection(&result).collection_type(), &ty);
    assert!(remove_one(
        collection(&input),
        &value,
        &TypeEnvironment::default(),
        &run,
    )
    .is_err());
    let admitted = completed_removal(remove_one_admitted(
        collection(&input),
        &value,
        &b,
        run.builder(),
    ));
    assert!(collection(&admitted).elements().is_empty());
    assert_eq!(collection(&admitted).collection_type(), &ty);
}

#[trace("FR-003-AC-3", "FR-003-AC-6")]
#[test]
fn a_bag_miss_scans_the_distinct_members_then_forms_the_unchanged_bag() {
    let input = source(CollectionKind::Bag, None, &[true, true, true]);
    let b = bounds();
    let run = exec(&b);
    let result = completed_removal(remove_one(
        collection(&input),
        &Value::Boolean(false),
        &TypeEnvironment::default(),
        &run,
    ));
    assert_eq!(bits(&result), [true, true, true]);
    assert_eq!(
        collection(&result).collection_type().kind(),
        CollectionKind::Bag
    );
}

#[trace("FR-003-AC-3")]
#[test]
fn floating_membership_removes_the_matching_nan_payload_only() {
    let nan = |bits: u64| Value::Float(IeeeValue::binary64(bits));
    let ty = CollectionType::new(
        CollectionKind::Sequence,
        ValueType::Float(FloatType::exact(IeeeWidth::Binary64)),
        None,
    );
    let input = form_collection(
        &ty,
        vec![
            nan(0x7ff8_0000_0000_0001),
            nan(0x7ff8_0000_0000_0002),
            nan(0x7ff8_0000_0000_0001),
        ],
        &bounds(),
        &workspace(),
    )
    .completed()
    .unwrap();
    let b = bounds();
    let run = exec(&b);
    let result = completed_removal(remove_one(
        collection(&input),
        &nan(0x7ff8_0000_0000_0001),
        &TypeEnvironment::default(),
        &run,
    ));
    let payloads: Vec<_> = collection(&result)
        .elements()
        .iter()
        .map(|value| {
            let Value::Float(value) = value else {
                panic!("floating member")
            };
            value.bits()
        })
        .collect();
    assert_eq!(payloads, [0x7ff8_0000_0000_0002, 0x7ff8_0000_0000_0001]);
}

#[trace("FR-003-AC-7")]
#[test]
fn a_stopped_operation_exposes_no_partial_result() {
    let input = source(CollectionKind::Sequence, None, &[false, true]);
    let tripped = tripped_bounds();
    let run = exec(&tripped);
    let dropped = drop_first(collection(&input), &run).expect("drop admits");
    assert!(is_cancelled(&dropped), "{dropped:?}");
    let removed = remove_one(
        collection(&input),
        &Value::Boolean(true),
        &TypeEnvironment::default(),
        &run,
    )
    .expect("removal admits");
    let RemovalOutcome::Kernel(removed) = removed else {
        panic!("a cancelled removal is a kernel outcome");
    };
    assert!(is_cancelled(&removed), "{removed:?}");
}

fn observed_sequence(values: Vec<Value>) -> Value {
    form_collection(
        &CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None),
        values,
        &bounds(),
        &workspace(),
    )
    .completed()
    .expect("observed sequence forms")
}

fn integer(n: i64) -> Value {
    Value::Integer(n.into())
}

#[trace("FR-003-AC-11", "FR-003-AC-12")]
#[test]
fn borrowed_collection_removal_preserves_the_exec_outcomes() {
    use filament_semantic_value::incomplete::IncompleteCoded;

    let b = bounds();
    let run = exec(&b);
    let input = source(CollectionKind::Sequence, None, &[true, false, true]);
    let input = collection(&input);
    let environment = TypeEnvironment::default();
    let probe = Value::Boolean(true);
    for outcome in [
        drop_first(input, &run),
        drop_first_with_bounds(input, &b, run.builder()),
    ] {
        assert_eq!(bits(&completed(outcome)), [false, true]);
    }
    for outcome in [
        remove_one(input, &probe, &environment, &run),
        remove_one_with_bounds(input, &probe, &environment, &b, run.builder()),
        remove_one_admitted(input, &probe, &b, run.builder()),
    ] {
        assert_eq!(bits(&completed_removal(outcome)), [false, true]);
    }

    let observed = observed_sequence(vec![integer(1), Value::unavailable_sequence_occurrence()]);
    let observed = collection(&observed);
    let probe = integer(2);
    let RemovalOutcome::Incomplete(exec_cause) =
        remove_one(observed, &probe, &environment, &run).unwrap()
    else {
        panic!("the missing valuation remains incomplete");
    };
    let RemovalOutcome::Incomplete(borrowed_cause) =
        remove_one_with_bounds(observed, &probe, &environment, &b, run.builder()).unwrap()
    else {
        panic!("the borrowed entry retains the missing valuation");
    };
    assert_eq!(exec_cause.index(), borrowed_cause.index());
    assert_eq!(exec_cause.catalog_code(), borrowed_cause.catalog_code());
    let RemovalOutcome::Incomplete(admitted_cause) =
        remove_one_admitted(observed, &probe, &b, run.builder()).unwrap()
    else {
        panic!("the admitted entry retains the missing valuation");
    };
    assert_eq!(exec_cause.index(), admitted_cause.index());
    assert_eq!(exec_cause.catalog_code(), admitted_cause.catalog_code());

    let tripped = tripped_bounds();
    let stopped = exec(&tripped);
    for outcome in [
        drop_first(observed, &stopped).map(RemovalOutcome::Kernel),
        drop_first_with_bounds(observed, &tripped, stopped.builder()).map(RemovalOutcome::Kernel),
        remove_one(observed, &probe, &environment, &stopped),
        remove_one_with_bounds(observed, &probe, &environment, &tripped, stopped.builder()),
        remove_one_admitted(observed, &probe, &tripped, stopped.builder()),
    ] {
        let RemovalOutcome::Kernel(outcome) = outcome.unwrap() else {
            panic!("cancellation precedes the unavailable value");
        };
        assert!(is_cancelled(&outcome), "{outcome:?}");
    }
}

#[trace("FR-003-AC-8", "FR-003-AC-10")]
#[test]
fn removal_preserves_the_unavailable_index_and_a_stop_precedes_it() {
    use filament_semantic_value::catalog::CatalogCode;
    use filament_semantic_value::incomplete::IncompleteCoded;
    for (values, expected_index, probe) in [
        (
            vec![Value::unavailable_sequence_occurrence(), integer(1)],
            0,
            1_i64,
        ),
        (
            vec![integer(1), Value::unavailable_sequence_occurrence()],
            1,
            2_i64,
        ),
    ] {
        let input = observed_sequence(values);
        let b = bounds();
        let run = exec(&b);
        let RemovalOutcome::Incomplete(cause) = remove_one(
            collection(&input),
            &integer(probe),
            &TypeEnvironment::default(),
            &run,
        )
        .expect("operation admits") else {
            panic!("required valuation remains unavailable");
        };
        assert_eq!(cause.index(), expected_index);
        assert_eq!(
            cause.catalog_code(),
            CatalogCode::new("unavailable_observation", "missing-required-valuation")
        );

        // A real stop precedes the unavailable occurrence.
        let tripped = tripped_bounds();
        let stopped = exec(&tripped);
        let RemovalOutcome::Kernel(outcome) = remove_one(
            collection(&input),
            &integer(probe),
            &TypeEnvironment::default(),
            &stopped,
        )
        .expect("typed kernel outcome") else {
            panic!("a real stop precedes the unavailable occurrence");
        };
        assert!(is_cancelled(&outcome), "{outcome:?}");
    }
}

#[trace("FR-003-AC-9", "FR-003-AC-10")]
#[test]
fn removal_and_drop_preserve_unread_unavailable_survivors() {
    for leading_unavailable in [false, true] {
        let values = if leading_unavailable {
            vec![Value::unavailable_sequence_occurrence(), integer(1)]
        } else {
            vec![integer(1), Value::unavailable_sequence_occurrence()]
        };
        let input = observed_sequence(values);
        let b = bounds();
        let run = exec(&b);
        let result = completed_removal(if leading_unavailable {
            drop_first(collection(&input), &run).map(RemovalOutcome::Kernel)
        } else {
            remove_one(
                collection(&input),
                &integer(1),
                &TypeEnvironment::default(),
                &run,
            )
        });
        let survivors = collection(&result).elements();
        assert_eq!(survivors.len(), 1);
        assert!(if leading_unavailable {
            matches!(&survivors[0], Value::Integer(value) if value == &1_i64.into())
        } else {
            matches!(&survivors[0], Value::UnavailableSequenceOccurrence)
        });

        // A stop during formation exposes no partial result.
        let tripped = tripped_bounds();
        let stopped = exec(&tripped);
        let outcome = if leading_unavailable {
            drop_first(collection(&input), &stopped).expect("typed kernel outcome")
        } else {
            match remove_one(
                collection(&input),
                &integer(1),
                &TypeEnvironment::default(),
                &stopped,
            )
            .expect("typed kernel outcome")
            {
                RemovalOutcome::Kernel(outcome) => outcome,
                other => panic!("a stop cannot expose a partial result, got {other:?}"),
            }
        };
        assert!(is_cancelled(&outcome), "{outcome:?}");

        if !leading_unavailable {
            let dropped = completed(drop_first(collection(&input), &run));
            assert!(matches!(
                collection(&dropped).elements(),
                [Value::UnavailableSequenceOccurrence]
            ));
        }
    }
}
