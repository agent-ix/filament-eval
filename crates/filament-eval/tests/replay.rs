// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): the step counter, the cancel poll and the replay of a
//! recorded stop.
//!
//! A stop that a cancel causes is not deterministic, so each test records one,
//! then reruns the same application on a fresh `Exec` with `StopAtStep` at the
//! recorded step and requires the same stop record. The only step counts
//! these tests read are the recorded ones fed back to the replay.

mod support;

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use filament_eval::{
    Admission, Body, BodyFactory, BodyFailure, ChildRequest, Evaluation, Exec, FamilyOutcome,
    LiveContext, Registry, Resume, SessionLimits, StopAtStep, Transition,
};
use filament_exact::{Cancel, CancelCause, NodeKey, Outcome, Stop};
use ix_trace_rs::trace;
use support::{
    bounds, bounds_with, count, exec, host_a, int, int_signature, ranged, root_site, site, Counts,
    Echo, Finish, Relay, Toy,
};

/// What a tripping body does.
#[derive(Clone, Copy)]
enum Mode {
    /// Trips at its start, then requests `COUNT(2)`: the cancel is observed at
    /// the callee's first dispatch.
    Nested,
    /// Requests `COUNT(1)`, trips when the child returns and yields: the
    /// cancel is observed at the parent's next resume.
    ParentResumed,
    /// Requests itself `depth` times in tail position and trips at the last
    /// request: the cancel is observed at the next callee's first dispatch.
    TailRecursive { depth: usize },
    /// Runs a nested application to its end, then ends with a stop of its own
    /// in the same resume: the stop belongs to this resume, not to the nested
    /// application's last dispatch.
    SelfStopAfterNested,
}

struct Tripper {
    mode: Mode,
    cancel: Cancel,
    cause: CancelCause,
    began: Arc<AtomicUsize>,
    counts: Counts,
}

impl BodyFactory for Tripper {
    fn begin(&self) -> Box<dyn Body> {
        let ordinal = self.began.fetch_add(1, Ordering::SeqCst);
        self.counts.record_begin();
        Box::new(TripperBody {
            mode: self.mode,
            cancel: self.cancel.clone(),
            cause: self.cause,
            ordinal,
            counts: self.counts.clone(),
            resumed: 0,
        })
    }
}

struct TripperBody {
    mode: Mode,
    cancel: Cancel,
    cause: CancelCause,
    ordinal: usize,
    counts: Counts,
    resumed: usize,
}

impl Body for TripperBody {
    fn resume(
        &mut self,
        input: Resume,
        context: &mut LiveContext,
        exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        self.resumed += 1;
        self.counts.record_resume();
        match (self.mode, input) {
            (Mode::SelfStopAfterNested, Resume::Start(_)) => {
                let mut inner = Registry::new(Toy::default());
                assert_eq!(
                    inner.register(ranged(), &int_signature(), Echo),
                    Admission::Accepted
                );
                let nested = inner
                    .begin_call(ranged(), vec![int(1)], context.nested(), &(), exec)
                    .map_err(|_| {
                        BodyFailure::Fault(filament_semantic_value::catalog::InternalFault::new(
                            "test",
                            "nested-not-admitted",
                        ))
                    })?
                    .run()
                    .map_err(|_| {
                        BodyFailure::Fault(filament_semantic_value::catalog::InternalFault::new(
                            "test",
                            "nested-failed",
                        ))
                    })?;
                context.reach(nested.peak_live_occurrences);
                if !matches!(
                    nested.outcome,
                    FamilyOutcome::Evaluated(Outcome::Completed(_))
                ) {
                    return Ok(Transition::Done(nested));
                }
                Ok(Transition::Done(Evaluation {
                    outcome: FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled {
                        cause: self.cause,
                    })),
                    location: Some(root_site(&host_a())),
                    losses: Vec::new(),
                    stop: None,
                    peak_live_occurrences: 0,
                }))
            }
            (Mode::Nested, Resume::Start(_)) => {
                self.cancel.cancel(self.cause);
                Ok(Transition::Call(ChildRequest {
                    callee: count(),
                    arguments: vec![int(2)],
                    site: site(),
                }))
            }
            (Mode::ParentResumed, Resume::Start(_)) => Ok(Transition::Call(ChildRequest {
                callee: count(),
                arguments: vec![int(1)],
                site: site(),
            })),
            (Mode::ParentResumed, Resume::Child(_)) => {
                self.cancel.cancel(self.cause);
                Ok(Transition::Continue)
            }
            (Mode::TailRecursive { depth }, Resume::Start(arguments)) => {
                if self.ordinal == depth {
                    self.cancel.cancel(self.cause);
                }
                Ok(Transition::Call(ChildRequest {
                    callee: host_a(),
                    arguments: support::dups(&arguments),
                    site: site(),
                }))
            }
            (_, Resume::Child(child)) => Ok(Transition::Done(*child)),
            (_, Resume::Again) => Ok(Transition::Call(ChildRequest {
                callee: count(),
                arguments: vec![int(1)],
                site: site(),
            })),
        }
    }
}

/// The recorded run of `mode` under a cancel with `cause`, and its counts.
fn record(mode: Mode, cause: CancelCause) -> (Evaluation, usize) {
    let cancel = Cancel::new();
    let counts = Counts::default();
    let mut registry = Registry::new(Toy::default());
    let factory = Tripper {
        mode,
        cancel: cancel.clone(),
        cause,
        began: Arc::new(AtomicUsize::new(0)),
        counts: counts.clone(),
    };
    assert_eq!(
        registry.register(host_a(), &int_signature(), factory),
        Admission::Accepted
    );
    let observing = bounds_with(cancel);
    let mut run = exec(&observing);
    let evaluation = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted root")
        .run()
        .expect("a cancelled dispatch is an evaluation");
    (evaluation, counts.begun())
}

/// The replay of `recorded`: the same application, nothing tripped, stopped by
/// `StopAtStep` at the recorded step.
fn replay(mode: Mode, cause: CancelCause, recorded: &Evaluation) -> (Evaluation, usize) {
    let counts = Counts::default();
    let mut registry = Registry::new(Toy::default());
    let factory = Tripper {
        mode,
        // A handle the body trips but the bounds do not observe: only the
        // injected stop can end the replay.
        cancel: Cancel::new(),
        cause,
        began: Arc::new(AtomicUsize::new(0)),
        counts: counts.clone(),
    };
    assert_eq!(
        registry.register(host_a(), &int_signature(), factory),
        Admission::Accepted
    );
    let unobserving = bounds();
    let step = NonZeroU64::new(recorded.stop.as_ref().expect("a record").steps)
        .expect("a recorded stop belongs to a dispatch");
    let mut run = exec(&unobserving).stopping_at(StopAtStep { step, cause });
    let evaluation = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted root")
        .run()
        .expect("an injected stop is an evaluation");
    (evaluation, counts.begun())
}

fn cancelled(evaluation: &Evaluation) -> Option<CancelCause> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { cause })) => Some(*cause),
        _ => None,
    }
}

fn assert_replays(mode: Mode, cause: CancelCause) {
    let (recorded, recorded_begun) = record(mode, cause);
    assert_eq!(cancelled(&recorded), Some(cause), "the cause is unchanged");
    let canonical = recorded
        .stop
        .as_ref()
        .and_then(|record| record.canonical.as_ref())
        .expect("a cancellation carries its canonical record");
    assert!(
        !canonical.call_stack.is_empty()
            && canonical
                .call_stack
                .iter()
                .all(|frame| frame.callee != "<unrendered-frame>"),
        "a tripped handle still names every frame"
    );
    let (replayed, replayed_begun) = replay(mode, cause, &recorded);
    assert_eq!(cancelled(&replayed), Some(cause));
    assert_eq!(
        replayed.stop, recorded.stop,
        "the stop record is reproduced"
    );
    assert_eq!(replayed.location, recorded.location);
    assert_eq!(
        replayed_begun, recorded_begun,
        "the stopped dispatch began no body in either run"
    );
}

#[trace("TC-009", "FR-020-AC-1")]
#[test]
fn a_cancel_in_a_nested_call_replays_to_an_equal_stop_record() {
    assert_replays(Mode::Nested, CancelCause::Requested);
}

#[trace("TC-009", "FR-020-AC-1")]
#[test]
fn a_cancel_in_a_resumed_parent_replays_to_an_equal_stop_record() {
    assert_replays(Mode::ParentResumed, CancelCause::Requested);
}

#[trace("TC-009", "FR-020-AC-1")]
#[test]
fn a_cancel_in_a_tail_call_replays_to_an_equal_stop_record() {
    assert_replays(Mode::TailRecursive { depth: 3 }, CancelCause::Requested);
}

#[trace("TC-009", "FR-020-AC-1")]
#[test]
fn a_host_stop_after_a_nested_session_replays_at_its_own_resume() {
    assert_replays(Mode::SelfStopAfterNested, CancelCause::Requested);
}

#[trace("TC-009", "FR-020-AC-3")]
#[test]
fn a_tail_call_cancel_reports_each_cause_unchanged_at_the_next_dispatch() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let (recorded, _) = record(Mode::TailRecursive { depth: 4 }, cause);
        assert_eq!(
            cancelled(&recorded),
            Some(cause),
            "never a limit or a storage stop"
        );
    }
}

#[trace("TC-009", "FR-020-AC-2")]
#[test]
fn stop_at_step_one_stops_before_the_first_effect() {
    let counts = Counts::default();
    let mut registry = Registry::new(Toy::default());
    assert_eq!(
        registry.register(
            host_a(),
            &int_signature(),
            support::Relay {
                target: count(),
                finish: Finish::Direct,
                counts: counts.clone(),
            }
        ),
        Admission::Accepted
    );
    let unobserving = bounds();
    let mut run = exec(&unobserving).stopping_at(StopAtStep {
        step: NonZeroU64::new(1).expect("one"),
        cause: CancelCause::Deadline,
    });
    let evaluation = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted root")
        .run()
        .expect("an injected stop is an evaluation");
    assert_eq!(cancelled(&evaluation), Some(CancelCause::Deadline));
    assert_eq!(evaluation.location, Some(root_site(&host_a())));
    assert_eq!(counts.resumed(), 0, "the root body never resumed");
    assert_eq!(evaluation.stop.expect("a record").steps, 1);
}

#[trace("TC-009", "FR-020-AC-2")]
#[test]
fn a_cancel_before_the_first_dispatch_reports_step_one_and_replays_with_step_one() {
    let cancel = Cancel::new();
    let mut registry = Registry::new(Toy::default());
    let relay = Relay {
        target: count(),
        finish: Finish::Direct,
        counts: Counts::default(),
    };
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay),
        Admission::Accepted
    );
    let observing = bounds_with(cancel.clone());
    let mut run = exec(&observing);
    let session = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted root");
    cancel.cancel(CancelCause::Requested);
    let recorded = session
        .run()
        .expect("a cancelled dispatch is an evaluation");
    assert_eq!(cancelled(&recorded), Some(CancelCause::Requested));
    let record = recorded.stop.as_ref().expect("a record");
    assert_eq!(record.steps, 1, "no stop reports step 0");

    let mut registry = Registry::new(Toy::default());
    let relay = Relay {
        target: count(),
        finish: Finish::Direct,
        counts: Counts::default(),
    };
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay),
        Admission::Accepted
    );
    let unobserving = bounds();
    let mut run = exec(&unobserving).stopping_at(StopAtStep {
        step: NonZeroU64::new(record.steps).expect("one"),
        cause: CancelCause::Requested,
    });
    let replayed = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted root")
        .run()
        .expect("an injected stop is an evaluation");
    assert_eq!(replayed.stop, recorded.stop);
    assert_eq!(replayed.location, recorded.location);
}

#[allow(dead_code)]
fn unused(_: &NodeKey) {}
