// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): the stop record and the frame stack.

mod support;

use filament_eval::{Evaluation, Registry, SessionLimits, MAX_STACK_FRAMES};
use ix_trace_rs::trace;
use support::{bounds, count, exec, int, native_nested_over, recursive_undefined, Toy};

fn record_of(evaluation: &Evaluation) -> &filament_eval::StopRecord {
    evaluation
        .stop
        .as_deref()
        .expect("a stopped evaluation carries a record")
}

#[trace("TC-009", "FR-020-AC-5")]
#[test]
fn an_unresolved_origin_gives_no_location() {
    let b = bounds();
    let mut run = exec(&b);
    let mut registry = Registry::new(Toy::default());
    let stopped = registry
        .begin_call(
            recursive_undefined(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("an undefined body is an evaluation");
    assert_eq!(record_of(&stopped).location, None);
}

#[trace("TC-009", "FR-020-AC-5")]
#[test]
fn frames_are_capped_with_the_full_depth_reported() {
    let b = bounds();
    let mut run = exec(&b);
    let mut registry = Registry::new(Toy::default());
    let stopped = registry
        .begin_call(
            recursive_undefined(),
            vec![int(300)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("an undefined body is an evaluation");
    let record = record_of(&stopped);
    assert_eq!(record.frames.len(), MAX_STACK_FRAMES);
    assert_eq!(record.depth, 299, "depth is not capped");
    assert!(record
        .frames
        .iter()
        .all(|frame| frame.callee.as_ref() == Some(&recursive_undefined())));
}

#[trace("TC-009", "FR-020-AC-5")]
#[test]
fn the_frame_stack_returns_to_its_starting_height_after_a_terminal_result() {
    let b = bounds();
    let mut run = exec(&b);
    let mut registry = Registry::new(Toy::default());
    // A completed application leaves nothing behind.
    registry
        .begin_call(
            count(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("completes");
    // A stopped application's record reads only its own frames.
    let stopped = registry
        .begin_call(
            recursive_undefined(),
            vec![int(4)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("an undefined body is an evaluation");
    let record = record_of(&stopped);
    assert_eq!(record.frames.len(), 4);
    assert_eq!(record.depth, 3);
}

#[trace("TC-009", "FR-020-AC-5")]
#[test]
fn the_frame_stack_returns_to_its_starting_height_when_a_session_is_dropped() {
    let b = bounds();
    let mut run = exec(&b);
    let mut registry = Registry::new(Toy::default());
    {
        let mut session = registry
            .begin_call(
                count(),
                vec![int(5)],
                SessionLimits::default(),
                &(),
                &mut run,
            )
            .expect("admitted");
        for _ in 0..4 {
            match session.step() {
                filament_eval::Progress::Runnable(next) => session = next,
                filament_eval::Progress::Terminal(_) => panic!("the call outlives four steps"),
            }
        }
        drop(session);
    }
    let stopped = registry
        .begin_call(
            recursive_undefined(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("an undefined body is an evaluation");
    let record = record_of(&stopped);
    assert_eq!(
        record.frames.len(),
        3,
        "no frame of the dropped session remains"
    );
    assert_eq!(record.depth, 2);
}

/// The outer frames are listed, and the depth counts the frame the outer body
/// holds open inside the transition that begins the nested session.
#[trace("TC-009", "FR-020-AC-5")]
#[test]
fn a_stop_inside_a_nested_session_lists_the_outer_frames() {
    let b = bounds();
    let mut run = exec(&b);
    let mut registry = Registry::new(Toy::default());
    let stopped = registry
        .begin_call(
            native_nested_over(),
            vec![int(0), int(0)],
            SessionLimits {
                live_occurrences: 10,
                held: 0,
                held_frames: 0,
            },
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("a live-occurrence stop is an evaluation");
    let record = record_of(&stopped);
    let outermost = record.frames.last().expect("the outer frame is listed");
    assert_eq!(outermost.callee.as_ref(), Some(&native_nested_over()));
    assert_eq!(
        record.depth, 1,
        "the outer body's open frame is above the selected frame"
    );
}

/// A semantic refusal still has a located record (depth, frames, dispatch) but
/// no FR-286 canonical stop: it has no FR-286 cause.
#[trace("TC-009", "FR-020-AC-5", "FR-286-AC-5")]
#[test]
fn an_undefined_outcome_keeps_its_record_without_a_canonical_stop() {
    let b = bounds();
    let mut run = exec(&b);
    let mut registry = Registry::new(Toy::default());
    let undefined = registry
        .begin_call(
            recursive_undefined(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut run,
        )
        .expect("admitted")
        .run()
        .expect("an undefined body is an evaluation");
    assert!(record_of(&undefined).canonical.is_none());
}
