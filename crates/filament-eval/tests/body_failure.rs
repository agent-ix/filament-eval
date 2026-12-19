// SPDX-License-Identifier: AGPL-3.0-or-later
//! Body-side SV errors remain call failures, separate from values and faults.

mod support;

use filament_eval::accounting::{checked_event, grant, settlement_event};
use filament_eval::{
    Admission, Body, BodyFactory, BodyFailure, CallFailure, CheckedOrigin, CheckedOrigins,
    Evaluation, FamilyOutcome, LiveContext, Progress, Registry, Resume, SessionLimits, Transition,
};
use filament_exact::accounting_v2::{Cursor, EventDescriptor, EventKind, GrantRequest};
use filament_exact::{Cancel, CancelCause, Location, Outcome, Value};
use filament_semantic_value::catalog::{Category, InternalFault};
use filament_semantic_value::declaration::{
    DeclarationCause, EnvironmentFailure, EnvironmentLimit, EnvironmentLimitKind,
    InvalidDeclaration, StorageRequest, StorageUnit,
};
use std::sync::Arc;
use support::{host_a, int, int_signature, spent, Toy};

#[derive(Clone)]
struct ReturnFailure(Arc<BodyFailure>);

struct FailureBody {
    failure: Arc<BodyFailure>,
    site: Location,
}

impl BodyFactory for ReturnFailure {
    fn continuation_footprint(
        &self,
        _: &filament_eval::ReferenceCursorBounds,
        _: SessionLimits,
    ) -> Option<filament_eval::ContinuationFootprint> {
        Some(support::footprint::<FailureBody>(1, 0, 0, true))
    }
    fn first_pending(&self, _: &Location, origin: &CheckedOrigin, ordinal: u64) -> EventDescriptor {
        checked_event(EventKind::Span, origin.root.clone(), ordinal)
    }

    fn begin(&self, origin: &CheckedOrigin) -> Box<dyn Body> {
        Box::new(FailureBody {
            failure: self.0.clone(),
            site: origin.root.clone(),
        })
    }
}

impl Body for FailureBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        cursor: &mut Cursor<'_>,
        _origin: &CheckedOrigin,
        _origins: &dyn CheckedOrigins,
        _reference: &filament_eval::ReferenceCursorBounds,
        _limits: SessionLimits,
    ) -> Result<Transition, BodyFailure> {
        let ordinal = cursor.pending().stream_ordinal;
        let next = ordinal
            .checked_add(1)
            .expect("the test consumes finitely many grants");
        grant(
            cursor,
            GrantRequest {
                event: checked_event(EventKind::Span, self.site.clone(), ordinal),
                next_pending: settlement_event(self.site.clone(), next),
                work: 1,
                results: 0,
                projection: 0,
                sizes: Vec::new(),
            },
        )
        .expect("the test account admits the body's preceding work");
        Err(self.failure.as_ref().clone())
    }
}

#[derive(Clone)]
struct ReturnFalse;

struct FalseBody;

impl BodyFactory for ReturnFalse {
    fn continuation_footprint(
        &self,
        _: &filament_eval::ReferenceCursorBounds,
        _: SessionLimits,
    ) -> Option<filament_eval::ContinuationFootprint> {
        Some(support::footprint::<FalseBody>(1, 0, 0, false))
    }
    fn first_pending(&self, _: &Location, origin: &CheckedOrigin, ordinal: u64) -> EventDescriptor {
        settlement_event(origin.root.clone(), ordinal)
    }

    fn begin(&self, _origin: &CheckedOrigin) -> Box<dyn Body> {
        Box::new(FalseBody)
    }
}

impl Body for FalseBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        _cursor: &mut Cursor<'_>,
        _origin: &CheckedOrigin,
        _origins: &dyn CheckedOrigins,
        _reference: &filament_eval::ReferenceCursorBounds,
        _limits: SessionLimits,
    ) -> Result<Transition, BodyFailure> {
        Ok(Transition::Done(Evaluation::completed(Value::Boolean(
            false,
        ))))
    }
}

fn environment_failures() -> Vec<(BodyFailure, Category)> {
    let ordinary_work_limit =
        EnvironmentFailure::Limit(EnvironmentLimit::new(EnvironmentLimitKind::WorkUnits, 8, 9));
    let cancel = Cancel::new();
    cancel.cancel(CancelCause::Deadline);
    assert!(
        cancel.poll(),
        "the exact test handle records its cancellation"
    );
    let cancelled_work_limit =
        EnvironmentFailure::Limit(EnvironmentLimit::new(EnvironmentLimitKind::WorkUnits, 8, 9));
    let ancestor_limit = EnvironmentFailure::Limit(EnvironmentLimit::new(
        EnvironmentLimitKind::AncestorSteps,
        2,
        3,
    ));
    let refusal = EnvironmentFailure::Refused(InvalidDeclaration {
        declaration: "Pair".to_owned(),
        cause: DeclarationCause::DuplicateKey,
    });
    let allocation = EnvironmentFailure::Allocation(StorageRequest::new(3, StorageUnit::Bytes));
    let capacity = EnvironmentFailure::Capacity(StorageRequest::new(
        usize::MAX,
        StorageUnit::AdditionalElements,
    ));

    vec![
        (
            BodyFailure::fsv_environment(ordinary_work_limit, None),
            Category::Incomplete,
        ),
        (
            BodyFailure::fsv_environment(cancelled_work_limit, Some(&cancel)),
            Category::Incomplete,
        ),
        (
            BodyFailure::fsv_environment(ancestor_limit, Some(&cancel)),
            Category::Incomplete,
        ),
        (
            BodyFailure::fsv_environment(refusal, Some(&cancel)),
            Category::Refusal,
        ),
        (
            BodyFailure::fsv_environment(allocation, Some(&cancel)),
            Category::Incomplete,
        ),
        (
            BodyFailure::fsv_environment(capacity, Some(&cancel)),
            Category::Incomplete,
        ),
        (
            BodyFailure::Fault(InternalFault::new("generated", "broken-invariant")),
            Category::InternalFailure,
        ),
    ]
}

fn register(factory: impl BodyFactory + 'static) -> Registry<Toy> {
    use filament_eval::QualifiedContinuation;
    let verifier = support::ToyVerifier::with_host(|factory, callable, limits| {
        if *callable != host_a() {
            return None;
        }
        let value = factory as &dyn std::any::Any;
        if value.is::<ReturnFailure>() {
            Some(
                QualifiedContinuation::host::<ReturnFailure, FailureBody, ()>(
                    support::footprint::<FailureBody>(1, 0, 0, true),
                    limits,
                ),
            )
        } else if value.is::<ReturnFalse>() {
            Some(QualifiedContinuation::host::<ReturnFalse, FalseBody, ()>(
                support::footprint::<FalseBody>(1, 0, 0, false),
                limits,
            ))
        } else {
            None
        }
    });
    let mut registry = Registry::qualified(Toy::default(), verifier);
    assert_eq!(
        registry.register(host_a(), &int_signature(), factory),
        Admission::Accepted
    );
    registry
}

fn run_failure(failure: BodyFailure) -> (Result<Evaluation, CallFailure>, u64) {
    let mut registry = register(ReturnFailure(Arc::new(failure)));
    let mut meter_account = support::call_account(100, &host_a());
    let mut meter = meter_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut meter,
        )
        .expect("the callable arguments are admitted")
        .run();
    (result, spent(&meter))
}

fn step_failure(failure: BodyFailure) -> (Result<Evaluation, CallFailure>, u64) {
    let mut registry = register(ReturnFailure(Arc::new(failure)));
    let mut meter_account = support::call_account(100, &host_a());
    let mut meter = meter_account.cursor();
    let session = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut meter,
        )
        .expect("the callable arguments are admitted");
    let mut session = session;
    let result = loop {
        match session.step() {
            Progress::Runnable(next) => session = next,
            Progress::Terminal(result) => break result,
            Progress::Stopped { stop, .. } => break Err(CallFailure::Accounting(stop)),
        }
    };
    (result, spent(&meter))
}

#[test]
/// Trace: FR-401-AC-12, FR-401-AC-13, FR-485-AC-15.
fn body_failures_preserve_variants_categories_and_prior_charges_through_run_and_step() {
    for (failure, category) in environment_failures() {
        for execute in [run_failure as fn(BodyFailure) -> _, step_failure] {
            let expected = failure.clone();
            let (result, consumed) = execute(failure.clone());
            let Err(CallFailure::Body(found)) = result else {
                panic!("body failure remains a typed call failure: {result:?}");
            };
            assert_eq!(found.as_ref(), &expected, "the owner payload is unchanged");
            assert_eq!(CallFailure::Body(found).category(), category);
            assert_eq!(
                consumed, 2,
                "root and prior body charges remain; failure adds none"
            );
        }
    }
}

#[test]
/// Trace: FR-401-AC-12, FR-485-AC-15.
fn a_false_completed_value_is_not_a_body_failure_or_declaration_refusal() {
    let mut registry = register(ReturnFalse);
    let mut meter_account = support::call_account(100, &host_a());
    let mut meter = meter_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut meter,
        )
        .expect("the callable arguments are admitted")
        .run()
        .expect("false is a completed membership answer");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(false)))
    ));
    assert_eq!(result.location, None);
    assert_eq!(spent(&meter), 1, "only the root call was charged");
}

#[test]
/// Trace: FR-401-AC-13.
fn fsv_cancellation_snapshot_requires_a_tripped_work_units_handle() {
    let ordinary = BodyFailure::fsv_environment(
        EnvironmentFailure::Limit(EnvironmentLimit::new(EnvironmentLimitKind::WorkUnits, 4, 5)),
        None,
    );
    assert_eq!(
        ordinary,
        BodyFailure::FsvEnvironment {
            failure: EnvironmentFailure::Limit(EnvironmentLimit::new(
                EnvironmentLimitKind::WorkUnits,
                4,
                5,
            )),
            cancellation: None,
        }
    );

    let cancel = Cancel::new();
    cancel.cancel(CancelCause::Requested);
    assert!(cancel.poll());
    let cancelled = BodyFailure::fsv_environment(
        EnvironmentFailure::Limit(EnvironmentLimit::new(EnvironmentLimitKind::WorkUnits, 4, 5)),
        Some(&cancel),
    );
    assert_eq!(
        cancelled,
        BodyFailure::FsvEnvironment {
            failure: EnvironmentFailure::Limit(EnvironmentLimit::new(
                EnvironmentLimitKind::WorkUnits,
                4,
                5,
            )),
            cancellation: Some(CancelCause::Requested),
        }
    );
}
