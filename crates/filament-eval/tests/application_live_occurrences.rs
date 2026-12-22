// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-013 (TC-005): one live-occurrence count across transitions and sessions.

mod support;

use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};

use filament_eval::{
    Admission, Body, BodyFactory, BodyFailure, Evaluation, Exec, FamilyOutcome, LiveContext,
    Registry, Resume, SessionLimits, StopAtStep, Transition,
};
use filament_exact::{CancelCause, Integer, LimitKind, Needed, Outcome, Stop, Value};
use ix_trace_rs::trace;
use support::{
    Toy, add, bounds, completed_int, dups, exec, host_b, int, live_child_three, live_child_two,
    live_done_three, live_done_two, native_carry_call, native_chain, native_nested_fit,
    native_nested_over, native_peak_then_call, nested_fit_child, nested_over_child,
    signature_of_arity, site,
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
    action: HostAction,
    reads: Arc<Mutex<Vec<ContextRead>>>,
    resumes: Arc<Mutex<Vec<&'static str>>>,
}

impl BodyFactory for TestBodyFactory {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(TestBody {
            action: match &self.action {
                HostAction::Call {
                    callable,
                    arguments,
                } => HostAction::Call {
                    callable: callable.clone(),
                    arguments: dups(arguments),
                },
                HostAction::Carry => HostAction::Carry,
                HostAction::Nested {
                    callable,
                    arguments,
                } => HostAction::Nested {
                    callable: callable.clone(),
                    arguments: dups(arguments),
                },
                HostAction::NestedAfterOpen {
                    occurrences,
                    callable,
                    arguments,
                } => HostAction::NestedAfterOpen {
                    occurrences: *occurrences,
                    callable: callable.clone(),
                    arguments: dups(arguments),
                },
            },
            reads: Arc::clone(&self.reads),
            resumes: Arc::clone(&self.resumes),
            carried: None,
        })
    }
}

struct TestBody {
    action: HostAction,
    reads: Arc<Mutex<Vec<ContextRead>>>,
    resumes: Arc<Mutex<Vec<&'static str>>>,
    carried: Option<u64>,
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
        exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        self.record(context);
        match (&self.action, input) {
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
                    arguments: dups(arguments),
                    site: site(),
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
                let mut nested_registry = Registry::new(Toy::default());
                let nested = nested_registry
                    .begin_call(callable.clone(), dups(arguments), limits, &(), exec)
                    .expect("nested call is admitted")
                    .run()
                    .expect("nested application");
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
                let opened = context
                    .open(&Integer::from(*occurrences))
                    .expect("the held in-transition frame fits");
                self.record(context);
                let mut nested_registry = Registry::new(Toy::default());
                let nested = nested_registry
                    .begin_call(
                        callable.clone(),
                        dups(arguments),
                        context.nested(),
                        &(),
                        exec,
                    )
                    .expect("nested call is admitted")
                    .run()
                    .expect("nested application");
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
            action,
            reads: Arc::clone(&reads),
            resumes: Arc::clone(&resumes),
        },
        reads,
        resumes,
    )
}

fn limit(live_occurrences: u64, held: u64) -> SessionLimits {
    SessionLimits {
        live_occurrences,
        held,
        held_frames: 0,
    }
}

/// The bound and the live count a live-occurrence stop needed.
fn live_stop_of(evaluation: &Evaluation) -> (u64, Needed) {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::LiveOccurrences,
            bound,
            needed,
        })) => (*bound, *needed),
        other => panic!("expected a live-occurrence stop, got {other:?}"),
    }
}

/// Assert a live-occurrence stop at `bound` that `consumed` plus `next` needed.
fn live_stop(evaluation: &Evaluation, bound: u64, consumed: u64, next: u64) {
    assert_eq!(
        live_stop_of(evaluation),
        (bound, Needed::Exact(consumed + next))
    );
}

/// The callers above the frame a stopped evaluation arose in.
fn depth(evaluation: &Evaluation) -> u32 {
    u32::try_from(
        evaluation
            .stop
            .as_ref()
            .expect("a stop record")
            .call_stack
            .len()
            .saturating_sub(1),
    )
    .expect("call depth fits u32")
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
    assert_eq!(
        context.nested(),
        SessionLimits {
            held_frames: 2,
            ..limit(10, 8)
        }
    );

    let refused = context
        .open(&Integer::from(4_u64))
        .expect_err("the third frame exceeds the limit");
    assert_eq!(
        refused,
        Stop::ValueLimit {
            limit: LimitKind::LiveOccurrences,
            bound: 10,
            needed: Needed::Exact(12),
        }
    );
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
    let mut registry = Registry::new(toy);
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("a live stop is an evaluation");

    live_stop(&stopped, 10, 7, 4);
    assert_eq!(stopped.location, Some(site()));
    assert_eq!(depth(&stopped), 1);
    assert_eq!(stopped.peak_live_occurrences, 7);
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
    let mut registry = Registry::new(toy);
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let completed = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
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
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let session = registry
        .begin_call(add(), vec![int(0), int(0)], limits, &(), &mut run)
        .expect("root is admitted");
    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("root ended early: {result:?}"),
    };
    assert_eq!(session.live_occurrences(), 5);
    assert_eq!(session.limits(), limits);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("body ended early: {result:?}"),
    };
    assert_eq!(session.live_occurrences(), 9);

    let completed = match session.step() {
        filament_eval::Progress::Terminal(Ok(evaluation)) => evaluation,
        filament_eval::Progress::Terminal(Err(failure)) => panic!("body failed: {failure:?}"),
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
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let completed = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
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
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(add(), vec![int(0), int(0)], limit(9, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("a nested live stop ends the application");
    live_stop(&stopped, 9, 6, 4);
    assert_eq!(stopped.peak_live_occurrences, 6);
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);
}

#[trace("TC-005", "FR-013-AC-2")]
#[test]
fn a_lower_limit_refuses_the_in_transition_frame() {
    let (factory, _reads, resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(add(), vec![int(0), int(0)], limit(9, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("a live stop is an evaluation");
    live_stop(&stopped, 9, 6, 4);
    assert_eq!(depth(&stopped), 1);
    assert_eq!(stopped.peak_live_occurrences, 6);
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);
}

#[trace("TC-005", "FR-013-AC-2", "FR-013-AC-6")]
#[test]
fn interpreted_and_registry_paths_agree_for_three_occurrence_child_frames() {
    let (factory, _reads, _resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let rb = bounds();
    let mut registry_exec = exec(&rb);
    let registry_completed = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            &mut registry_exec,
        )
        .expect("registered root is admitted")
        .run()
        .expect("registry path completes at ten");
    let mut native = Registry::new(Toy::default());
    let nb = bounds();
    let mut native_exec = exec(&nb);
    let native_completed = native
        .begin_call(
            native_chain(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            &mut native_exec,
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

    let (factory, _reads, _resumes) = host_factory(HostAction::Call {
        callable: live_child_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let rb = bounds();
    let mut registry_exec = exec(&rb);
    let registry_stopped = registry
        .begin_call(
            add(),
            vec![int(0), int(0)],
            limit(9, 0),
            &(),
            &mut registry_exec,
        )
        .expect("registered root is admitted")
        .run()
        .expect("registry live stop is an evaluation");
    let mut native = Registry::new(Toy::default());
    let nb = bounds();
    let mut native_exec = exec(&nb);
    let native_stopped = native
        .begin_call(
            native_chain(),
            vec![int(0), int(0)],
            limit(9, 0),
            &(),
            &mut native_exec,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect("interpreted live stop is an evaluation");
    for stopped in [&registry_stopped, &native_stopped] {
        assert!(matches!(
            &stopped.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit { .. }))
        ));
    }
    assert_eq!(
        live_stop_of(&native_stopped),
        live_stop_of(&registry_stopped)
    );
    assert_eq!(depth(&registry_stopped), 1);
    assert_eq!(depth(&native_stopped), 1);
    assert_eq!(native_stopped.location, registry_stopped.location);
    assert_eq!(
        native_stopped.peak_live_occurrences,
        registry_stopped.peak_live_occurrences
    );
    live_stop(&native_stopped, 9, 6, 4);
}

#[trace("TC-005", "FR-013-AC-5")]
#[test]
fn interpreted_transition_peak_survives_a_later_denied_child_call() {
    let (child, _reads, _resumes) = host_factory(HostAction::Carry);
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(live_done_two(), &signature_of_arity(2), child),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b).stopping_at(StopAtStep {
        step: NonZeroU64::new(1).expect("a dispatch number"),
        cause: CancelCause::Requested,
    });
    let stopped = registry
        .begin_call(
            native_peak_then_call(),
            vec![int(0), int(0)],
            limit(20, 0),
            &(),
            &mut run,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect("the denied child call is a stopped evaluation");
    assert!(
        matches!(
            &stopped.outcome,
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { .. }))
        ),
        "{:?}",
        stopped.outcome
    );
    assert_eq!(stopped.location, Some(site()));
    assert_eq!(stopped.peak_live_occurrences, 11);
}

#[trace("TC-005", "FR-013-AC-4")]
#[test]
fn registry_nested_sessions_inherit_the_session_and_interpreted_frames() {
    let (factory, _reads, resumes) = host_factory(HostAction::Call {
        callable: nested_fit_child(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let completed = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("nested session completes at held 6 plus frame 4");
    assert_eq!(completed.peak_live_occurrences, 10);
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start", "child"]);

    let (factory, _reads, resumes) = host_factory(HostAction::Call {
        callable: nested_over_child(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("nested session stop ends the outer application");
    live_stop(&stopped, 10, 6, 5);
    assert_eq!(stopped.peak_live_occurrences, 6);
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
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let completed = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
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
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("nested frame of 4 exceeds held 7");
    live_stop(&stopped, 10, 7, 4);
    assert_eq!(stopped.peak_live_occurrences, 7);
    assert_eq!(*resumes.lock().expect("resume log"), vec!["start"]);

    let (factory, _reads, _resumes) = host_factory(HostAction::NestedAfterOpen {
        occurrences: 3,
        callable: live_done_two(),
        arguments: vec![int(0), int(0)],
    });
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), factory),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let completed = registry
        .begin_call(add(), vec![int(0), int(0)], limit(20, 0), &(), &mut run)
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
    let mut registry = Registry::new(toy);
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(
            native_carry_call(),
            vec![int(0), int(0)],
            limit(12, 0),
            &(),
            &mut run,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect("the next scheduler call exceeds the limit");
    live_stop(&stopped, 12, 11, 2);
    assert_eq!(depth(&stopped), 2);
    assert_eq!(stopped.peak_live_occurrences, 11);
    assert_eq!(*contexts.lock().expect("context log"), vec![(3, 12, 3)]);
}

#[trace("TC-005", "FR-013-AC-7")]
#[test]
fn carried_frames_allow_a_child_and_are_closed_when_the_caller_resumes() {
    let toy = Toy::default();
    let contexts = toy.live_contexts();
    let mut registry = Registry::new(toy);
    let b = bounds();
    let mut run = exec(&b);
    let session = registry
        .begin_call(
            native_carry_call(),
            vec![int(0), int(0)],
            limit(20, 0),
            &(),
            &mut run,
        )
        .expect("interpreted root is admitted");
    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("root ended early: {result:?}"),
    };
    assert_eq!(session.live_occurrences(), 3);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("caller ended early: {result:?}"),
    };
    assert_eq!(session.live_occurrences(), 11);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("child ended early: {result:?}"),
    };
    assert_eq!(session.live_occurrences(), 13);

    let session = match session.step() {
        filament_eval::Progress::Runnable(session) => session,
        filament_eval::Progress::Terminal(result) => panic!("caller ended early: {result:?}"),
    };
    assert_eq!(session.live_occurrences(), 11);

    let completed = match session.step() {
        filament_eval::Progress::Terminal(Ok(evaluation)) => evaluation,
        filament_eval::Progress::Terminal(Err(failure)) => panic!("call failed: {failure:?}"),
        filament_eval::Progress::Runnable(_) => panic!("caller did not finish"),
    };
    assert_eq!(completed_int(&completed), Some(0));
    assert_eq!(completed.peak_live_occurrences, 13);
    assert_eq!(
        *contexts.lock().expect("context log"),
        vec![(3, 20, 3), (13, 20, 13), (11, 20, 11)]
    );
}

#[trace("TC-005", "FR-013-AC-4")]
#[test]
fn interpreted_nested_sessions_inherit_in_transition_frames() {
    let mut registry = Registry::new(Toy::default());
    let b = bounds();
    let mut run = exec(&b);
    let completed = registry
        .begin_call(
            native_nested_fit(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            &mut run,
        )
        .expect("native root is admitted")
        .run()
        .expect("nested frame of 3 fits under held 7");
    assert_eq!(completed.peak_live_occurrences, 10);

    let mut registry = Registry::new(Toy::default());
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(
            native_nested_over(),
            vec![int(0), int(0)],
            limit(10, 0),
            &(),
            &mut run,
        )
        .expect("native root is admitted")
        .run()
        .expect("nested frame of 4 exceeds held 7");
    live_stop(&stopped, 10, 7, 4);
    assert_eq!(stopped.peak_live_occurrences, 7);
}

#[trace("TC-004", "FR-012-AC-4")]
#[test]
fn a_stop_in_the_selected_frames_own_transition_has_depth_zero() {
    let mut registry = Registry::new(Toy::default());
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(
            live_child_two(),
            vec![int(0), int(0)],
            limit(6, 0),
            &(),
            &mut run,
        )
        .expect("interpreted root is admitted")
        .run()
        .expect("a live stop is an evaluation");
    live_stop(&stopped, 6, 3, 4);
    assert_eq!(depth(&stopped), 0);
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
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(add(), &signature_of_arity(2), p),
        Admission::Accepted
    );
    assert_eq!(
        registry.register(host_b(), &signature_of_arity(1), q),
        Admission::Accepted
    );
    let b = bounds();
    let mut run = exec(&b);
    let stopped = registry
        .begin_call(add(), vec![int(0), int(0)], limit(10, 0), &(), &mut run)
        .expect("root is admitted")
        .run()
        .expect("a live stop is an evaluation");
    // P (3), Q (2) and C (3) are session frames; C is refused opening N (4).
    // Q and C are above P, and C holds no frame open (FR-013 item 9).
    live_stop(&stopped, 10, 8, 4);
    assert_eq!(depth(&stopped), 2);
    assert_eq!(*p_resumes.lock().expect("resume log"), vec!["start"]);
    assert_eq!(*q_resumes.lock().expect("resume log"), vec!["start"]);
}
