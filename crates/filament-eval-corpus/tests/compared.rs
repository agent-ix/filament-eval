// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-018 (TC-008): the compared record.

use filament_eval::{CallFailure, Evaluation, FamilyOutcome};
use filament_eval_corpus::ComparedRecord;
use filament_exact::{
    Bounds, Cancel, CancelCause, CheckedInvariantCause, Integer, LimitKind, Needed, Outcome,
    Refusal, SemanticStop, Stop, StorageBudget, StorageClass, Undefined, Value, ValueLimits,
};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use ix_trace_rs::trace;
use serde_json::{Value as Json, json};

fn evaluation(outcome: Outcome<Value>) -> Evaluation {
    Evaluation {
        outcome: FamilyOutcome::Evaluated(outcome),
        location: None,
        losses: Vec::new(),
        stop: None,
        peak_live_occurrences: 0,
    }
}

fn build(run: Result<Evaluation, CallFailure>) -> Json {
    ComparedRecord::build(&run)
        .expect("the run is encodable")
        .as_value()
        .clone()
}

fn stopped(stop: Stop) -> Json {
    build(Ok(evaluation(Outcome::Stopped(stop))))["result"]["outcome"].clone()
}

#[trace("TC-008", "FR-018-AC-4")]
#[test]
fn compared_record_forms_for_each_outcome_arm() {
    let boolean = build(Ok(evaluation(Outcome::Completed(Value::Boolean(true)))));
    assert_eq!(
        boolean,
        json!({
            "result": {"kind": "evaluation",
                "outcome": {"arm": "completed", "value": {"boolean": true}},
                "location": null, "losses": []},
        })
    );

    let integer = build(Ok(evaluation(Outcome::Completed(Value::Integer(
        Integer::from(-12_i64),
    )))));
    assert_eq!(
        integer["result"]["outcome"],
        json!({"arm": "completed", "value": {"integer": "-12"}})
    );

    assert_eq!(
        stopped(Stop::ValueLimit {
            limit: LimitKind::ValueOccurrences,
            bound: 4,
            needed: Needed::Exact(5),
        }),
        json!({"arm": "value_limit", "limit_kind": "value_occurrences",
            "bound": "4", "needed": "5"})
    );
    assert_eq!(
        stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 64,
            needed: Needed::AtLeast(65),
        })["needed"],
        json!({"at_least": "65"})
    );
    assert_eq!(
        stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 64,
            needed: Needed::Unrepresentable,
        })["needed"],
        json!("unrepresentable")
    );

    assert_eq!(
        stopped(Stop::Cancelled {
            cause: CancelCause::Requested
        }),
        json!({"arm": "cancelled", "cause": "Requested"})
    );

    assert_eq!(
        stopped(Stop::Semantic(SemanticStop::Refused(
            Refusal::CheckedInvariant {
                cause: CheckedInvariantCause::PackageReentry,
            }
        ))),
        json!({"arm": "refused", "code": null, "cause": null})
    );

    assert_eq!(
        stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero
        ))),
        json!({"arm": "undefined", "reason": "division_by_zero"})
    );
    let mut malformed = build(Ok(evaluation(Outcome::Stopped(Stop::Semantic(
        SemanticStop::Undefined(Undefined::MalformedNumber { scalar_index: 3 }),
    )))));
    assert_eq!(
        malformed["result"]["outcome"],
        json!({"arm": "undefined", "reason": "malformed_number", "scalar_index": "3"})
    );
    malformed["result"]["outcome"]
        .as_object_mut()
        .unwrap()
        .remove("scalar_index");
    assert!(ComparedRecord::from_value(malformed).is_none());

    // A located outcome with a loss: the location's path steps are decimal strings.
    let at = ExpressionLocation::at(
        ExpressionOwner::Body {
            function: "f".to_owned(),
            index: 0,
        },
        &[0, 2],
    );
    let mut located = evaluation(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
        Undefined::NoneValue,
    ))));
    located.location = Some(at.clone());
    located.losses = vec![LocatedLoss {
        location: at,
        loss: ValueLoss::IeeeFlags(filament_exact::IeeeFlags::default()),
    }];
    let located = build(Ok(located));
    let place = json!({"origin": {"kind": "body", "function": "f", "index": "0"},
        "path": ["0", "2"]});
    assert_eq!(located["result"]["location"], place);
    assert_eq!(
        located["result"]["losses"],
        json!([{"location": place, "kind": "ieee_flags"}])
    );

    let failures: [(CallFailure, Json); 3] = [
        (
            CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 }),
            json!({"kind": "call_failure", "arm": "input",
                "code": "invalid_runtime_input", "cause": "wrong-value-kind"}),
        ),
        (
            CallFailure::Fault(InternalFault::new("filament-eval", "outside-value-family")),
            json!({"kind": "call_failure", "arm": "fault",
                "stage": "filament-eval", "invariant": "outside-value-family"}),
        ),
        (
            CallFailure::Storage {
                parameter: 4,
                stop: Stop::Cancelled {
                    cause: CancelCause::Requested,
                },
            },
            json!({"kind": "call_failure", "arm": "storage", "parameter": "4"}),
        ),
    ];
    for (failure, expected) in failures {
        assert_eq!(build(Err(failure))["result"], expected);
    }
}

#[trace("TC-008", "FR-018-AC-5")]
#[test]
fn non_boolean_integer_completion_is_unencodable_value() {
    let limit = u64::MAX / 2;
    let bounds = Bounds::new(
        ValueLimits {
            integer_bits: limit,
            decimal_digits: limit,
            scale_expansion: limit,
            text_input_bytes: limit,
            text_scalars: limit,
            normalized_scalars: limit,
            unit_edges: limit,
            value_occurrences: limit,
        },
        Cancel::new(),
    );
    let storage = StorageBudget::new(StorageClass::Workspace, limit);
    let text = Value::string("x", &bounds, &storage).expect("the fixture string is admitted");
    let run = Ok(evaluation(Outcome::Completed(text)));
    let refused = ComparedRecord::build(&run).expect_err("a string is not encodable");
    assert_eq!(refused.kind, "string");
}

#[trace("TC-008", "FR-018-AC-4")]
#[test]
fn completed_integer_rendering_ignores_the_case_value_limits() {
    let case_bounds = Bounds::new(
        ValueLimits {
            integer_bits: 64,
            decimal_digits: 64,
            scale_expansion: 64,
            text_input_bytes: 2,
            text_scalars: 64,
            normalized_scalars: 64,
            unit_edges: 64,
            value_occurrences: 64,
        },
        Cancel::new(),
    );
    let storage = StorageBudget::new(StorageClass::Workspace, u64::MAX);
    let completed = Integer::from(-12_i64);
    assert!(
        completed.to_decimal_text(&case_bounds, &storage).is_err(),
        "the spelling exceeds the case's text limit"
    );

    let record = build(Ok(evaluation(Outcome::Completed(Value::Integer(
        completed,
    )))));
    assert_eq!(
        record["result"]["outcome"],
        json!({"arm": "completed", "value": {"integer": "-12"}})
    );
}

#[trace("TC-008", "FR-018-AC-7")]
#[test]
fn first_differing_pointer_is_rfc6901() {
    let done = |n: i64| {
        Ok(evaluation(Outcome::Completed(Value::Integer(
            Integer::from(n),
        ))))
    };
    let a = ComparedRecord::build(&done(5)).expect("a");
    let b = ComparedRecord::build(&done(6)).expect("b");

    let difference = a.difference(&b).expect("they differ");
    assert_eq!(difference.pointer, "/result/outcome/value/integer");
    assert_eq!(difference.left.as_deref(), Some(r#""5""#));
    assert_eq!(difference.right.as_deref(), Some(r#""6""#));
    assert_eq!(a.difference(&a.clone()), None);
    assert_ne!(a, b);
    assert_eq!(a, a.clone());
}

#[trace("TC-008", "FR-018-AC-4")]
#[test]
fn form_validation_accepts_built_records_and_rejects_foreign_members() {
    let record = build(Ok(evaluation(Outcome::Completed(Value::Boolean(true)))));
    assert!(ComparedRecord::from_value(record.clone()).is_some());

    let mut extra = record.clone();
    extra["consumed"] = json!({});
    assert!(ComparedRecord::from_value(extra).is_none());

    let mut extra = record;
    extra["charges"] = json!([]);
    assert!(ComparedRecord::from_value(extra).is_none());

    let stop = build(Ok(evaluation(Outcome::Stopped(Stop::Cancelled {
        cause: CancelCause::Deadline,
    }))));
    assert!(ComparedRecord::from_value(stop).is_some());
}
