// SPDX-License-Identifier: AGPL-3.0-or-later
//! The scheduler: depth, handoff, cancellation and release (FR-262).

mod support;

use std::thread;

use filament_eval::{
    Admission, Body, BodyFactory, BodyFailure, CallFailure, ChildRequest, Evaluation, Exec,
    FamilyOutcome, LiveContext, Progress, Registry, Resume, Session, SessionLimits, Transition,
};
use filament_exact::{
    Cancel, CancelCause, LimitKind, NodeKey, Outcome, SemanticStop, Stop, Undefined, Value,
};
use support::{
    add, boom, bounds, bounds_with, completed_int, count, dup, exec, host_a, host_b, int,
    int_signature, lossy, population, ranged, refuse, site, storage, BadRequest, ChargingRelay,
    Counts, Echo, Expression, Finish, Relay, Toy, Yielding,
};

/// Step a session to its terminal result, counting the steps.
fn drive(session: Session<'_, '_, Toy>) -> (Result<Evaluation, CallFailure>, usize) {
    let mut steps = 0;
    let mut session = session;
    loop {
        steps += 1;
        match session.step() {
            Progress::Runnable(next) => session = next,
            Progress::Terminal(result) => return (result, steps),
        }
    }
}

fn runnable<'a, 'e>(progress: Progress<'a, 'e, Toy>) -> Session<'a, 'e, Toy> {
    match progress {
        Progress::Runnable(session) => session,
        Progress::Terminal(_) => panic!("the session ended before the expected suspension"),
    }
}

/// A registry with `HOST_A` relaying (adding its saved argument) to `HOST_B`,
/// which relays directly to the interpreted `COUNT`: a generated body calling
/// a generated body calling an interpreted function.
fn chain(a: &Counts, b: &Counts) -> Registry<Toy> {
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(
            host_a(),
            &int_signature(),
            Relay {
                target: host_b(),
                finish: Finish::AddSavedArgument,
                counts: a.clone(),
            },
        ),
        Admission::Accepted
    );
    assert_eq!(
        registry.register(
            host_b(),
            &int_signature(),
            Relay {
                target: count(),
                finish: Finish::Direct,
                counts: b.clone(),
            },
        ),
        Admission::Accepted
    );
    registry
}

/// Whether `evaluation` ended as a cancellation with `cause`.
fn cancelled_with(evaluation: &Evaluation, cause: CancelCause) -> bool {
    matches!(
        &evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { cause: found }))
            if *found == cause
    )
}

/// A host body that trips `cancel` on its first resume, then either requests
/// `target` or completes.
struct Tripping {
    cancel: Cancel,
    cause: CancelCause,
    target: Option<NodeKey>,
}

impl BodyFactory for Tripping {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(TrippingBody {
            cancel: self.cancel.clone(),
            cause: self.cause,
            target: self.target.clone(),
        })
    }
}

struct TrippingBody {
    cancel: Cancel,
    cause: CancelCause,
    target: Option<NodeKey>,
}

impl Body for TrippingBody {
    fn resume(
        &mut self,
        input: Resume,
        _context: &mut LiveContext,
        _exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        match input {
            Resume::Start(arguments) => {
                self.cancel.cancel(self.cause);
                Ok(match self.target.clone() {
                    Some(callee) => Transition::Call(ChildRequest {
                        callee,
                        arguments,
                        site: site(),
                    }),
                    None => Transition::Done(Evaluation::completed(int(0))),
                })
            }
            Resume::Child(child) => Ok(Transition::Done(*child)),
            Resume::Again => Ok(Transition::Done(Evaluation::completed(int(0)))),
        }
    }
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_hundred_thousand_deep_call_runs_on_a_small_stack_and_stops_at_its_live_limit() {
    const DEPTH: u64 = 100_000;
    // Each frame holds two occurrences, and the root's argument one more.
    const PEAK: u64 = 2 * (DEPTH + 1);
    let limit = |live_occurrences| SessionLimits {
        live_occurrences,
        held: 0,
        held_frames: 0,
    };
    let outcome = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let mut registry = Registry::new(Toy::default());
            let b = bounds();
            let mut measured = exec(&b);
            let done = registry
                .begin_call(
                    count(),
                    vec![int(DEPTH)],
                    SessionLimits::default(),
                    &(),
                    &mut measured,
                )
                .expect("admitted call")
                .run()
                .expect("application");
            assert_eq!(completed_int(&done), Some(DEPTH));
            assert_eq!(done.peak_live_occurrences, PEAK);

            let mut short = exec(&b);
            let denied = registry
                .begin_call(count(), vec![int(DEPTH)], limit(PEAK - 1), &(), &mut short)
                .expect("admitted call")
                .run()
                .expect("a reached limit is an evaluation, not a failure");
            assert!(matches!(
                &denied.outcome,
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
                    limit: LimitKind::LiveOccurrences,
                    ..
                }))
            ));
            assert_eq!(
                denied.location,
                Some(support::count_site(0)),
                "the denied call is the deepest request, applying COUNT to 0"
            );

            let mut exact = exec(&b);
            let again = registry
                .begin_call(count(), vec![int(DEPTH)], limit(PEAK), &(), &mut exact)
                .expect("admitted call")
                .run()
                .expect("application");
            assert_eq!(completed_int(&again), Some(DEPTH));
        })
        .expect("spawn")
        .join();
    // A native stack overflow aborts the whole test process, so reaching here
    // already shows the call did not overflow; this checks the worker did not panic.
    assert!(outcome.is_ok(), "the worker thread panicked");
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn stepping_a_mixed_chain_matches_the_synchronous_run_and_resumes_each_caller_once() {
    let n = 5;
    let (a, b) = (Counts::default(), Counts::default());
    let mut registry = chain(&a, &b);

    let bounded = bounds();
    let mut run_exec = exec(&bounded);
    let run = registry
        .begin_call(
            host_a(),
            vec![int(n)],
            SessionLimits::default(),
            &(),
            &mut run_exec,
        )
        .expect("admitted call")
        .run()
        .expect("application");

    let (a2, b2) = (Counts::default(), Counts::default());
    let mut registry = chain(&a2, &b2);
    let mut step_exec = exec(&bounded);
    let (stepped, steps) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(n)],
                SessionLimits::default(),
                &(),
                &mut step_exec,
            )
            .expect("admitted call"),
    );
    let stepped = stepped.expect("application");

    // A saves its argument across the child and adds it to the result.
    assert_eq!(completed_int(&run), Some(2 * n));
    assert_eq!(completed_int(&stepped), Some(2 * n));
    assert!(steps > 3, "a body is suspended across several steps");
    // Each caller is resumed once to start and once for its child, and begun once.
    for counts in [&a, &b, &a2, &b2] {
        assert_eq!((counts.begun(), counts.resumed()), (1, 2));
    }
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn cancelling_after_a_request_is_saved_runs_no_further_body() {
    let (a, b) = (Counts::default(), Counts::default());
    let mut registry = chain(&a, &b);
    let cancel = Cancel::new();
    let bounded = bounds_with(cancel.clone());
    let mut m = exec(&bounded);
    let session = registry
        .begin_call(
            host_a(),
            vec![int(4)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted call");
    // Step 1 enters HOST_A; step 2 runs its first transition, which saves the
    // request for HOST_B.
    let session = runnable(session.step());
    let session = runnable(session.step());
    cancel.cancel(CancelCause::Requested);
    // The cancellation is observed at the poll before the next dispatch: the
    // child's first transition. Entering the child is not a dispatch.
    let (result, _) = drive(session);
    let stopped = result.expect("a cancellation is an evaluation");
    // FR-262-AC-7: the stop is the result, at the request's call site.
    assert!(cancelled_with(&stopped, CancelCause::Requested));
    assert_eq!(stopped.location, Some(site()));
    assert_eq!(cancel.tripped(), Some(CancelCause::Requested));
    assert_eq!((a.resumed(), b.resumed()), (1, 0));
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_cancellation_observed_at_a_dispatch_is_a_stopped_result_not_a_call_failure() {
    let cancel = Cancel::new();
    let bounded = bounds_with(cancel.clone());
    let mut m = exec(&bounded);
    let mut registry = Registry::new(Toy::default());
    register(
        &mut registry,
        host_a(),
        Tripping {
            cancel: cancel.clone(),
            cause: CancelCause::Deadline,
            target: Some(host_b()),
        },
    );
    register(&mut registry, host_b(), Echo);
    let (result, _) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(10)],
                SessionLimits::default(),
                &(),
                &mut m,
            )
            .expect("admitted call"),
    );
    // The body tripped the handle during its own transition; the child's
    // dispatch is the next one, and its poll ends the application.
    let stopped = result.expect("a cancellation is an evaluation");
    assert!(cancelled_with(&stopped, CancelCause::Deadline));
    assert_eq!(cancel.tripped(), Some(CancelCause::Deadline));
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_child_undefined_outcome_propagates_through_a_direct_return_caller() {
    let counts = Counts::default();
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(
            host_a(),
            &int_signature(),
            Relay {
                target: boom(),
                finish: Finish::Direct,
                counts: counts.clone(),
            },
        ),
        Admission::Accepted
    );
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero
        ))))
    ));
    assert_eq!(
        result.location,
        Some(site()),
        "the child's location survives"
    );
    // Start, then the child's delivery; no body work after the propagation.
    assert_eq!(counts.resumed(), 2);
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn an_interpreted_frame_propagates_a_non_completed_child_without_a_value() {
    let mut registry = Registry::new(Toy::default());
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_expression(
            Expression::Apply {
                callee: boom(),
                argument: 0,
            },
            vec![],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted expression")
        .run()
        .expect("application");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero
        ))))
    ));
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn dropping_a_suspended_session_executes_no_continuation() {
    let counts = Counts::default();
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(
            host_a(),
            &int_signature(),
            Relay {
                target: count(),
                finish: Finish::Direct,
                counts: counts.clone(),
            },
        ),
        Admission::Accepted
    );
    let b = bounds();
    let mut m = exec(&b);
    let session = registry
        .begin_call(
            host_a(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted call");
    let session = runnable(session.step());
    let session = runnable(session.step());
    assert_eq!(counts.resumed(), 1);
    drop(session);
    assert_eq!(
        counts.resumed(),
        1,
        "the suspended caller was released, not resumed"
    );
}

fn register(registry: &mut Registry<Toy>, callable: NodeKey, factory: impl BodyFactory + 'static) {
    assert_eq!(
        registry.register(callable, &int_signature(), factory),
        Admission::Accepted
    );
}

/// Toy-closure test: a body does its own bounded kernel
/// work, saves a local, requests a child and continues with the child's value,
/// keeping the child's loss record.
#[test]
fn a_working_body_runs_each_transition_once_and_keeps_the_childs_losses() {
    let counts = Counts::default();
    let toy = Toy::default();
    let binds = toy.binds();
    let mut registry = Registry::new(toy);
    register(
        &mut registry,
        host_a(),
        ChargingRelay {
            target: lossy(),
            counts: counts.clone(),
        },
    );
    let b = bounds();
    let mut m = exec(&b);
    let (result, _) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(5)],
                SessionLimits::default(),
                &(),
                &mut m,
            )
            .expect("admitted call"),
    );
    let result = result.expect("application");

    assert_eq!(
        completed_int(&result),
        Some(1 + 5),
        "child value plus the saved local"
    );
    assert_eq!(
        result.losses,
        vec![support::loss()],
        "the loss record survives"
    );
    // One start and one child delivery: each transition and child exactly once.
    assert_eq!((counts.begun(), counts.resumed()), (1, 2));
    assert_eq!(
        binds.lock().expect("bind log").len(),
        1,
        "LOSSY entered once"
    );
}

/// A cancellation tripped by a child ends the root body before its last
/// transition: the poll before that dispatch observes it (FR-262-AC-10).
#[test]
fn cancellation_tripped_by_a_child_stops_the_root_body_before_its_last_transition() {
    let cancel = Cancel::new();
    let mut registry = Registry::new(Toy::default());
    let root = Counts::default();
    register(
        &mut registry,
        host_a(),
        ChargingRelay {
            target: host_b(),
            counts: root.clone(),
        },
    );
    register(
        &mut registry,
        host_b(),
        Tripping {
            cancel: cancel.clone(),
            cause: CancelCause::Requested,
            target: None,
        },
    );
    let bounded = bounds_with(cancel.clone());
    let mut m = exec(&bounded);
    let (result, _) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(0)],
                SessionLimits::default(),
                &(),
                &mut m,
            )
            .expect("admitted call"),
    );
    let stopped = result.expect("a cancellation is an evaluation");
    assert!(cancelled_with(&stopped, CancelCause::Requested));
    assert_eq!(cancel.tripped(), Some(CancelCause::Requested));
    assert_eq!(
        root.resumed(),
        1,
        "the root body's last transition never runs"
    );
}

/// A request naming an admitted callable with the wrong argument count is as
/// broken as one naming an absent callable: an internal fault of stage
/// `filament-eval`.
#[test]
fn a_body_requesting_a_callee_with_the_wrong_arity_is_an_internal_fault() {
    let mut registry = Registry::new(Toy::default());
    register(
        &mut registry,
        host_a(),
        BadRequest {
            callee: add(),
            arguments: vec![int(1)],
        },
    );
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("the caller's own input is admitted")
        .run();
    match result {
        Err(CallFailure::Fault(fault)) => {
            assert_eq!(
                (fault.stage(), fault.invariant()),
                ("filament-eval", "child-request-not-admitted")
            );
        }
        other => panic!("expected an internal fault, got {other:?}"),
    }
}

/// Toy-closure test: in `add(count(2), count(3))` the
/// argument applications are entered left to right, each before `add`'s own
/// call.
#[test]
fn argument_applications_run_left_to_right_before_the_outer_call() {
    let toy = Toy::default();
    let binds = toy.binds();
    let mut registry = Registry::new(toy);
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_expression(
            Expression::Nested {
                outer: add(),
                left: (count(), 2),
                right: (count(), 3),
            },
            vec![],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted expression")
        .run()
        .expect("application");
    assert_eq!(completed_int(&result), Some(5));
    let entered: Vec<_> = binds.lock().expect("bind log").clone();
    let left_chain = [2, 1, 0].map(|n| (count(), vec![n]));
    let right_chain = [3, 2, 1, 0].map(|n| (count(), vec![n]));
    let expected: Vec<_> = left_chain
        .into_iter()
        .chain(right_chain)
        .chain([(add(), vec![2, 3])])
        .collect();
    assert_eq!(entered, expected);
}

/// Toy-closure test: a child refusal propagates through
/// a direct-return caller with its location, and a child's loss record
/// survives the hand-off.
#[test]
fn a_child_refusal_and_a_child_loss_survive_a_direct_return_caller() {
    for (target, finish) in [(refuse(), Finish::Direct), (lossy(), Finish::Direct)] {
        let counts = Counts::default();
        let mut registry = Registry::new(Toy::default());
        register(
            &mut registry,
            host_a(),
            Relay {
                target: target.clone(),
                finish,
                counts: counts.clone(),
            },
        );
        let b = bounds();
        let mut m = exec(&b);
        let result = registry
            .begin_call(
                host_a(),
                vec![int(1)],
                SessionLimits::default(),
                &(),
                &mut m,
            )
            .expect("admitted call")
            .run()
            .expect("application");
        assert_eq!(counts.resumed(), 2, "start and the child's delivery only");
        if target == refuse() {
            assert!(matches!(
                result.outcome,
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                    _
                ))))
            ));
            assert_eq!(result.location, Some(site()));
        } else {
            assert_eq!(completed_int(&result), Some(1));
            assert_eq!(result.losses, vec![support::loss()]);
        }
    }
}

/// A body that requests a callee the closure does not admit is broken: the
/// session ends as an internal fault, not a caller-input refusal.
#[test]
fn a_body_requesting_a_callee_that_is_not_admitted_is_an_internal_fault() {
    let mut registry = Registry::new(Toy::default());
    register(
        &mut registry,
        host_a(),
        Relay {
            target: support::absent(),
            finish: Finish::Direct,
            counts: Counts::default(),
        },
    );
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("the caller's own input is admitted")
        .run();
    match result {
        Err(CallFailure::Fault(fault)) => {
            assert_eq!(
                (fault.stage(), fault.invariant()),
                ("filament-eval", "child-request-not-admitted")
            );
        }
        other => panic!("expected an internal fault, got {other:?}"),
    }
}

fn run_bad_request(
    callee: NodeKey,
    arguments: &[Value],
) -> (Result<Evaluation, CallFailure>, usize) {
    let counts = Counts::default();
    let mut registry = Registry::new(Toy::default());
    register(
        &mut registry,
        host_a(),
        Relay {
            target: callee,
            finish: Finish::Direct,
            counts: counts.clone(),
        },
    );
    // The relay forwards the one argument it is begun with to `callee`.
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_call(
            host_a(),
            vec![arguments.first().map_or_else(|| int(0), dup)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("the caller's own input is admitted")
        .run();
    (result, counts.resumed())
}

/// FR-262-AC-11 analogue: five invalid requests each end the session as an
/// internal fault with no child body and the requesting body not resumed; the
/// sixth, valid, request is applied.
#[test]
fn invalid_child_requests_fault_and_a_valid_one_is_applied() {
    let invalid: [(&str, NodeKey, Vec<Value>); 4] = [
        ("absent callee", support::absent(), vec![int(1)]),
        ("argument out of range", ranged(), vec![int(10)]),
        (
            "population of the wrong maximum",
            population(),
            vec![int(4)],
        ),
        (
            "population the environment does not resolve",
            population(),
            vec![int(99)],
        ),
    ];
    for (what, callee, arguments) in invalid {
        let (result, resumed) = run_bad_request(callee, &arguments);
        match result {
            Err(CallFailure::Fault(fault)) => assert_eq!(
                (fault.stage(), fault.invariant()),
                ("filament-eval", "child-request-not-admitted"),
                "{what}"
            ),
            other => panic!("{what}: expected an internal fault, got {other:?}"),
        }
        assert_eq!(resumed, 1, "{what}: the requesting body is not resumed");
    }
    // Wrong argument count.
    let mut registry = Registry::new(Toy::default());
    register(
        &mut registry,
        host_a(),
        BadRequest {
            callee: ranged(),
            arguments: vec![int(1), int(2)],
        },
    );
    let b = bounds();
    let mut m = exec(&b);
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted")
        .run();
    assert!(matches!(result, Err(CallFailure::Fault(_))));
    // The valid request: the ranged callee at its bound and the population
    // analogue at the declared maximum are applied.
    for (callee, argument) in [(ranged(), 9), (population(), 3)] {
        let (result, resumed) = run_bad_request(callee, &[int(argument)]);
        assert_eq!(completed_int(&result.expect("applied")), Some(argument));
        assert_eq!(resumed, 2);
    }
}

/// A child request's membership check that cannot decide for want of storage ends
/// the session as the settled body failure (FR-262-AC-11, FR-020 item 8).
#[test]
fn an_undecidable_membership_ends_the_session_as_a_body_failure() {
    let (result, resumed) = run_bad_request(storage(), &[int(1)]);
    match result {
        Err(CallFailure::Body(failure))
            if matches!(
                *failure,
                BodyFailure::Allocation { .. } | BodyFailure::Capacity { .. }
            ) => {}
        other => panic!("expected an allocation or capacity body failure, got {other:?}"),
    }
    assert_eq!(resumed, 1);
}

/// FR-262-AC-10, third clause: a cancellation between two steps is observed
/// at the poll before the next dispatch, which ends the session.
#[test]
fn a_cancellation_between_steps_ends_the_session_at_the_next_dispatch() {
    let mut registry = Registry::new(Toy::default());
    register(&mut registry, host_a(), Yielding { target: count() });
    let cancel = Cancel::new();
    let bounded = bounds_with(cancel.clone());
    let mut m = exec(&bounded);
    let session = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted call");
    // Enter the host, then run its first transition (a yield).
    let session = runnable(session.step());
    let session = runnable(session.step());
    cancel.cancel(CancelCause::Deadline);
    // The next transition is a dispatch: its poll observes the cancellation.
    let Progress::Terminal(Ok(stopped)) = session.step() else {
        panic!("expected the stopped result at the next dispatch");
    };
    assert!(cancelled_with(&stopped, CancelCause::Deadline));
    assert_eq!(cancel.tripped(), Some(CancelCause::Deadline));
}
