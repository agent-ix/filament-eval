// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-012 (TC-004): the call depth an evaluation reports.

mod support;

use std::num::NonZeroU64;

use filament_eval::{Admission, Evaluation, Registry, SessionLimits, StopAtStep};
use filament_exact::CancelCause;
use ix_trace_rs::trace;
use support::{
    Counts, Echo, Finish, Relay, Toy, boom, bounds, completed_depth, count, exec, host_a, host_b,
    int, int_signature, ranged, recursive_undefined,
};

/// The depth a stopped evaluation reports: callers above the originating frame.
fn reports_depth(evaluation: &Evaluation, depth: u32) -> bool {
    evaluation
        .stop
        .as_ref()
        .expect("a stop record")
        .call_stack
        .len()
        .saturating_sub(1)
        == depth as usize
}

#[trace("TC-004", "FR-012-AC-1")]
#[test]
fn a_completed_call_reports_depth_zero() {
    let mut registry = Registry::new(Toy::default());
    let b = bounds();
    let mut fuel = exec(&b);
    let done = registry
        .begin_call(
            count(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert!(done.stop.is_none() && done.location.is_none(), "{done:?}");
}

#[trace("TC-004", "FR-012-AC-1")]
#[test]
fn a_root_completed_outcome_is_normalized_to_zero() {
    let mut registry = Registry::new(Toy::default());
    let b = bounds();
    let mut fuel = exec(&b);
    let done = registry
        .begin_call(
            completed_depth(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert!(done.stop.is_none() && done.location.is_none(), "{done:?}");
}

#[trace("TC-004", "FR-012-AC-2")]
#[test]
fn a_relayed_undefined_reports_the_frames_above_the_selected_call() {
    let mut registry = Registry::new(Toy::default());
    for (callable, target) in [(host_a(), host_b()), (host_b(), boom())] {
        assert_eq!(
            registry.register(
                callable,
                &int_signature(),
                Relay {
                    target,
                    finish: Finish::Direct,
                    counts: Counts::default(),
                },
            ),
            Admission::Accepted
        );
    }
    for (callable, depth) in [(boom(), 0), (host_b(), 1), (host_a(), 2)] {
        let b = bounds();
        let mut fuel = exec(&b);
        let stopped = registry
            .begin_call(
                callable,
                vec![int(1)],
                SessionLimits::default(),
                &(),
                &mut fuel,
            )
            .expect("admitted call")
            .run()
            .expect("an undefined outcome is an evaluation");
        assert!(reports_depth(&stopped, depth), "{stopped:?}");
    }
}

#[trace("TC-004", "FR-012-AC-3")]
#[test]
fn a_recursive_undefined_reports_its_depth_at_one_location() {
    let mut registry = Registry::new(Toy::default());
    for (argument, depth) in [(1, 0), (2, 1), (3, 2)] {
        let b = bounds();
        let mut fuel = exec(&b);
        let evaluation = registry
            .begin_call(
                recursive_undefined(),
                vec![int(argument)],
                SessionLimits::default(),
                &(),
                &mut fuel,
            )
            .expect("admitted call")
            .run()
            .expect("undefined is an evaluation");
        assert!(reports_depth(&evaluation, depth), "{evaluation:?}");
        assert_eq!(evaluation.location, Some(support::site()));
    }

    let b = bounds();
    let mut fuel = exec(&b);
    let expression = registry
        .begin_expression(
            support::Expression::Apply {
                callee: recursive_undefined(),
                argument: 1,
            },
            Vec::new(),
            SessionLimits::default(),
            &(),
            &mut fuel,
        )
        .expect("admitted expression")
        .run()
        .expect("undefined is an evaluation");
    assert!(reports_depth(&expression, 1), "{expression:?}");
}
#[trace("TC-004", "FR-012-AC-4")]
#[test]
fn a_stopped_dispatch_reports_the_calling_frames_depth() {
    let mut registry = Registry::new(Toy::default());
    for (callable, target) in [(host_a(), host_b()), (host_b(), ranged())] {
        assert_eq!(
            registry.register(
                callable,
                &int_signature(),
                Relay {
                    target,
                    finish: Finish::Direct,
                    counts: Counts::default(),
                },
            ),
            Admission::Accepted
        );
    }
    assert_eq!(
        registry.register(ranged(), &int_signature(), Echo),
        Admission::Accepted
    );
    // A cancellation injected before dispatch `step` stops the frame that
    // dispatch belongs to: the root at step 1, the innermost host at step 3.
    for (step, depth) in [(1, 0), (3, 2)] {
        let b = bounds();
        let mut run = exec(&b).stopping_at(StopAtStep {
            step: NonZeroU64::new(step).expect("a dispatch number"),
            cause: CancelCause::Requested,
        });
        let stopped = registry
            .begin_call(
                host_a(),
                vec![int(1)],
                SessionLimits::default(),
                &(),
                &mut run,
            )
            .expect("admitted call")
            .run()
            .expect("a stop is an evaluation");
        assert!(reports_depth(&stopped, depth), "{stopped:?}");
    }
}
