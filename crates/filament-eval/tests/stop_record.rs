// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): the stop record and the frame stack.

mod support;

use filament_eval::{Evaluation, MAX_STACK_FRAMES, Registry, SessionLimits};
use ix_trace_rs::trace;
use support::{Toy, bounds, count, exec, int, native_nested_over, recursive_undefined};

fn record_of(evaluation: &Evaluation) -> &filament_exact::StopRecord {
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

#[trace("TC-009", "FR-020-AC-5", "FR-286-AC-5")]
#[test]
fn the_canonical_call_stack_is_capped_at_its_frame_limit() {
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
    assert_eq!(record.call_stack.len(), MAX_STACK_FRAMES);
    let recursive_name = recursive_undefined()
        .to_identity_text(&bounds(), &support::workspace())
        .expect("the recursive key renders")
        .as_str()
        .to_owned();
    assert!(
        record
            .call_stack
            .iter()
            .all(|frame| frame.callee == recursive_name)
    );
}

#[trace("TC-009", "FR-020-AC-5", "FR-286-AC-5")]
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
    assert_eq!(record.call_stack.len(), 4);
}

#[trace("TC-009", "FR-020-AC-5", "FR-286-AC-5")]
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
        record.call_stack.len(),
        3,
        "no frame of the dropped session remains"
    );
}

/// The canonical call stack lists the outer frames first.
#[trace("TC-009", "FR-020-AC-5", "FR-286-AC-5")]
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
    let outermost = record
        .call_stack
        .first()
        .expect("the outer frame is listed");
    let expected_name = native_nested_over()
        .to_identity_text(&bounds(), &support::workspace())
        .expect("the outer key renders");
    assert_eq!(outermost.callee, expected_name.as_str());
}
