// SPDX-License-Identifier: AGPL-3.0-or-later
//! A host evaluator loop drives the execution's dispatch counter and frame
//! stack through the public API only.

mod support;

use core::num::NonZeroU64;

use filament_eval::{Exec, FrameRecord, StopAtStep, StorageLimits};
use filament_exact::{CancelCause, Stop};
use ix_trace_rs::trace;
use support::{NO_ORIGINS, bounds};

fn frame() -> FrameRecord {
    FrameRecord {
        callee: None,
        site: None,
    }
}

#[trace("TC-009", "FR-020-AC-2")]
#[test]
fn dispatches_number_from_one_and_the_step_stop_precedes_its_dispatch() {
    let b = bounds();
    let at = StopAtStep {
        step: NonZeroU64::new(3).expect("non-zero"),
        cause: CancelCause::Requested,
    };
    let mut exec = Exec::new(&b, &NO_ORIGINS, StorageLimits::default()).stopping_at(at);
    assert_eq!(exec.frame_height(), 0);

    exec.push_frame(frame());
    assert_eq!(exec.begin_dispatch().expect("first dispatch"), 1);
    exec.push_frame(frame());
    assert_eq!(exec.begin_dispatch().expect("second dispatch"), 2);
    assert_eq!(exec.frame_height(), 2);

    let stop = exec.begin_dispatch().expect_err("stops before dispatch 3");
    assert!(matches!(
        &stop,
        Stop::Cancelled {
            cause: CancelCause::Requested
        }
    ));
    let record = exec
        .stop_record(stop, None)
        .expect("stop record is representable");
    assert_eq!(record.steps.expect("a recorded dispatch"), 3);
    assert_eq!(record.call_stack.len(), 2);
    assert_eq!(record.call_stack.len().saturating_sub(1), 1);

    exec.pop_frame();
    exec.pop_frame();
    assert_eq!(exec.frame_height(), 0);
}

#[trace("TC-009", "FR-020-AC-1")]
#[test]
fn a_stop_after_a_nested_evaluation_is_attributed_to_the_restored_dispatch() {
    let b = bounds();
    let stop_at = |step| StopAtStep {
        step: NonZeroU64::new(step).expect("non-zero"),
        cause: CancelCause::Requested,
    };

    let mut run = Exec::new(&b, &NO_ORIGINS, StorageLimits::default());
    exec_dispatch_with_nested(&mut run);
    let recorded = run
        .stop_record(
            Stop::Cancelled {
                cause: CancelCause::Requested,
            },
            None,
        )
        .expect("stop record is representable");
    assert_eq!(recorded.steps.expect("a recorded dispatch"), 1);
    assert_eq!(recorded.call_stack.len(), 1);

    let mut replay = Exec::new(&b, &NO_ORIGINS, StorageLimits::default()).stopping_at(stop_at(1));
    replay.push_frame(frame());
    let stop = replay
        .begin_dispatch()
        .expect_err("stops before dispatch 1");
    assert_eq!(replay.stop_record(stop, None), Some(recorded));
}

fn exec_dispatch_with_nested(run: &mut Exec<'_>) {
    run.push_frame(frame());
    assert_eq!(run.begin_dispatch().expect("dispatch 1"), 1);
    run.push_frame(frame());
    assert_eq!(run.begin_dispatch().expect("nested dispatch 2"), 2);
    run.pop_frame();
    run.set_current_step(1);
}
