// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-018 (TC-008): the compared record.

use filament_eval::{CallFailure, Evaluation, FamilyOutcome};
use filament_eval_corpus::ComparedRecord;
use filament_exact::{
    Charge, ChargePoint, CheckedInvariantCause, LimitKind, Meter, Outcome, Refusal, ScalarLimits,
    Undefined, Value,
};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use ix_trace_rs::trace;
use serde_json::{json, Value as Json};

fn limits(work_units: u64) -> ScalarLimits {
    ScalarLimits {
        integer_bits: 64,
        decimal_digits: 64,
        scale_expansion: 64,
        text_input_bytes: 64,
        text_scalars: 64,
        normalized_scalars: 64,
        unit_edges: 64,
        value_occurrences: 64,
        work_units,
        result_units: 64,
        projection_bytes: 0,
    }
}

fn evaluation(outcome: Outcome<Value>) -> Evaluation {
    Evaluation {
        outcome: FamilyOutcome::Evaluated(outcome),
        location: None,
        losses: Vec::new(),
        frame_depth: 0,
        peak_live_occurrences: 0,
    }
}

/// A meter after one `function.call` charge and one sized charge.
fn charged() -> Meter {
    let mut meter = Meter::new(limits(10));
    meter
        .charge(Charge::new(ChargePoint::FunctionCall))
        .expect("first charge");
    meter
        .charge(Charge::new(ChargePoint::FunctionCall).size(LimitKind::ValueOccurrences, 5))
        .expect("second charge");
    meter
}

fn build(run: Result<Evaluation, CallFailure>, meter: &Meter) -> Json {
    ComparedRecord::build(&run, meter)
        .expect("the run is encodable")
        .as_value()
        .clone()
}

fn consumed(work: &str) -> Json {
    json!({
        "integer_bits": "0", "decimal_digits": "0", "scale_expansion": "0",
        "text_input_bytes": "0", "text_scalars": "0", "normalized_scalars": "0",
        "unit_edges": "0", "value_occurrences": "5", "work_units": work,
        "result_units": "0", "projection_bytes": "0",
    })
}

#[trace("FR-018-AC-4", "FR-018-AC-6")]
#[test]
fn compared_record_preserves_projection_bytes_only_as_a_cumulative_counter() {
    let mut scalar = limits(10);
    scalar.projection_bytes = 2;
    let mut meter = Meter::new(scalar);
    meter
        .charge(Charge::new(ChargePoint::FunctionCall).projection_bytes(2))
        .expect("the selected projection-byte allowance admits the charge");
    let record = build(
        Ok(evaluation(Outcome::Completed(Value::Boolean(true)))),
        &meter,
    );
    assert_eq!(record["consumed"]["projection_bytes"], "2");
    assert!(ComparedRecord::from_value(record.clone()).is_some());

    let mut missing_counter = record.clone();
    missing_counter["consumed"]
        .as_object_mut()
        .expect("the compared record has a consumed object")
        .remove("projection_bytes");
    assert!(ComparedRecord::from_value(missing_counter).is_none());

    let mut cumulative_size = record;
    cumulative_size["charges"][0]["sizes"]["projection_bytes"] = json!("2");
    assert!(ComparedRecord::from_value(cumulative_size).is_none());
}

#[trace("TC-008", "FR-018-AC-4")]
#[test]
fn compared_record_forms_for_each_outcome_arm() {
    let meter = charged();
    let charges = json!([
        {"point": "function.call", "sizes": {}},
        {"point": "function.call", "sizes": {"value_occurrences": "5"}},
    ]);

    let boolean = build(
        Ok(evaluation(Outcome::Completed(Value::Boolean(true)))),
        &meter,
    );
    assert_eq!(
        boolean,
        json!({
            "result": {"kind": "evaluation",
                "outcome": {"arm": "completed", "value": {"boolean": true}},
                "location": null, "losses": []},
            "consumed": consumed("2"),
            "charges": charges,
        })
    );

    let integer = build(
        Ok(evaluation(Outcome::Completed(Value::Integer(
            (-12_i64).into(),
        )))),
        &meter,
    );
    assert_eq!(
        integer["result"]["outcome"],
        json!({"arm": "completed", "value": {"integer": "-12"}})
    );

    let mut denied = Meter::new(limits(0));
    let stop = denied
        .charge(Charge::new(ChargePoint::FunctionCall))
        .expect_err("no work units");
    let incomplete = build(Ok(evaluation(Outcome::Incomplete(stop))), &denied);
    assert_eq!(
        incomplete["result"]["outcome"],
        json!({"arm": "incomplete", "limit_kind": "work_units",
            "charge_point": "function.call", "limit": "0", "consumed": "0",
            "next_charge": "1"})
    );
    assert_eq!(incomplete["charges"], json!([]));

    let refused = build(
        Ok(evaluation(Outcome::Refused(Refusal::CheckedInvariant {
            cause: CheckedInvariantCause::PackageReentry,
        }))),
        &meter,
    );
    assert_eq!(
        refused["result"]["outcome"],
        json!({"arm": "refused", "code": null, "cause": null})
    );

    let undefined = build(
        Ok(evaluation(Outcome::Undefined(Undefined::DivisionByZero))),
        &meter,
    );
    assert_eq!(
        undefined["result"]["outcome"],
        json!({"arm": "undefined", "reason": "division_by_zero"})
    );

    // A located outcome with a loss: the location's path steps are decimal strings.
    let at = ExpressionLocation::at(
        ExpressionOwner::Body {
            function: "f".to_owned(),
            index: 0,
        },
        &[0, 2],
    );
    let mut located = evaluation(Outcome::Undefined(Undefined::NoneValue));
    located.location = Some(at.clone());
    located.losses = vec![LocatedLoss {
        location: at,
        loss: ValueLoss::IeeeFlags(filament_exact::IeeeFlags::default()),
    }];
    let located = build(Ok(located), &meter);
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
                failure: filament_semantic_value::declaration::EnvironmentFailure::Capacity(
                    filament_semantic_value::declaration::StorageRequest::new(
                        1,
                        filament_semantic_value::declaration::StorageUnit::Bytes,
                    ),
                ),
            },
            json!({"kind": "call_failure", "arm": "storage", "parameter": "4"}),
        ),
    ];
    for (failure, expected) in failures {
        assert_eq!(build(Err(failure), &meter)["result"], expected);
    }
}

#[trace("TC-008", "FR-018-AC-5")]
#[test]
fn non_boolean_integer_completion_is_unencodable_value() {
    let run = Ok(evaluation(Outcome::Completed(Value::String(
        "x".to_owned(),
    ))));
    let refused = ComparedRecord::build(&run, &charged()).expect_err("a string is not encodable");
    assert_eq!(refused.kind, "string");
}

#[trace("TC-008", "FR-018-AC-6")]
#[test]
fn charges_null_when_truncated_or_absent() {
    // Without a log (a meter that admitted nothing) the list is empty, not null.
    let idle = Meter::new(limits(10));
    let done = Ok(evaluation(Outcome::Completed(Value::Boolean(false))));
    assert_eq!(build(done, &idle)["charges"], json!([]));

    // 4097 admitted charges overflow the 4096-entry log: `charges` is null and
    // `consumed` still counts every one.
    let mut long = Meter::new(limits(5000));
    for _ in 0..4097 {
        long.charge(Charge::new(ChargePoint::FunctionCall))
            .expect("fits");
    }
    assert!(long.charge_log_truncated());
    let done = Ok(evaluation(Outcome::Completed(Value::Boolean(false))));
    let record = build(done, &long);
    assert_eq!(record["charges"], Json::Null);
    assert_eq!(record["consumed"]["work_units"], json!("4097"));

    // 4096 charges fit exactly: the log is whole.
    let mut exact = Meter::new(limits(5000));
    for _ in 0..4096 {
        exact
            .charge(Charge::new(ChargePoint::FunctionCall))
            .expect("fits");
    }
    let done = Ok(evaluation(Outcome::Completed(Value::Boolean(false))));
    assert_eq!(
        build(done, &exact)["charges"].as_array().map(Vec::len),
        Some(4096)
    );
}

#[trace("TC-008", "FR-018-AC-7")]
#[test]
fn first_differing_pointer_is_rfc6901() {
    let mut left = Meter::new(limits(10));
    left.charge(Charge::new(ChargePoint::FunctionCall).size(LimitKind::ValueOccurrences, 5))
        .expect("charge");
    let mut right = Meter::new(limits(10));
    right
        .charge(Charge::new(ChargePoint::FunctionCall).size(LimitKind::ValueOccurrences, 6))
        .expect("charge");
    let done = || Ok(evaluation(Outcome::Completed(Value::Boolean(true))));
    let a = ComparedRecord::build(&done(), &left).expect("a");
    let b = ComparedRecord::build(&done(), &right).expect("b");

    // `charges` sorts before `consumed` and `result`, and `consumed` differs too:
    // the first member in JCS order is the charge size.
    let difference = a.difference(&b).expect("they differ");
    assert_eq!(difference.pointer, "/charges/0/sizes/value_occurrences");
    assert_eq!(difference.left.as_deref(), Some(r#""5""#));
    assert_eq!(difference.right.as_deref(), Some(r#""6""#));
    assert_eq!(a.difference(&a.clone()), None);
    assert_ne!(a, b);
    assert_eq!(a, a.clone());
}
