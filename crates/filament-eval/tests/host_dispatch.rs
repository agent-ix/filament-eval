// SPDX-License-Identifier: AGPL-3.0-or-later
//! A host evaluator loop drives the execution's dispatch counter and frame
//! stack through the public API only.

mod support;

use core::num::NonZeroU64;

use filament_eval::{Exec, FrameRecord, StopAtStep, StorageLimits};
use filament_exact::{CancelCause, Stop};
use support::{bounds, NO_ORIGINS};

fn frame() -> FrameRecord {
    FrameRecord {
        callee: None,
        site: None,
    }
}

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
        stop,
        Stop::Cancelled {
            cause: CancelCause::Requested
        }
    ));
    let record = exec.stop_record(None);
    assert_eq!(record.steps, 3);
    assert_eq!(record.frames.len(), 2);
    assert_eq!(record.depth, 1);

    exec.pop_frame();
    exec.pop_frame();
    assert_eq!(exec.frame_height(), 0);
}
