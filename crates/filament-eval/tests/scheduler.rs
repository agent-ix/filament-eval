// SPDX-License-Identifier: AGPL-3.0-or-later
//! The scheduler: depth, fuel, handoff, cancellation and release (FR-262).

mod support;

use std::thread;

use filament_eval::{
    accounting::AccountingStop, Admission, CallFailure, Evaluation, FamilyOutcome, Progress,
    Registry, Session, SessionLimits,
};
use filament_exact::accounting_v2::{Counter, DenialRecord, EventKind, EventLocus};
use filament_exact::{Cancel, CancelCause, LimitKind, Outcome, Undefined};
use support::{
    add, boom, completed_int, count, host_a, host_b, int, int_signature, lossy, population, ranged,
    refuse, spent, storage, BadRequest, ChargingRelay, Counts, Expression, Finish, Relay,
    Toy, Yielding,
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
            Progress::Stopped { stop, .. } => return (Err(CallFailure::Accounting(stop)), steps),
        }
    }
}

fn runnable<'a, 'account>(progress: Progress<'a, 'account, Toy>) -> Session<'a, 'account, Toy> {
    match progress {
        Progress::Runnable(session) => session,
        Progress::Terminal(_) => panic!("the session ended before the expected suspension"),
        Progress::Stopped { stop, .. } => {
            panic!("the session stopped before the expected suspension: {stop:?}")
        }
    }
}

/// A registry with `HOST_A` relaying (adding its saved argument) to `HOST_B`,
/// which relays directly to the interpreted `COUNT`: a generated body calling
/// a generated body calling an interpreted function.
fn chain(a: &Counts, b: &Counts) -> Registry<Toy> {
    let mut registry = support::registry(Toy::default());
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

fn denied_call(failure: &CallFailure) -> &DenialRecord {
    let CallFailure::Accounting(stop) = failure else {
        panic!("expected an accounting stop: {failure:?}");
    };
    let AccountingStop::Denied(denial) = stop.as_ref() else {
        panic!("expected a denial: {stop:?}");
    };
    assert_eq!(denial.denied.counter, Counter::Work);
    assert_eq!(denial.event.kind, EventKind::FunctionCall);
    denial
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_hundred_thousand_deep_call_runs_on_a_small_stack_and_stops_at_its_fuel() {
    const DEPTH: u64 = 100_000;
    let outcome = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let mut registry = support::registry(Toy::default());
            let mut measured_account = support::call_account(u64::MAX, &count());
            let mut measured = measured_account.cursor();
            let done = registry
                .begin_call(
                    count(),
                    vec![int(DEPTH)],
                    SessionLimits::default(),
                    &(),
                    support::origins(),
                    &mut measured,
                )
                .expect("admitted call")
                .run()
                .expect("application");
            assert_eq!(completed_int(&done), Some(DEPTH));
            let spend = spent(&measured);
            assert_eq!(spend, DEPTH + 1, "one function.call per application");

            let mut short_account = support::call_account(spend - 1, &count());

            let mut short = short_account.cursor();
            let denied = registry
                .begin_call(
                    count(),
                    vec![int(DEPTH)],
                    SessionLimits::default(),
                    &(),
                    support::origins(),
                    &mut short,
                )
                .expect("admitted call")
                .run()
                .expect_err("the deepest call is denied");
            let denied = denied_call(&denied);
            assert_eq!(
                denied.event.locus,
                EventLocus::Checked(support::call_location(&count())),
                "the denied call is at the checked recursive body"
            );
            assert_eq!(denied.event.stream_ordinal, spend - 1);
            assert_eq!(
                spent(&short),
                spend - 1,
                "the denied charge is not recorded"
            );

            let mut exact_account = support::call_account(spend, &count());

            let mut exact = exact_account.cursor();
            let again = registry
                .begin_call(
                    count(),
                    vec![int(DEPTH)],
                    SessionLimits::default(),
                    &(),
                    support::origins(),
                    &mut exact,
                )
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

    let mut run_meter_account = support::call_account(1_000, &host_a());

    let mut run_meter = run_meter_account.cursor();
    let run = registry
        .begin_call(
            host_a(),
            vec![int(n)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut run_meter,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    let run_evidence = support::fixture::AccountingEvidence::at(&run_meter);

    let (a2, b2) = (Counts::default(), Counts::default());
    let mut registry = chain(&a2, &b2);
    let mut step_meter_account = support::call_account(1_000, &host_a());
    let mut step_meter = step_meter_account.cursor();
    let (stepped, steps) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(n)],
                SessionLimits::default(),
                &(),
                support::origins(),
                &mut step_meter,
            )
            .expect("admitted call"),
    );
    let stepped = stepped.expect("application");

    // A saves its argument across the child and adds it to the result.
    assert_eq!(completed_int(&run), Some(2 * n));
    assert_eq!(completed_int(&stepped), Some(2 * n));
    assert_eq!(
        support::fixture::AccountingEvidence::at(&step_meter),
        run_evidence
    );
    // Two host calls and `n + 1` interpreted applications, each one charge.
    assert_eq!(run_evidence.consumed(LimitKind::WorkUnits), 2 + n + 1);
    assert_eq!(run_evidence.pending.stream_ordinal, 2 + n + 1);
    assert!(steps > 3, "a body is suspended across several steps");
    // Each caller is resumed once to start and once for its child, and begun once.
    for counts in [&a, &b, &a2, &b2] {
        assert_eq!((counts.begun(), counts.resumed()), (1, 2));
    }
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn one_unit_below_the_chain_spend_stops_at_the_denied_call_and_runs_no_more_body() {
    let (a, b) = (Counts::default(), Counts::default());
    let mut registry = chain(&a, &b);
    let mut measured_account = support::call_account(1_000, &host_a());
    let mut measured = measured_account.cursor();
    drop(
        registry
            .begin_call(
                host_a(),
                vec![int(3)],
                SessionLimits::default(),
                &(),
                support::origins(),
                &mut measured,
            )
            .expect("admitted call")
            .run()
            .expect("application"),
    );
    let w = spent(&measured);

    let (a, b) = (Counts::default(), Counts::default());
    let mut registry = chain(&a, &b);
    let mut short_account = support::call_account(w - 1, &host_a());
    let mut short = short_account.cursor();
    let (denied, _) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(3)],
                SessionLimits::default(),
                &(),
                support::origins(),
                &mut short,
            )
            .expect("admitted call"),
    );
    let denied = denied.expect_err("one short denies the final call");
    assert_eq!(denied_call(&denied).event.stream_ordinal, w - 1);
    assert_eq!(
        spent(&short),
        w - 1,
        "earlier spend kept, denied charge unrecorded"
    );
    // Each host was resumed to start only: neither received its child.
    assert_eq!((a.resumed(), b.resumed()), (1, 1));

    let (a, b) = (Counts::default(), Counts::default());
    let mut registry = chain(&a, &b);
    let mut fresh_account = support::call_account(w, &host_a());
    let mut fresh = fresh_account.cursor();
    let ok = registry
        .begin_call(
            host_a(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut fresh,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&ok), Some(6));
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn cancelling_after_a_request_is_saved_runs_no_further_charge_or_body() {
    let (a, b) = (Counts::default(), Counts::default());
    let mut registry = chain(&a, &b);
    let cancel = Cancel::new();
    let mut m_account = support::call_account(1_000, &host_a()).with_cancel(cancel.clone());
    let mut m = m_account.cursor();
    let session = registry
        .begin_call(
            host_a(),
            vec![int(4)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call");
    // Step 1 enters HOST_A (its call charge); step 2 runs its first
    // transition, which saves the request for HOST_B and charges nothing.
    let session = runnable(session.step());
    let session = runnable(session.step());
    cancel.cancel(CancelCause::Requested);
    let Progress::Stopped {
        stop,
        paid,
        pending,
    } = session.step()
    else {
        panic!("expected cancellation at the saved request");
    };
    assert!(matches!(
        stop.as_ref(),
        AccountingStop::Cancelled {
            cause: CancelCause::Requested,
            ..
        }
    ));
    assert_eq!(pending.kind, EventKind::FunctionCall);
    assert_eq!(
        pending.locus,
        EventLocus::Checked(support::call_location(&host_a()))
    );
    assert_eq!(pending.stream_ordinal, 1);
    assert_eq!(paid.consumed(LimitKind::WorkUnits), Some(1));
    assert_eq!(spent(&m), 1, "only the entered call was charged");
    assert_eq!((a.resumed(), b.begun()), (1, 0));
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn cancellation_after_two_paid_calls_preserves_the_pending_continuation() {
    let cancel = Cancel::new();
    let mut m_account = support::call_account(1_000, &count()).with_cancel(cancel.clone());
    let mut m = m_account.cursor();
    let mut registry = support::registry(Toy::default());
    let session = registry
        .begin_call(
            count(),
            vec![int(10)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call");
    let session = runnable(session.step());
    let session = runnable(session.step());
    let session = runnable(session.step());
    cancel.cancel(CancelCause::Deadline);
    let Progress::Stopped {
        stop,
        paid,
        pending,
    } = session.step()
    else {
        panic!("expected cancellation before further body work");
    };
    assert!(matches!(
        stop.as_ref(),
        AccountingStop::Cancelled {
            cause: CancelCause::Deadline,
            ..
        }
    ));
    assert_eq!(paid.consumed(LimitKind::WorkUnits), Some(2));
    assert_eq!(pending.stream_ordinal, 2);
    assert_eq!(
        pending.locus,
        EventLocus::Checked(support::call_location(&count()))
    );
    assert_eq!(spent(&m), 2);
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_child_undefined_outcome_propagates_through_a_direct_return_caller() {
    let counts = Counts::default();
    let mut registry = support::registry(Toy::default());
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
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Undefined(Undefined::DivisionByZero))
    ));
    assert_eq!(
        result.location,
        Some(support::root_site(&boom())),
        "the child's location survives"
    );
    // Start, then the child's delivery; no body work after the propagation.
    assert_eq!(counts.resumed(), 2);
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn an_interpreted_frame_propagates_a_non_completed_child_without_a_value() {
    let mut registry = support::registry(Toy::default());
    let mut m_account = support::expression_account(
        1_000,
        &Expression::Apply {
            callee: boom(),
            argument: 0,
        },
    );
    let mut m = m_account.cursor();
    let result = registry
        .begin_expression(
            Expression::Apply {
                callee: boom(),
                argument: 0,
            },
            vec![],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted expression")
        .run()
        .expect("application");
    assert!(matches!(
        result.outcome,
        FamilyOutcome::Evaluated(Outcome::Undefined(Undefined::DivisionByZero))
    ));
    assert_eq!(
        spent(&m),
        1,
        "the expression root charged nothing; its one application did"
    );
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn dropping_a_suspended_session_executes_no_continuation() {
    let counts = Counts::default();
    let mut registry = support::registry(Toy::default());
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
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let session = registry
        .begin_call(
            host_a(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            support::origins(),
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
    assert_eq!(spent(&m), 1);
}

fn register(
    registry: &mut Registry<Toy>,
    callable: filament_exact::NodeKey,
    factory: impl filament_eval::BodyFactory + 'static,
) {
    assert_eq!(
        registry.register(callable, &int_signature(), factory),
        Admission::Accepted
    );
}

/// Toy-closure test: a body charges its own kernel
/// work, saves a local, requests a child and continues with the child's value,
/// keeping the child's loss record.
#[test]
fn a_charging_body_runs_each_transition_once_and_keeps_the_childs_losses() {
    let counts = Counts::default();
    let toy = Toy::default();
    let binds = toy.binds();
    let mut registry = support::registry(toy);
    register(
        &mut registry,
        host_a(),
        ChargingRelay {
            target: lossy(),
            counts: counts.clone(),
        },
    );
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let (result, _) = drive(
        registry
            .begin_call(
                host_a(),
                vec![int(5)],
                SessionLimits::default(),
                &(),
                support::origins(),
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
    assert_eq!(spent(&m), 4, "two calls and two host spans");
    assert_eq!(m.pending().stream_ordinal, 4);
    assert!(matches!(
        m.pending().locus,
        filament_exact::accounting_v2::EventLocus::Settlement(_)
    ));
}

/// Cancellation after the child completes preserves the paid prefix before
/// resuming the host for its last span (FR-262-AC-10).
#[test]
fn cancellation_before_the_root_bodys_last_span_preserves_the_paid_prefix() {
    let cancel = Cancel::new();
    let mut registry = support::registry(Toy::default());
    register(
        &mut registry,
        host_a(),
        ChargingRelay {
            target: count(),
            counts: Counts::default(),
        },
    );
    let mut m_account = support::call_account(1_000, &host_a()).with_cancel(cancel.clone());
    let mut m = m_account.cursor();
    let session = registry
        .begin_call(
            host_a(),
            vec![int(0)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call");
    let session = runnable(session.step());
    let session = runnable(session.step());
    let session = runnable(session.step());
    let session = runnable(session.step());
    cancel.cancel(CancelCause::Requested);
    let Progress::Stopped {
        stop,
        paid,
        pending,
    } = session.step()
    else {
        panic!("expected cancellation before host resumption");
    };
    assert!(matches!(
        stop.as_ref(),
        AccountingStop::Cancelled {
            cause: CancelCause::Requested,
            ..
        }
    ));
    assert_eq!(paid.consumed(LimitKind::WorkUnits), Some(3));
    assert_eq!(pending.stream_ordinal, 3);
}

/// A request naming an admitted callable with the wrong argument count is as
/// broken as one naming an absent callable: an internal fault of stage
/// `filament-eval`, with no charge for the child.
#[test]
fn a_body_requesting_a_callee_with_the_wrong_arity_is_an_internal_fault() {
    let mut registry = support::registry(Toy::default());
    register(
        &mut registry,
        host_a(),
        BadRequest {
            callee: add(),
            arguments: vec![int(1)],
        },
    );
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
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
    assert_eq!(spent(&m), 1, "only the root call was charged");
}

/// Toy-closure test: in `add(count(2), count(3))` the
/// argument applications are entered left to right, each before `add`'s own
/// call.
#[test]
fn argument_applications_run_left_to_right_before_the_outer_call() {
    let toy = Toy::default();
    let binds = toy.binds();
    let mut registry = support::registry(toy);
    let mut m_account = support::expression_account(
        1_000,
        &Expression::Nested {
            outer: add(),
            left: (count(), 2),
            right: (count(), 3),
        },
    );
    let mut m = m_account.cursor();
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
            support::origins(),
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
    // The expression root charged nothing itself: one call per entered body.
    assert_eq!(spent(&m), u64::try_from(expected.len()).unwrap());
}

/// Toy-closure test: a child refusal propagates through
/// a direct-return caller with its location, and a child's loss record
/// survives the hand-off.
#[test]
fn a_child_refusal_and_a_child_loss_survive_a_direct_return_caller() {
    for (target, finish) in [(refuse(), Finish::Direct), (lossy(), Finish::Direct)] {
        let counts = Counts::default();
        let mut registry = support::registry(Toy::default());
        register(
            &mut registry,
            host_a(),
            Relay {
                target: target.clone(),
                finish,
                counts: counts.clone(),
            },
        );
        let mut m_account = support::call_account(1_000, &host_a());
        let mut m = m_account.cursor();
        let result = registry
            .begin_call(
                host_a(),
                vec![int(1)],
                SessionLimits::default(),
                &(),
                support::origins(),
                &mut m,
            )
            .expect("admitted call")
            .run()
            .expect("application");
        assert_eq!(counts.resumed(), 2, "start and the child's delivery only");
        if target == refuse() {
            assert!(matches!(
                result.outcome,
                FamilyOutcome::Evaluated(Outcome::Refused(_))
            ));
            assert_eq!(result.location, Some(support::root_site(&refuse())));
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
    let mut registry = support::registry(Toy::default());
    register(
        &mut registry,
        host_a(),
        Relay {
            target: support::absent(),
            finish: Finish::Direct,
            counts: Counts::default(),
        },
    );
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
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
    assert_eq!(spent(&m), 1, "only the root call was charged");
}

fn run_bad_request(
    callee: filament_exact::NodeKey,
    arguments: &[filament_exact::Value],
) -> (Result<Evaluation, CallFailure>, u64, usize) {
    let counts = Counts::default();
    let mut registry = support::registry(Toy::default());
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
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![arguments.first().cloned().unwrap_or_else(|| int(0))],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("the caller's own input is admitted")
        .run();
    (result, spent(&m), counts.resumed())
}

/// FR-262-AC-11 analogue: five invalid requests each end the session as an
/// internal fault with no child charge, no child body and the requesting body
/// not resumed; the sixth, valid, request is applied with one call charge.
#[test]
fn invalid_child_requests_fault_and_a_valid_one_is_applied() {
    let invalid: [(&str, filament_exact::NodeKey, Vec<filament_exact::Value>); 4] = [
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
        let (result, spend, resumed) = run_bad_request(callee, &arguments);
        match result {
            Err(CallFailure::Fault(fault)) => assert_eq!(
                (fault.stage(), fault.invariant()),
                ("filament-eval", "child-request-not-admitted"),
                "{what}"
            ),
            other => panic!("{what}: expected an internal fault, got {other:?}"),
        }
        assert_eq!(spend, 1, "{what}: only the root call was charged");
        assert_eq!(resumed, 1, "{what}: the requesting body is not resumed");
    }
    // Wrong argument count.
    let mut registry = support::registry(Toy::default());
    register(
        &mut registry,
        host_a(),
        BadRequest {
            callee: ranged(),
            arguments: vec![int(1), int(2)],
        },
    );
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let result = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted")
        .run();
    assert!(matches!(result, Err(CallFailure::Fault(_))));
    // The valid request: the ranged callee at its bound and the population
    // analogue at the declared maximum are applied, one call charge each.
    for (callee, argument) in [(ranged(), 9), (population(), 3)] {
        let (result, spend, resumed) = run_bad_request(callee, &[int(argument)]);
        assert_eq!(completed_int(&result.expect("applied")), Some(argument));
        assert_eq!(spend, 2);
        assert_eq!(resumed, 2);
    }
}

/// A membership check that cannot decide for want of storage ends the session
/// as `CallFailure::Storage` with the callee's parameter index, before the
/// child's call charge (FR-262-AC-11).
#[test]
fn an_undecidable_membership_ends_the_session_as_a_storage_failure() {
    let (result, spend, resumed) = run_bad_request(storage(), &[int(1)]);
    match result {
        Err(CallFailure::Storage { parameter: 0, .. }) => {}
        other => panic!("expected CallFailure::Storage at parameter 0, got {other:?}"),
    }
    assert_eq!((spend, resumed), (1, 1));
}

/// A cancellation between steps stops at the declared child-call continuation
/// before running another transition (FR-262-AC-10).
#[test]
fn cancellation_after_yield_retains_the_declared_child_call_continuation() {
    let mut registry = support::registry(Toy::default());
    register(&mut registry, host_a(), Yielding { target: count() });
    let cancel = Cancel::new();
    let mut m_account = support::call_account(1_000, &host_a()).with_cancel(cancel.clone());
    let mut m = m_account.cursor();
    let session = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call");
    // Enter the host (its call charge), then its first transition (a yield).
    let session = runnable(session.step());
    let session = runnable(session.step());
    cancel.cancel(CancelCause::Deadline);
    let Progress::Stopped {
        stop,
        paid,
        pending,
    } = session.step()
    else {
        panic!("expected cancellation after yield");
    };
    assert!(matches!(
        stop.as_ref(),
        AccountingStop::Cancelled {
            cause: CancelCause::Deadline,
            ..
        }
    ));
    assert_eq!(pending.kind, EventKind::FunctionCall);
    assert_eq!(
        pending.locus,
        EventLocus::Checked(support::call_location(&host_a()))
    );
    assert_eq!(pending.stream_ordinal, 1);
    assert_eq!(paid.consumed(LimitKind::WorkUnits), Some(1));
    assert_eq!(spent(&m), 1);
}
