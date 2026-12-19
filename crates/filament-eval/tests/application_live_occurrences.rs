// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-013 (TC-005): one live-occurrence count across transitions and sessions.

mod support;

use std::sync::{Arc, Mutex};

use filament_eval::accounting::{checked_event, grant, settlement_event, AccountingStop};
use filament_eval::{
    Admission, Body, BodyFactory, BodyFailure, CheckedOrigin, CheckedOrigins, Evaluation,
    LiveContext, ReferenceCursorBounds, Registry, Resume, SessionLimits, Transition,
};
use filament_exact::accounting_v2::{
    Counter, Cursor, EventDescriptor, EventKind, EventLocus, GrantRequest, PaidSnapshot,
};
use filament_exact::{ChargePoint, Integer, LimitKind, Location, Value};
use ix_trace_rs::trace;
use support::{
    add, completed_int, host_b, int, live_child_three, live_child_two, live_done_three,
    live_done_two, native_carry_call, native_chain, native_nested_fit, native_nested_over,
    native_peak_then_call, nested_fit_child, nested_over_child, signature_of_arity, spent, Toy,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct ContextRead {
    live: u64,
    limit: u64,
    peak: u64,
    nested_held: u64,
}

enum HostAction {
    Call {
        callable: filament_exact::NodeKey,
        arguments: Vec<Value>,
    },
    Carry,
    Nested {
        callable: filament_exact::NodeKey,
        arguments: Vec<Value>,
    },
    NestedAfterOpen {
        occurrences: u64,
        callable: filament_exact::NodeKey,
        arguments: Vec<Value>,
    },
}

struct TestBodyFactory {
    action: Arc<HostAction>,
    reads: Arc<Mutex<Vec<ContextRead>>>,
    resumes: Arc<Mutex<Vec<&'static str>>>,
}

impl TestBodyFactory {
    fn pending_arity(&self) -> usize {
        match self.action.as_ref() {
            HostAction::Carry => 0,
            HostAction::Call { arguments, .. }
            | HostAction::Nested { arguments, .. }
            | HostAction::NestedAfterOpen { arguments, .. } => arguments.len(),
        }
    }
}

impl BodyFactory for TestBodyFactory {
    fn continuation_footprint(
        &self,
        _: &ReferenceCursorBounds,
        _: SessionLimits,
    ) -> Option<filament_eval::ContinuationFootprint> {
        Some(support::footprint::<TestBody>(
            2,
            self.pending_arity(),
            0,
            true,
        ))
    }
    fn first_pending(&self, _: &Location, origin: &CheckedOrigin, ordinal: u64) -> EventDescriptor {
        match self.action.as_ref() {
            HostAction::Carry => settlement_event(origin.root.clone(), ordinal),
            HostAction::Call { .. }
            | HostAction::Nested { .. }
            | HostAction::NestedAfterOpen { .. } => {
                checked_event(EventKind::FunctionCall, origin.root.clone(), ordinal)
            }
        }
    }

    fn begin(&self, origin: &CheckedOrigin) -> Box<dyn Body> {
        Box::new(TestBody {
            action: Arc::clone(&self.action),
            reads: Arc::clone(&self.reads),
            resumes: Arc::clone(&self.resumes),
            carried: None,
            site: origin.root.clone(),
        })
    }
}

struct TestBody {
    action: Arc<HostAction>,
    reads: Arc<Mutex<Vec<ContextRead>>>,
    resumes: Arc<Mutex<Vec<&'static str>>>,
    carried: Option<u64>,
    site: Location,
}

impl TestBody {
    fn record(&self, context: &LiveContext) {
        self.reads.lock().expect("context reads").push(ContextRead {
            live: context.live(),
            limit: context.limit(),
            peak: context.peak(),
            nested_held: context.nested().held,
        });
    }
}

impl Body for TestBody {
    fn resume(
        &mut self,
        input: Resume,
        context: &mut LiveContext,
        cursor: &mut Cursor<'_>,
        _origin: &CheckedOrigin,
        origins: &dyn CheckedOrigins,
        _reference: &ReferenceCursorBounds,
        _limits: SessionLimits,
    ) -> Result<Transition, BodyFailure> {
        self.record(context);
        match (self.action.as_ref(), input) {
            (
                HostAction::Call {
                    callable,
                    arguments,
                },
                Resume::Start(_),
            ) => {
                self.resumes.lock().expect("resume log").push("start");
                Ok(Transition::Call(filament_eval::ChildRequest {
                    callee: callable.clone(),
                    arguments: arguments.clone(),
                    site: self.site.clone(),
                }))
            }
            (HostAction::Call { .. }, Resume::Child(child)) => {
                self.resumes.lock().expect("resume log").push("child");
                Ok(Transition::Done(*child))
            }
            (HostAction::Carry, Resume::Start(_)) => {
                self.resumes.lock().expect("resume log").push("start");
                self.carried = Some(
                    context
                        .open(&Integer::from(4_u64))
                        .expect("the carried frame fits"),
                );
                Ok(Transition::Continue)
            }
            (HostAction::Carry, Resume::Again) => {
                self.resumes.lock().expect("resume log").push("again");
                context.close(self.carried.take().expect("the frame was opened"));
                Ok(Transition::Done(Evaluation::completed(int(0))))
            }
            (
                HostAction::Nested {
                    callable,
                    arguments,
                },
                Resume::Start(_),
            ) => {
                self.resumes.lock().expect("resume log").push("start");
                let limits = context.nested();
                let mut nested_registry = test_registry(Toy::default());
                let nested = match nested_registry
                    .begin_call(
                        callable.clone(),
                        arguments.clone(),
                        limits,
                        &(),
                        origins,
                        cursor,
                    )
                    .and_then(filament_eval::Session::run)
                {
                    Ok(evaluation) => evaluation,
                    Err(filament_eval::CallFailure::Accounting(stop)) => {
                        return Ok(Transition::Stopped(stop))
                    }
                    Err(failure) => panic!("nested fixture application failed: {failure:?}"),
                };
                context.reach(nested.peak_live_occurrences);
                Ok(Transition::Done(nested))
            }
            (
                HostAction::NestedAfterOpen {
                    occurrences,
                    callable,
                    arguments,
                },
                Resume::Start(_),
            ) => {
                self.resumes.lock().expect("resume log").push("start");
                let ordinal = cursor.pending().stream_ordinal;
                let next = ordinal
                    .checked_add(1)
                    .expect("the test consumes finitely many grants");
                grant(
                    cursor,
                    GrantRequest {
                        event: checked_event(EventKind::FunctionCall, self.site.clone(), ordinal),
                        next_pending: checked_event(
                            EventKind::FunctionCall,
                            self.site.clone(),
                            next,
                        ),
                        work: 1,
                        results: 0,
                        projection: 0,
                        sizes: Vec::new(),
                    },
                )
                .expect("the test account admits the in-transition call");
                let opened = context
                    .open(&Integer::from(*occurrences))
                    .expect("the held in-transition frame fits");
                self.record(context);
                let mut nested_registry = test_registry(Toy::default());
                let nested = match nested_registry
                    .begin_call(
                        callable.clone(),
                        arguments.clone(),
                        context.nested(),
                        &(),
                        origins,
                        cursor,
                    )
                    .and_then(filament_eval::Session::run)
                {
                    Ok(evaluation) => evaluation,
                    Err(filament_eval::CallFailure::Accounting(stop)) => {
                        return Ok(Transition::Stopped(stop))
                    }
                    Err(failure) => panic!("nested fixture application failed: {failure:?}"),
                };
                context.reach(nested.peak_live_occurrences);
                context.close(opened);
                Ok(Transition::Done(nested))
            }
            _ => Err(BodyFailure::Fault(
                filament_semantic_value::catalog::InternalFault::new(
                    "filament-eval-test",
                    "unexpected-test-body-resume",
                ),
            )),
        }
    }
}

type HostFixture = (
    TestBodyFactory,
    Arc<Mutex<Vec<ContextRead>>>,
    Arc<Mutex<Vec<&'static str>>>,
);

fn host_factory(action: HostAction) -> HostFixture {
    let reads = Arc::new(Mutex::new(Vec::new()));
    let resumes = Arc::new(Mutex::new(Vec::new()));
    (
        TestBodyFactory {
            action: Arc::new(action),
            reads: Arc::clone(&reads),
            resumes: Arc::clone(&resumes),
        },
        reads,
        resumes,
    )
}

fn test_registry(toy: Toy) -> Registry<Toy> {
    let verifier = support::ToyVerifier::with_host(|factory, callable, limits| {
        let factory = (factory as &dyn std::any::Any).downcast_ref::<TestBodyFactory>()?;
        if *callable != add() && *callable != host_b() {
            return None;
        }
        Some(filament_eval::QualifiedContinuation::host::<
            TestBodyFactory,
            TestBody,
            (),
        >(
            support::footprint::<TestBody>(2, factory.pending_arity(), 0, true),
            limits,
        ))
    });
    Registry::qualified(toy, verifier)
}

fn limit(live_occurrences: u64, held: u64) -> SessionLimits {
    SessionLimits {
        live_occurrences,
        held,
    }
}

struct LiveEvidence<'a> {
    limit: u64,
    consumed: u64,
    next: &'a Integer,
    event: &'a EventDescriptor,
    paid: &'a PaidSnapshot,
}

fn live_record(failure: &filament_eval::CallFailure) -> LiveEvidence<'_> {
    let filament_eval::CallFailure::Accounting(stop) = failure else {
        panic!("expected an accounting stop: {failure:?}");
    };
    let AccountingStop::LiveOccurrences {
        limit,
        consumed,
        next,
        event,
        paid,
        ..
    } = stop.as_ref()
    else {
        panic!("expected a live-occurrence stop: {stop:?}");
    };
    assert_eq!(event.kind, EventKind::FunctionCall);
    assert_eq!(
        paid.consumed(LimitKind::WorkUnits),
        Some(event.stream_ordinal + 1)
    );
    LiveEvidence {
        limit: *limit,
        consumed: *consumed,
        next,
        event,
        paid,
    }
}

#[trace("TC-005", "FR-013-AC-8")]
#[test]
fn direct_context_opens_closes_and_reports_nested_peaks() {
    let mut context = LiveContext::new(10);
    assert_eq!(SessionLimits::default().held, 0);
    assert_eq!(context.live(), 0);
    assert_eq!(context.limit(), 10);
    assert_eq!(context.peak(), 0);

    let first = context
        .open(&Integer::from(4_u64))
        .expect("first frame fits");
    let second = context
        .open(&Integer::from(4_u64))
        .expect("second frame fits");
    assert_eq!((context.live(), context.peak()), (8, 8));
    assert_eq!(context.nested(), limit(10, 8));

    let refused = context
        .open(&Integer::from(4_u64))
        .expect_err("the third frame exceeds the limit");
    assert_eq!(refused.limit_kind, LimitKind::LiveOccurrences);
    assert_eq!(refused.limit, 10);
    assert_eq!(refused.consumed, 8);
    assert_eq!(refused.next_charge, Integer::from(4_u64));
    assert_eq!(refused.charge_point, ChargePoint::FunctionCall);
    assert_eq!((context.live(), context.peak()), (8, 8));

    context.close(second);
    context.close(first);
    assert_eq!(context.live(), 0);
    context.reach(9);
    assert_eq!(context.peak(), 9);
}

#[trace("TC-005", "FR-013-AC-1", "FR-013-AC-6")]
#[test]
fn a_stop_inside_an_interpreted_transition_ends_the_registered_application() {
    let toy = Toy::default();
    let binds = toy.binds();
    let reads = toy.live_contexts();
    let (factory, host_reads, resumes) = host_factory(HostAction::Call {
        callable: live_child_three(),
        arguments: vec![int(0), int(0), int(0)],
    });
    let mut registry = test_registry(toy);
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect_err("a live stop is an evaluation");

    let record = live_record(&stopped);
    assert_eq!(record.limit, 10);
    assert_eq!(record.consumed, 7);
    assert_eq!(record.next, &Integer::from(4_u64));
    assert_eq!(
        record.event.locus,
        EventLocus::Checked(support::call_location(&live_child_three()))
    );
    assert_eq!(spent(&fuel), 3);
    assert_eq!(
        *host_reads.lock().expect("host reads"),
        vec![ContextRead {
            live: 3,
            limit: 10,
            peak: 3,
            nested_held: 3,
        }]
    );
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);
    assert_eq!(
        *binds.lock().expect("bind log"),
        vec![(live_child_three(), vec![0, 0, 0])]
    );
    assert_eq!(*reads.lock().expect("live-context log"), vec![(7, 10, 7)]);
}

#[trace("TC-005", "FR-013-AC-2", "FR-013-AC-3")]
#[test]
fn in_transition_frames_share_the_session_count_and_peak() {
    let toy = Toy::default();
    let contexts = toy.live_contexts();
    let (factory, host_reads, resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(toy);
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect("application");

    assert_eq!(completed_int(&completed), Some(6));
    assert_eq!(completed.peak_live_occurrences, 10);
    assert_eq!(
        *host_reads.lock().expect("host reads"),
        vec![
            ContextRead {
                live: 3,
                limit: 10,
                peak: 3,
                nested_held: 3,
            },
            ContextRead {
                live: 3,
                limit: 10,
                peak: 3,
                nested_held: 3,
            }
        ]
    );
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start", "child"]);
    assert_eq!(
        *contexts.lock().expect("live-context log"),
        vec![(6, 10, 6)]
    );
}

#[trace("TC-005", "FR-013-AC-3")]
#[test]
fn a_frame_carries_opened_occurrences_across_transitions() {
    let (factory, reads, resumes) = host_factory(HostAction::Carry);
    let limits = limit(10, 2);
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let session = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limits,
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted");
    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("root ended early: {result:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("root stopped early: {stop:?}"),
    };
    assert_eq!(session.live_occurrences(), 5);
    assert_eq!(session.limits(), limits);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("body ended early: {result:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("body stopped early: {stop:?}"),
    };
    assert_eq!(session.live_occurrences(), 9);

    let completed = match session.step() {
        filament_eval::Progress::Terminal(Ok(evaluation)) => evaluation,
        filament_eval::Progress::Terminal(Err(failure)) => panic!("body failed: {failure:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("body stopped: {stop:?}"),
        filament_eval::Progress::Runnable(_) => panic!("body did not finish"),
    };
    assert_eq!(completed.peak_live_occurrences, 9);
    assert_eq!(
        *reads.lock().expect("context reads"),
        vec![
            ContextRead {
                live: 5,
                limit: 10,
                peak: 5,
                nested_held: 5,
            },
            ContextRead {
                live: 9,
                limit: 10,
                peak: 9,
                nested_held: 9,
            }
        ]
    );
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start", "again"]);
}

#[trace("TC-005", "FR-013-AC-4")]
#[test]
fn nested_sessions_inherit_live_and_report_their_peak() {
    let (factory, reads, resumes) = host_factory(HostAction::Nested {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect("nested application completes");
    assert_eq!(completed_int(&completed), Some(6));
    assert_eq!(completed.peak_live_occurrences, 10);
    assert_eq!(
        *reads.lock().expect("context reads"),
        vec![ContextRead {
            live: 3,
            limit: 10,
            peak: 3,
            nested_held: 3,
        }]
    );
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);

    let (factory, _reads, resumes) = host_factory(HostAction::Nested {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(9, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect_err("a nested live stop ends the application");
    let record = live_record(&stopped);
    assert_eq!(record.limit, 9);
    assert_eq!(record.consumed, 6);
    assert_eq!(record.next, &Integer::from(4_u64));
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);
}

#[trace("TC-005", "FR-013-AC-2")]
#[test]
fn a_lower_limit_refuses_the_in_transition_frame() {
    let (factory, _reads, resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(9, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect_err("a live stop is an evaluation");
    let record = live_record(&stopped);
    assert_eq!(record.limit, 9);
    assert_eq!(record.consumed, 6);
    assert_eq!(record.next, &Integer::from(4_u64));
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);
}

#[trace("TC-005", "FR-013-AC-2", "FR-013-AC-6")]
#[test]
fn interpreted_and_registry_paths_agree_for_three_occurrence_child_frames() {
    let (factory, _reads, _resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut registry_fuel_account = support::call_account(u64::MAX, &add());
    let mut registry_fuel = registry_fuel_account.cursor();
    let registry_completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut registry_fuel,
        )
        .expect("registered root is admitted")
        .run()
        .expect("registry path completes at ten");
    let mut native = test_registry(Toy::default());
    let mut native_fuel_account = support::call_account(u64::MAX, &native_chain());
    let mut native_fuel = native_fuel_account.cursor();
    let native_completed = native
        .begin_call(
            native_chain(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut native_fuel,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect("interpreted path completes at ten");
    assert_eq!(completed_int(&registry_completed), Some(6));
    assert_eq!(
        completed_int(&native_completed),
        completed_int(&registry_completed)
    );
    assert_eq!(
        native_completed.peak_live_occurrences,
        registry_completed.peak_live_occurrences
    );
    assert_eq!(native_completed.location, registry_completed.location);
    assert_eq!(native_completed.frame_depth, registry_completed.frame_depth);
    assert_eq!(spent(&registry_fuel), 3);
    assert_eq!(spent(&native_fuel), 3);

    let (factory, _reads, _resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut registry_fuel_account = support::call_account(u64::MAX, &add());
    let mut registry_fuel = registry_fuel_account.cursor();
    let registry_stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(9, 0),
            &(),
            support::origins(),
            &mut registry_fuel,
        )
        .expect("registered root is admitted")
        .run()
        .expect_err("registry live stop is an evaluation");
    let mut native = test_registry(Toy::default());
    let mut native_fuel_account = support::call_account(u64::MAX, &native_chain());
    let mut native_fuel = native_fuel_account.cursor();
    let native_stopped = native
        .begin_call(
            native_chain(),
            vec![int(0), int(0)],
            limit(9, 0),
            &(),
            support::origins(),
            &mut native_fuel,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect_err("interpreted live stop is an evaluation");
    let registry_record = live_record(&registry_stopped);
    let native_record = live_record(&native_stopped);
    assert_eq!(native_record.limit, registry_record.limit);
    assert_eq!(native_record.consumed, registry_record.consumed);
    assert_eq!(native_record.next, registry_record.next);
    assert_eq!(native_record.event.kind, registry_record.event.kind);
    assert_eq!(native_record.paid, registry_record.paid);
    assert_eq!(
        native_record.event.stream_ordinal,
        registry_record.event.stream_ordinal
    );
    assert_eq!(native_record.consumed, 6);
    assert_eq!(native_record.next, &Integer::from(4_u64));
    assert_eq!(spent(&registry_fuel), 3);
    assert_eq!(spent(&native_fuel), 3);
}

#[trace("TC-005", "FR-013-AC-5")]
#[test]
fn interpreted_transition_work_survives_a_later_denied_child_call() {
    let mut registry = test_registry(Toy::default());
    let mut fuel_account = support::call_account(3, &native_peak_then_call());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            native_peak_then_call(),
            vec![int(0), int(0)],
            limit(20, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect_err("the denied child call is an incomplete evaluation");
    let filament_eval::CallFailure::Accounting(stop) = stopped else {
        panic!("expected an accounting stop");
    };
    let AccountingStop::Denied(record) = stop.as_ref() else {
        panic!("expected work denial: {stop:?}");
    };
    assert_eq!(record.denied.counter, Counter::Work);
    assert_eq!(record.event.kind, EventKind::FunctionCall);
    assert_eq!(record.event.stream_ordinal, 3);
    assert_eq!(
        record.event.locus,
        EventLocus::Checked(support::call_location(&native_peak_then_call()))
    );
    assert_eq!(spent(&fuel), 3);
}

#[trace("TC-005", "FR-013-AC-4")]
#[test]
fn registry_nested_sessions_inherit_the_session_and_interpreted_frames() {
    let (factory, _reads, resumes) = host_factory(HostAction::Call {
        callable: nested_fit_child(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect("nested session completes at held 6 plus frame 4");
    assert_eq!(completed.peak_live_occurrences, 10);
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start", "child"]);

    let (factory, _reads, resumes) = host_factory(HostAction::Call {
        callable: nested_over_child(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect_err("nested session stop ends the outer application");
    let record = live_record(&stopped);
    assert_eq!(record.limit, 10);
    assert_eq!(record.consumed, 6);
    assert_eq!(record.next, &Integer::from(5_u64));
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);
}

#[trace("TC-005", "FR-013-AC-4", "FR-013-AC-5")]
#[test]
fn nested_sessions_started_inside_a_transition_inherit_held_frames_and_peak() {
    let (factory, _reads, resumes) = host_factory(HostAction::NestedAfterOpen {
        occurrences: 4,
        callable: live_done_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect("nested frame of 3 fits under held 7");
    assert_eq!(completed.peak_live_occurrences, 10);
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);

    let (factory, _reads, resumes) = host_factory(HostAction::NestedAfterOpen {
        occurrences: 4,
        callable: live_done_three(),
        arguments: vec![int(0), int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect_err("nested frame of 4 exceeds held 7");
    let record = live_record(&stopped);
    assert_eq!(record.limit, 10);
    assert_eq!(record.consumed, 7);
    assert_eq!(record.next, &Integer::from(4_u64));
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);

    let (factory, _reads, _resumes) = host_factory(HostAction::NestedAfterOpen {
        occurrences: 3,
        callable: live_done_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(20, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect("nested peak propagates");
    assert_eq!(completed.peak_live_occurrences, 9);
}

#[trace("TC-005", "FR-013-AC-7")]
#[test]
fn carried_frames_contribute_to_the_next_scheduler_refusal_depth() {
    let toy = Toy::default();
    let contexts = toy.live_contexts();
    let mut registry = test_registry(toy);
    let mut fuel_account = support::call_account(u64::MAX, &native_carry_call());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            native_carry_call(),
            vec![int(0), int(0)],
            limit(12, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect_err("the next scheduler call exceeds the limit");
    let record = live_record(&stopped);
    assert_eq!(record.limit, 12);
    assert_eq!(record.consumed, 11);
    assert_eq!(record.next, &Integer::from(2_u64));
    assert_eq!(*contexts.lock().expect("context log"), vec![(3, 12, 3)]);
    assert_eq!(spent(&fuel), 4);
}

#[trace("TC-005", "FR-013-AC-7")]
#[test]
fn carried_frames_allow_a_child_and_are_closed_when_the_caller_resumes() {
    let toy = Toy::default();
    let contexts = toy.live_contexts();
    let mut registry = test_registry(toy);
    let mut fuel_account = support::call_account(u64::MAX, &native_carry_call());
    let mut fuel = fuel_account.cursor();
    let session = registry
        .begin_call(
            native_carry_call(),
            vec![int(0), int(0)],
            limit(20, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("interpreted root is admitted");
    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("root ended early: {result:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("root stopped early: {stop:?}"),
    };
    assert_eq!(session.live_occurrences(), 3);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("caller ended early: {result:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("caller stopped early: {stop:?}"),
    };
    assert_eq!(session.live_occurrences(), 11);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("child ended early: {result:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("child stopped early: {stop:?}"),
    };
    assert_eq!(session.live_occurrences(), 13);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("caller ended early: {result:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("caller stopped early: {stop:?}"),
    };
    assert_eq!(session.live_occurrences(), 11);

    let completed = match session.step() {
        filament_eval::Progress::Terminal(Ok(evaluation)) => evaluation,
        filament_eval::Progress::Terminal(Err(failure)) => panic!("call failed: {failure:?}"),
        filament_eval::Progress::Stopped { stop, .. } => panic!("call stopped: {stop:?}"),
        filament_eval::Progress::Runnable(_) => panic!("caller did not finish"),
    };
    assert_eq!(completed_int(&completed), Some(0));
    assert_eq!(completed.peak_live_occurrences, 13);
    assert_eq!(
        *contexts.lock().expect("context log"),
        vec![(3, 20, 3), (13, 20, 13), (11, 20, 11)]
    );
    assert_eq!(spent(&fuel), 4);
}

#[trace("TC-005", "FR-013-AC-4")]
#[test]
fn interpreted_nested_sessions_inherit_in_transition_frames() {
    let mut registry = test_registry(Toy::default());
    let mut fuel_account = support::call_account(u64::MAX, &native_nested_fit());
    let mut fuel = fuel_account.cursor();
    let completed = registry
        .begin_call(
            native_nested_fit(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("native root is admitted")
        .run()
        .expect("nested frame of 3 fits under held 7");
    assert_eq!(completed.peak_live_occurrences, 10);

    let mut registry = test_registry(Toy::default());
    let mut fuel_account = support::call_account(u64::MAX, &native_nested_over());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            native_nested_over(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("native root is admitted")
        .run()
        .expect_err("nested frame of 4 exceeds held 7");
    let record = live_record(&stopped);
    assert_eq!(record.limit, 10);
    assert_eq!(record.consumed, 7);
    assert_eq!(record.next, &Integer::from(4_u64));
}

#[trace("TC-004", "FR-012-AC-4")]
#[test]
fn a_stop_in_the_selected_frames_own_transition_has_depth_zero() {
    let mut registry = test_registry(Toy::default());
    let mut fuel_account = support::call_account(u64::MAX, &live_child_two());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            live_child_two(),
            vec![int(0), int(0)],
            limit(6, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect_err("a live stop is an evaluation");
    assert_eq!(live_record(&stopped).consumed, 3);
}

#[trace("TC-004", "FR-012-AC-4")]
#[test]
fn a_stop_below_two_host_frames_has_depth_two() {
    let (p, _reads, p_resumes) = host_factory(HostAction::Call {
        callable: host_b(),
        arguments: vec![int(0)],
    });
    let (q, _reads, q_resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = test_registry(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), p),
        Admission::Accepted
    );
    assert_eq!(
        registry.register(host_b(), &signature_of_arity(1), q),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &add());
    let mut fuel = fuel_account.cursor();
    let stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("root is admitted")
        .run()
        .expect_err("a live stop is an evaluation");
    // P (3), Q (2) and C (3) are session frames; C is refused opening N (4).
    // Q and C are above P, and C holds no frame open (FR-013 item 9).
    let record = live_record(&stopped);
    assert_eq!(record.consumed, 8);
    assert_eq!(record.next, &Integer::from(4_u64));
    assert_eq!(*p_resumes.lock().expect("resume log"), vec!["start"]);
    assert_eq!(*q_resumes.lock().expect("resume log"), vec!["start"]);
}
