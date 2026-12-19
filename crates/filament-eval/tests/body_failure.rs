// SPDX-License-Identifier: AGPL-3.0-or-later
//! Body-side SV errors remain call failures, separate from values and faults.

mod support;

use filament_eval::{
    settle, settle_environment, Admission, Body, BodyFactory, BodyFailure, CallFailure, Evaluation,
    Exec, FamilyOutcome, LiveContext, Progress, Registry, Resume, SessionLimits, Transition,
};
use filament_exact::{
    CancelCause, LimitKind, Needed, Outcome, PhysicalStop, Refusal, SemanticStop, Stop,
    StorageClass, Undefined, Value,
};
use filament_semantic_value::catalog::{Category, InternalFault};
use filament_semantic_value::declaration::{
    DeclarationCause, EnvironmentError, EnvironmentFailure, EnvironmentLimit, EnvironmentLimitKind,
    InvalidDeclaration,
};
use ix_trace_rs::trace;
use support::{bounds, exec, host_a, int, int_signature, Toy};

#[derive(Clone)]
struct ReturnFailure(BodyFailure);

struct FailureBody(BodyFailure);

impl BodyFactory for ReturnFailure {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(FailureBody(self.0.clone()))
    }
}

impl Body for FailureBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        _exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        Err(self.0.clone())
    }
}

#[derive(Clone)]
struct ReturnFalse;

struct FalseBody;

impl BodyFactory for ReturnFalse {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(FalseBody)
    }
}

impl Body for FalseBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        _exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        Ok(Transition::Done(Evaluation::completed(Value::Boolean(
            false,
        ))))
    }
}

fn environment_failures() -> Vec<(BodyFailure, Category)> {
    let ancestor_limit = EnvironmentFailure::Limit(EnvironmentLimit::new(
        EnvironmentLimitKind::AncestorSteps,
        2,
        3,
    ));
    let refusal = EnvironmentFailure::Refused(InvalidDeclaration {
        declaration: "Pair".to_owned(),
        cause: DeclarationCause::DuplicateKey,
    });

    vec![
        (
            BodyFailure::FsvEnvironment {
                failure: ancestor_limit,
            },
            Category::Incomplete,
        ),
        (
            BodyFailure::FsvEnvironment { failure: refusal },
            Category::Refusal,
        ),
        (
            BodyFailure::Allocation { requested_bytes: 3 },
            Category::Incomplete,
        ),
        (
            BodyFailure::Capacity {
                requested: Needed::Unrepresentable,
            },
            Category::Incomplete,
        ),
        (
            BodyFailure::Fault(InternalFault::new("generated", "broken-invariant")),
            Category::InternalFailure,
        ),
    ]
}

fn register(factory: impl BodyFactory + 'static) -> Registry<Toy> {
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(host_a(), &int_signature(), factory),
        Admission::Accepted
    );
    registry
}

fn run_failure(failure: BodyFailure) -> Result<Evaluation, CallFailure> {
    let mut registry = register(ReturnFailure(failure));
    let b = bounds();
    let mut exec = exec(&b);
    registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .expect("the callable arguments are admitted")
        .run()
}

fn step_failure(failure: BodyFailure) -> Result<Evaluation, CallFailure> {
    let mut registry = register(ReturnFailure(failure));
    let b = bounds();
    let mut exec = exec(&b);
    let mut session = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .expect("the callable arguments are admitted");
    loop {
        match session.step() {
            Progress::Runnable(next) => session = next,
            Progress::Terminal(result) => break result,
        }
    }
}

#[test]
/// Trace: FR-401-AC-12, FR-401-AC-13, FR-485-AC-15.
fn body_failures_preserve_variants_and_categories_through_run_and_step() {
    for (failure, category) in environment_failures() {
        for execute in [run_failure as fn(BodyFailure) -> _, step_failure] {
            let expected = failure.clone();
            let result = execute(failure.clone());
            let Err(CallFailure::Body(found)) = result else {
                panic!("body failure remains a typed call failure: {result:?}");
            };
            assert_eq!(found.as_ref(), &expected, "the owner payload is unchanged");
            assert_eq!(CallFailure::Body(found).category(), category);
        }
    }
}

#[test]
/// Trace: FR-401-AC-12, FR-485-AC-15.
fn a_false_completed_value_is_not_a_body_failure_or_declaration_refusal() {
    let mut registry = register(ReturnFalse);
    let b = bounds();
    let mut exec = exec(&b);
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .expect("the callable arguments are admitted")
        .run()
        .expect("false is a completed membership answer");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(false)))
    ));
    assert_eq!(result.location, None);
}

#[test]
#[trace("TC-009", "FR-020-AC-6")]
/// Trace: FR-401-AC-13.
fn settle_routes_physical_denials_to_failures_and_every_other_stop_to_an_outcome() {
    let cancelled = Stop::Cancelled {
        cause: CancelCause::Requested,
    };
    let value_limit = Stop::ValueLimit {
        limit: LimitKind::IntegerBits,
        bound: 4,
        needed: Needed::Exact(5),
    };
    let semantic = Stop::Semantic(SemanticStop::Undefined(Undefined::DivisionByZero));
    let refused = Stop::Semantic(SemanticStop::Refused(
        Refusal::IeeeNanPayloadNotRepresentable {
            target: filament_exact::IeeeWidth::Binary32,
            source: filament_exact::IeeeWidth::Binary64,
        },
    ));
    let workspace = Stop::Physical(PhysicalStop::WorkspaceLimit {
        class: StorageClass::Workspace,
        bound: 8,
        requested: Needed::Exact(9),
    });
    for stop in [cancelled, value_limit, semantic, refused, workspace] {
        assert_eq!(
            settle(stop.clone()),
            Ok(stop),
            "a routable stop is an outcome"
        );
    }

    assert_eq!(
        settle(Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: 3
        })),
        Err(BodyFailure::Allocation { requested_bytes: 3 })
    );
    assert_eq!(
        settle(Stop::Physical(PhysicalStop::Capacity {
            requested: Needed::Unrepresentable,
        })),
        Err(BodyFailure::Capacity {
            requested: Needed::Unrepresentable,
        })
    );
}

#[test]
#[trace("TC-009", "FR-020-AC-6")]
/// Trace: FR-401-AC-13.
fn settle_environment_keeps_a_failure_and_settles_a_stop() {
    let limit = EnvironmentFailure::Limit(EnvironmentLimit::new(
        EnvironmentLimitKind::AncestorSteps,
        4,
        5,
    ));
    assert_eq!(
        settle_environment(EnvironmentError::Failure(limit)),
        Err(BodyFailure::FsvEnvironment {
            failure: EnvironmentFailure::Limit(EnvironmentLimit::new(
                EnvironmentLimitKind::AncestorSteps,
                4,
                5,
            )),
        })
    );

    let cancelled = Stop::Cancelled {
        cause: CancelCause::Requested,
    };
    assert_eq!(
        settle_environment(EnvironmentError::Stopped(cancelled.clone())),
        Ok(cancelled)
    );
    assert_eq!(
        settle_environment(EnvironmentError::Stopped(Stop::Physical(
            PhysicalStop::Allocation { requested_bytes: 7 }
        ))),
        Err(BodyFailure::Allocation { requested_bytes: 7 })
    );
}

/// A host body whose environment call ends in `error`: the body routes it as
/// the contract says, through [`settle_environment`].
struct EnvironmentCall(fn() -> EnvironmentError);

struct EnvironmentCallBody(fn() -> EnvironmentError);

impl BodyFactory for EnvironmentCall {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(EnvironmentCallBody(self.0))
    }
}

impl Body for EnvironmentCallBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        _exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        let stop = settle_environment((self.0)())?;
        Ok(Transition::Done(Evaluation {
            outcome: FamilyOutcome::Evaluated(Outcome::Stopped(stop)),
            location: Some(support::site()),
            losses: Vec::new(),
            stop: None,
            peak_live_occurrences: 0,
        }))
    }
}

fn run_environment_call(error: fn() -> EnvironmentError) -> Result<Evaluation, CallFailure> {
    let mut registry = register(EnvironmentCall(error));
    let b = bounds();
    let mut exec = exec(&b);
    registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .expect("the callable arguments are admitted")
        .run()
}

#[test]
#[trace("TC-009", "FR-020-AC-6")]
fn an_environment_call_that_observes_a_cancel_ends_as_a_located_cancelled_evaluation() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let result = run_environment_call(match cause {
            CancelCause::Requested => || {
                EnvironmentError::Stopped(Stop::Cancelled {
                    cause: CancelCause::Requested,
                })
            },
            _ => || {
                EnvironmentError::Stopped(Stop::Cancelled {
                    cause: CancelCause::Deadline,
                })
            },
        });
        let evaluation = result.expect("a cancelled environment call is an evaluation");
        match &evaluation.outcome {
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { cause: found })) => {
                assert_eq!(*found, cause, "the observed cause is unchanged");
            }
            other => panic!("expected a cancelled stop, got {other:?}"),
        }
        assert_eq!(evaluation.location, Some(support::site()));
        let record = evaluation.stop.expect("the session attaches a stop record");
        assert_eq!(record.steps, 1, "the resume that made the call");
    }
}

#[test]
#[trace("TC-009", "FR-020-AC-6")]
fn an_environment_failure_is_a_call_failure_and_a_physical_stop_is_not_an_outcome() {
    let failure = run_environment_call(|| {
        EnvironmentError::Failure(EnvironmentFailure::Limit(EnvironmentLimit::new(
            EnvironmentLimitKind::AncestorSteps,
            2,
            3,
        )))
    });
    assert!(matches!(
        failure,
        Err(CallFailure::Body(body)) if matches!(*body, BodyFailure::FsvEnvironment { .. })
    ));
    let allocation = run_environment_call(|| {
        EnvironmentError::Stopped(Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: 5,
        }))
    });
    assert!(matches!(
        allocation,
        Err(CallFailure::Body(body)) if *body == BodyFailure::Allocation { requested_bytes: 5 }
    ));
}
