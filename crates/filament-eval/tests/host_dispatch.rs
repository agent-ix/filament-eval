// SPDX-License-Identifier: AGPL-3.0-or-later
//! A host evaluator loop drives the execution's dispatch counter and frame
//! stack through the public API only.

mod support;

use core::num::NonZeroU64;

use filament_eval::{Exec, FrameRecord, StopAtStep, StorageLimits};
use filament_exact::{CancelCause, LimitKind, Needed, SemanticStop, Stop, StopCause, Undefined};
use ix_trace_rs::trace;
use support::{bounds, NO_ORIGINS};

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
        stop,
        Stop::Cancelled {
            cause: CancelCause::Requested
        }
    ));
    let record = exec.stop_record(Some(&stop), None);
    let canonical = record
        .canonical
        .as_ref()
        .expect("a host cancel is canonical");
    assert_eq!(canonical.cause, StopCause::Cancelled);
    assert_eq!(canonical.steps, Some(3));
    assert_eq!(canonical.call_stack.len(), 2);
    assert_eq!(record.steps, 3);
    assert_eq!(record.frames.len(), 2);
    assert_eq!(record.depth, 1);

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
    let recorded = run.stop_record(None, None);
    assert_eq!(recorded.steps, 1);
    assert_eq!(recorded.frames.len(), 1);

    let mut replay = Exec::new(&b, &NO_ORIGINS, StorageLimits::default()).stopping_at(stop_at(1));
    replay.push_frame(frame());
    assert!(replay.begin_dispatch().is_err(), "stops before dispatch 1");
    assert_eq!(replay.stop_record(None, None), recorded);
}

fn exec_dispatch_with_nested(run: &mut Exec<'_>) {
    run.push_frame(frame());
    assert_eq!(run.begin_dispatch().expect("dispatch 1"), 1);
    run.push_frame(frame());
    assert_eq!(run.begin_dispatch().expect("nested dispatch 2"), 2);
    run.pop_frame();
    run.set_current_step(1);
}

/// A host's bound stop carries its canonical record; an undefined outcome and
/// a call with no stop keep their located record without one.
#[trace("TC-009", "FR-020-AC-5", "FR-286-AC-5")]
#[test]
fn a_host_stop_record_is_canonical_only_for_a_bound_or_interruption() {
    let b = bounds();
    let mut exec = Exec::new(&b, &NO_ORIGINS, StorageLimits::default());
    exec.push_frame(frame());

    let bound = Stop::ValueLimit {
        limit: LimitKind::IntegerBits,
        bound: 8,
        needed: Needed::from_size(9),
    };
    let record = exec.stop_record(Some(&bound), None);
    let canonical = record.canonical.expect("a bound stop is canonical");
    assert_eq!(canonical.cause, StopCause::ValueLimit);
    assert_eq!(canonical.bound, Some(8));

    let undefined = Stop::Semantic(SemanticStop::Undefined(Undefined::DivisionByZero));
    assert!(exec.stop_record(Some(&undefined), None).canonical.is_none());
    assert!(exec.stop_record(None, None).canonical.is_none());
}
