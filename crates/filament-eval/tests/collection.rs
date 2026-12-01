// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native shared-kernel collection removal controls (FR-003).

mod support;

use filament_eval::collection::{drop_first, remove_one, CollectionFailure, RemovalOutcome};
use filament_exact::{
    form_collection, form_grouped, member_equal, CardinalityBound, ChargePoint, CollectionKind,
    CollectionType, CollectionValue, FloatType, IeeeValue, IeeeWidth, IllTyped, IllTypedCause,
    InjectedDenial, Meter, Outcome, Value, ValueType,
};
use filament_semantic_value::declaration::{CompositeDeclaration, CompositeShape, TypeEnvironment};
use ix_trace_rs::trace;

fn source(kind: CollectionKind, bound: Option<CardinalityBound>, values: &[bool]) -> Value {
    form_collection(
        &CollectionType::new(kind, ValueType::Boolean, bound),
        values.iter().copied().map(Value::Boolean).collect(),
        &mut support::meter(10_000),
    )
    .expect("typed source")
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

#[trace("FR-003-AC-2", "FR-003-AC-6")]
#[test]
fn drop_keeps_survivor_order_and_charges_formation_only() {
    for (kind, expected) in [
        (CollectionKind::Sequence, vec![false, true]),
        (CollectionKind::OrderedSet, vec![false]),
    ] {
        let input = source(kind, None, &[true, false, true]);
        let mut meter = support::meter(10_000);
        let result = completed(drop_first(collection(&input), &mut meter));
        assert_eq!(bits(&result), expected);
        assert_eq!(collection(&result).collection_type().kind(), kind);
        assert_eq!(
            meter
                .admitted_charges()
                .iter()
                .map(|c| c.point)
                .collect::<Vec<_>>(),
            [
                ChargePoint::CollectionBound,
                ChargePoint::CollectionResultRetain
            ]
        );
        let mut expected_meter = support::meter(10_000);
        let target = CollectionType::new(kind, ValueType::Boolean, None);
        assert!(matches!(
            form_grouped(
                &target,
                expected.iter().copied().map(Value::Boolean).collect(),
                &mut expected_meter
            ),
            Outcome::Completed(_)
        ));
        assert_eq!(meter.admitted_charges(), expected_meter.admitted_charges());
        assert_eq!(
            meter.consumed(filament_exact::LimitKind::ResultUnits),
            expected_meter.consumed(filament_exact::LimitKind::ResultUnits)
        );
        let empty = source(kind, Some(CardinalityBound::at_most(0)), &[]);
        assert!(bits(&completed(drop_first(
            collection(&empty),
            &mut support::meter(10_000)
        )))
        .is_empty());
    }
    for kind in [CollectionKind::Set, CollectionKind::Bag] {
        let input = source(kind, None, &[true, false]);
        let mut meter = support::meter(10_000);
        assert_eq!(
            drop_first(collection(&input), &mut meter).unwrap_err(),
            CollectionFailure::IllTyped(IllTyped {
                cause: IllTypedCause::OperatorIneligible
            })
        );
        assert!(meter.admitted_charges().is_empty());
    }
}

#[trace("FR-003-AC-3")]
#[test]
fn remove_drops_only_one_match_and_preserves_misses_and_empty_inputs() {
    let environment = TypeEnvironment::default();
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
            &mut support::meter(10_000),
        ));
        assert_eq!(bits(&result), expected, "{kind:?}");
        assert_eq!(collection(&result).collection_type().kind(), kind);
        for values in [&[true, true][..], &[][..]] {
            let input = source(kind, None, values);
            let result = completed_removal(remove_one(
                collection(&input),
                &Value::Boolean(false),
                &environment,
                &mut support::meter(10_000),
            ));
            assert_eq!(bits(&result), bits(&input), "miss for {kind:?}");
        }
    }
}

#[trace("FR-003-AC-4")]
#[test]
fn result_bounds_follow_the_operation_and_preserve_unboundedness() {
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
                &mut support::meter(10_000),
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
                let result = completed(drop_first(collection(&input), &mut support::meter(10_000)));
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
    let mut meter = support::meter(10_000);
    assert_eq!(
        remove_one(
            collection(&input),
            &Value::Integer(1_i64.into()),
            &TypeEnvironment::default(),
            &mut meter
        )
        .unwrap_err(),
        CollectionFailure::IllTyped(IllTyped {
            cause: IllTypedCause::TypeMismatch
        })
    );
    assert!(meter.admitted_charges().is_empty());
}

#[trace("FR-003-AC-5")]
#[test]
fn removal_uses_schema_conformance_instead_of_exact_leaf_membership() {
    let key = |name: &str| {
        filament_exact::NodeKey::new(
            "fixture",
            vec![filament_exact::PathSegment::Text(name.into())],
            0,
        )
        .unwrap()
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
    let element_type = ValueType::Composite(parent);
    assert!(
        !element_type.admits(&value),
        "exact membership is insufficient"
    );
    assert_eq!(environment.admits(&element_type, &value), Ok(true));
    let ty = CollectionType::new(CollectionKind::Sequence, element_type, None);
    let input = form_grouped(&ty, vec![value.clone()], &mut support::meter(10_000))
        .completed()
        .unwrap();
    let result = completed_removal(remove_one(
        collection(&input),
        &value,
        &environment,
        &mut support::meter(10_000),
    ));
    assert!(collection(&result).elements().is_empty());
    assert_eq!(collection(&result).collection_type(), &ty);
}

#[trace("FR-003-AC-3", "FR-003-AC-6")]
#[test]
fn a_bag_miss_scans_one_distinct_member_then_forms_without_recomparison() {
    let input = source(CollectionKind::Bag, None, &[true, true, true]);
    let mut meter = support::meter(10_000);
    let result = completed_removal(remove_one(
        collection(&input),
        &Value::Boolean(false),
        &TypeEnvironment::default(),
        &mut meter,
    ));
    assert_eq!(bits(&result), [true, true, true]);
    assert_eq!(
        meter
            .admitted_charges()
            .iter()
            .map(|c| c.point)
            .collect::<Vec<_>>(),
        [
            ChargePoint::CollectionMemberWalk,
            ChargePoint::CollectionMemberTest,
            ChargePoint::CollectionBound,
            ChargePoint::CollectionResultRetain,
        ]
    );
    let mut expected = support::meter(10_000);
    assert_eq!(
        member_equal(&Value::Boolean(false), &Value::Boolean(true), &mut expected),
        Outcome::Completed(false)
    );
    let target = CollectionType::new(CollectionKind::Bag, ValueType::Boolean, None);
    assert!(matches!(
        form_grouped(&target, vec![Value::Boolean(true); 3], &mut expected),
        Outcome::Completed(_)
    ));
    assert_eq!(meter.admitted_charges(), expected.admitted_charges());
    assert_eq!(
        meter.consumed(filament_exact::LimitKind::WorkUnits),
        expected.consumed(filament_exact::LimitKind::WorkUnits)
    );
    assert_eq!(
        meter.consumed(filament_exact::LimitKind::ResultUnits),
        expected.consumed(filament_exact::LimitKind::ResultUnits)
    );
}

#[trace("FR-003-AC-3")]
#[test]
fn floating_membership_removes_the_matching_nan_payload_only() {
    let first = Value::Float(IeeeValue::binary64(0x7ff8_0000_0000_0001));
    let second = Value::Float(IeeeValue::binary64(0x7ff8_0000_0000_0002));
    let ty = CollectionType::new(
        CollectionKind::Sequence,
        ValueType::Float(FloatType::exact(IeeeWidth::Binary64)),
        None,
    );
    let input = form_collection(
        &ty,
        vec![first.clone(), second.clone(), first.clone()],
        &mut support::meter(10_000),
    )
    .unwrap()
    .completed()
    .unwrap();
    let result = completed_removal(remove_one(
        collection(&input),
        &first,
        &TypeEnvironment::default(),
        &mut support::meter(10_000),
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
fn every_denied_charge_keeps_the_prefix_and_exposes_no_partial_result() {
    let input = source(CollectionKind::Sequence, None, &[false, true]);
    for drop in [true, false] {
        let run = |meter: &mut Meter| {
            if drop {
                drop_first(collection(&input), meter).map(RemovalOutcome::Kernel)
            } else {
                remove_one(
                    collection(&input),
                    &Value::Boolean(true),
                    &TypeEnvironment::default(),
                    meter,
                )
            }
        };
        let mut complete = support::meter(10_000);
        completed_removal(run(&mut complete));
        let charges = complete.admitted_charges();
        for (index, charge) in charges.iter().enumerate() {
            let occurrence = charges[..=index]
                .iter()
                .filter(|c| c.point == charge.point)
                .count();
            let mut meter = support::meter(10_000).with_injected_denial(InjectedDenial {
                point: charge.point,
                occurrence: u64::try_from(occurrence).unwrap().try_into().unwrap(),
            });
            let RemovalOutcome::Kernel(Outcome::Incomplete(stopped)) = run(&mut meter).unwrap()
            else {
                panic!("denied operation completed");
            };
            assert_eq!(stopped.charge_point, charge.point);
            assert_eq!(meter.admitted_charges(), &charges[..index]);
        }
    }
}

fn observed_sequence(values: Vec<Value>) -> Value {
    form_collection(
        &CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None),
        values,
        &mut support::meter(10_000),
    )
    .expect("observed sequence admits")
    .completed()
    .expect("observed sequence forms")
}

#[trace("FR-003-AC-8", "FR-003-AC-10")]
#[test]
fn removal_preserves_the_unavailable_index_and_only_the_paid_comparison_prefix() {
    use filament_semantic_value::catalog::CatalogCode;
    use filament_semantic_value::incomplete::IncompleteCoded;
    for (values, expected_index, probe) in [
        (
            vec![
                Value::unavailable_sequence_occurrence(),
                Value::Integer(1_i64.into()),
            ],
            0,
            1_i64,
        ),
        (
            vec![
                Value::Integer(1_i64.into()),
                Value::unavailable_sequence_occurrence(),
            ],
            1,
            2_i64,
        ),
    ] {
        let input = observed_sequence(values);
        let run = |meter: &mut Meter| {
            remove_one(
                collection(&input),
                &Value::Integer(probe.into()),
                &TypeEnvironment::default(),
                meter,
            )
        };
        let mut meter = support::meter(10_000);
        let RemovalOutcome::Incomplete(cause) = run(&mut meter).expect("operation admits") else {
            panic!("required valuation remains unavailable");
        };
        assert_eq!(cause.index(), expected_index);
        assert_eq!(
            cause.catalog_code(),
            CatalogCode::new("unavailable_observation", "missing-required-valuation")
        );
        let mut expected = support::meter(10_000);
        if expected_index == 1 {
            assert_eq!(
                member_equal(
                    &Value::Integer(probe.into()),
                    &Value::Integer(1_i64.into()),
                    &mut expected
                ),
                Outcome::Completed(false)
            );
        }
        assert_eq!(meter.admitted_charges(), expected.admitted_charges());
        for (index, charge) in expected.admitted_charges().iter().enumerate() {
            let mut denied = support::meter(10_000).with_injected_denial(InjectedDenial {
                point: charge.point,
                occurrence: 1_u64.try_into().unwrap(),
            });
            let RemovalOutcome::Kernel(Outcome::Incomplete(record)) =
                run(&mut denied).expect("typed kernel outcome")
            else {
                panic!("real denial precedes the unavailable occurrence");
            };
            assert_eq!(record.charge_point, charge.point);
            assert_eq!(
                denied.admitted_charges(),
                &expected.admitted_charges()[..index]
            );
        }
    }
}

#[trace("FR-003-AC-9", "FR-003-AC-10")]
#[test]
fn removal_and_drop_preserve_unread_unavailable_survivors_and_formation_charges() {
    for leading_unavailable in [false, true] {
        let values = if leading_unavailable {
            vec![
                Value::unavailable_sequence_occurrence(),
                Value::Integer(1_i64.into()),
            ]
        } else {
            vec![
                Value::Integer(1_i64.into()),
                Value::unavailable_sequence_occurrence(),
            ]
        };
        let input = observed_sequence(values);
        let run = |meter: &mut Meter| {
            if leading_unavailable {
                drop_first(collection(&input), meter).map(RemovalOutcome::Kernel)
            } else {
                remove_one(
                    collection(&input),
                    &Value::Integer(1_i64.into()),
                    &TypeEnvironment::default(),
                    meter,
                )
            }
        };
        let mut meter = support::meter(10_000);
        let result = completed_removal(run(&mut meter));
        let survivors = collection(&result).elements();
        assert_eq!(survivors.len(), 1);
        assert!(if leading_unavailable {
            matches!(&survivors[0], Value::Integer(value) if value == &1_i64.into())
        } else {
            matches!(&survivors[0], Value::UnavailableSequenceOccurrence)
        });
        let mut expected = support::meter(10_000);
        if !leading_unavailable {
            assert_eq!(
                member_equal(
                    &Value::Integer(1_i64.into()),
                    &Value::Integer(1_i64.into()),
                    &mut expected
                ),
                Outcome::Completed(true)
            );
        }
        let expected_survivor = if leading_unavailable {
            Value::Integer(1_i64.into())
        } else {
            Value::unavailable_sequence_occurrence()
        };
        assert!(matches!(
            form_grouped(
                &CollectionType::new(CollectionKind::Sequence, ValueType::Integer, None),
                vec![expected_survivor],
                &mut expected
            ),
            Outcome::Completed(_)
        ));
        assert_eq!(meter.admitted_charges(), expected.admitted_charges());
        for (index, charge) in expected.admitted_charges().iter().enumerate() {
            let occurrence = expected.admitted_charges()[..=index]
                .iter()
                .filter(|seen| seen.point == charge.point)
                .count();
            let mut denied = support::meter(10_000).with_injected_denial(InjectedDenial {
                point: charge.point,
                occurrence: u64::try_from(occurrence).unwrap().try_into().unwrap(),
            });
            let RemovalOutcome::Kernel(Outcome::Incomplete(record)) =
                run(&mut denied).expect("typed kernel outcome")
            else {
                panic!("formation denial cannot expose a partial result");
            };
            assert_eq!(record.charge_point, charge.point);
            assert_eq!(
                denied.admitted_charges(),
                &expected.admitted_charges()[..index]
            );
        }
        if !leading_unavailable {
            let mut drop_meter = support::meter(10_000);
            let dropped = completed(drop_first(collection(&input), &mut drop_meter));
            assert!(matches!(
                collection(&dropped).elements(),
                [Value::UnavailableSequenceOccurrence]
            ));
            assert!(drop_meter.admitted_charges().iter().all(|charge| matches!(
                charge.point,
                ChargePoint::CollectionBound | ChargePoint::CollectionResultRetain
            )));
        }
    }
}
