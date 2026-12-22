// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluation result vocabulary through the public API (FR-090, FR-285).

mod support;

use filament_eval::{CallFailure, EvalOutcome, FamilyOutcome, FamilyResult};
use filament_exact::{Cancel, CancelCause, Outcome, Stop, Value};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::CatalogCode;
use filament_semantic_value::catalog::projection::incomplete_fields;
use filament_semantic_value::catalog::{Category, InternalFault};
use filament_semantic_value::incomplete::UnavailableObservation;
use filament_semantic_value::supplied_stop::{
    AttemptedCount, SuppliedCause, SuppliedContext, SuppliedFailure, SuppliedLimit,
    SuppliedLimitKind, SuppliedPhase, SuppliedStop,
};
use filament_semantic_value::value_path::{
    InvocationBinding, InvocationIdentity, ObservationIdentity, RuntimeValuePath, ValuePathStep,
    ValuePathSubject,
};
use ix_trace_rs::trace;

fn stop(cause: SuppliedCause) -> SuppliedStop {
    SuppliedStop {
        context: SuppliedContext {
            phase: SuppliedPhase::Admission,
            parameter: Some(0),
            event: None,
            locus: None,
            consumed: 0,
        },
        cause,
    }
}

fn limit() -> SuppliedCause {
    SuppliedCause::Limit(SuppliedLimit {
        limit_kind: SuppliedLimitKind::AdmissionWorkUnits,
        limit: 1,
        next_charge: 1,
        counter: AttemptedCount::Count(2),
        operand: None,
    })
}

#[test]
fn a_supplied_input_refusal_and_cancellation_keep_their_own_arms() {
    let input = stop(SuppliedCause::Input {
        refusal: InputRefusal::WrongValueKind { parameter: 0 },
        membership: None,
    });
    assert_eq!(
        CallFailure::from(SuppliedFailure::from(input)),
        CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 })
    );
    let cancelled = stop(SuppliedCause::Cancelled(CancelCause::Deadline));
    assert_eq!(
        CallFailure::from(SuppliedFailure::from(cancelled)),
        CallFailure::Cancelled(CancelCause::Deadline)
    );
    let fault = InternalFault::new("S6a", "x");
    assert_eq!(
        CallFailure::from(SuppliedFailure::Fault(fault.clone())),
        CallFailure::Fault(fault)
    );
}

#[test]
fn a_supplied_limit_stays_a_supplied_failure_and_is_incomplete() {
    let failure = CallFailure::from(SuppliedFailure::from(stop(limit())));
    assert!(matches!(failure, CallFailure::Supplied(_)));
    assert_eq!(failure.category(), Category::Incomplete);
}

#[test]
fn each_call_failure_arm_has_its_category() {
    assert_eq!(
        CallFailure::Input(InputRefusal::Arity {
            declared: 1,
            supplied: 0
        })
        .category(),
        Category::Refusal
    );
    assert_eq!(
        CallFailure::Fault(InternalFault::new("S6a", "x")).category(),
        Category::InternalFailure
    );
    assert_eq!(
        CallFailure::Cancelled(CancelCause::Requested).category(),
        Category::Incomplete
    );
}

#[test]
fn a_kernel_outcome_passes_through_the_seam_unchanged() {
    let outcome = FamilyOutcome::from(EvalOutcome::Kernel(Outcome::Completed(Value::Boolean(
        true,
    ))));
    assert!(matches!(
        outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));
}

#[trace("FR-014-AC-1")]
#[test]
fn a_semantic_incomplete_cause_passes_through_the_family_arm() {
    let path = RuntimeValuePath {
        observation: ObservationIdentity {
            authority: "native".to_owned(),
            identity: "observation-1".to_owned(),
        },
        subject: ValuePathSubject::Invocation {
            invocation: InvocationIdentity::Observation(ObservationIdentity {
                authority: "native".to_owned(),
                identity: "invocation-1".to_owned(),
            }),
            binding: InvocationBinding::Result,
        },
        steps: vec![ValuePathStep::Member("senders".to_owned())],
    };
    let cause = UnavailableObservation::new(3)
        .attach_value_path(path, 3, &support::bounds(), &support::workspace())
        .expect("owner funds source index attachment");
    assert_eq!(cause.index(), 3);
    assert_eq!(cause.category(), Category::Incomplete);
    let result = FamilyOutcome::<Value>::from(EvalOutcome::Family(FamilyResult::Incomplete(
        Box::new(cause),
    )));
    let FamilyOutcome::FamilyEvaluated(FamilyResult::Incomplete(carried)) = result else {
        panic!("semantic incomplete remains in its own family arm: {result:?}");
    };
    assert_eq!(
        carried.catalog_code(),
        CatalogCode::new("unavailable_observation", "missing-required-valuation")
    );
    assert_eq!(carried.occurrence_index(), Some(3));
    let path = carried.value_path().expect("path survives the family arm");
    assert_eq!(path.observation.authority, "native");
    assert_eq!(path.observation.identity, "observation-1");
    assert!(matches!(
        &path.subject,
        ValuePathSubject::Invocation {
            invocation: InvocationIdentity::Observation(identity),
            binding: InvocationBinding::Result,
        } if identity.authority == "native" && identity.identity == "invocation-1"
    ));
    assert!(matches!(
        path.steps.as_slice(),
        [ValuePathStep::Member(member), ValuePathStep::Index(3)] if member == "senders"
    ));

    let projected = incomplete_fields(
        &*carried,
        &support::bounds(),
        &support::workspace(),
        &mut |_| Ok::<(), core::convert::Infallible>(()),
    );
    assert!(matches!(projected, Ok(Ok(None))));
}

#[trace("FR-014-AC-2")]
#[test]
fn a_genuine_kernel_stop_retains_its_original_record() {
    let cancel = Cancel::new();
    let bounds = support::bounds_with(cancel.clone());
    cancel.cancel(CancelCause::Requested);
    let exec = support::exec(&bounds);
    let outcome = filament_eval::modulo(
        &1_i64.into(),
        &2_i64.into(),
        &filament_exact::IntegerDomain::Mathematical,
        &exec,
    );
    let Outcome::Stopped(Stop::Cancelled { cause }) = &outcome else {
        panic!("a cancelled bounds stops the real kernel operation: {outcome:?}");
    };
    let expected = *cause;
    let result = FamilyOutcome::from(EvalOutcome::Kernel(outcome));
    let FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { cause: carried })) = result
    else {
        panic!("a kernel stop remains a kernel result: {result:?}");
    };
    assert_eq!(carried, expected);
}

#[trace("FR-286-AC-5")]
#[test]
fn a_canonical_stop_passes_through_s6a_without_kernel_reconstruction() {
    let record = filament_exact::StopRecord::search_limit("search.max_states", 7, 8);
    let result = FamilyOutcome::<Value>::from(EvalOutcome::Stopped(record.clone()));
    let FamilyOutcome::Stopped(carried) = result else {
        panic!("a canonical stop remains canonical: {result:?}");
    };
    assert_eq!(carried, record);
}
