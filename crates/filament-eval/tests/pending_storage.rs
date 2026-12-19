// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): pending storage held under a bound.
//!
//! Each test finds the least bound under which the application completes,
//! then requires a stop one byte below it that names the need as
//! `bound + 1`, and no live bytes left afterwards.

mod support;

use filament_eval::{
    CallFailure, Evaluation, FamilyOutcome, Registry, SessionLimits, StorageLimits,
};
use filament_exact::{Needed, Outcome, PhysicalStop, Stop, StorageClass};
use ix_trace_rs::trace;
use support::{bounds, count, int, recursive_undefined, Toy, NO_ORIGINS};

/// Run `count(depth)` with `pending_bytes` of pending storage; the result and
/// the pending bytes still live afterwards.
fn run(pending_bytes: u64, depth: u64) -> (Result<Evaluation, CallFailure>, u64) {
    let b = bounds();
    let mut exec = filament_eval::Exec::new(
        &b,
        &NO_ORIGINS,
        StorageLimits {
            pending_bytes,
            ..StorageLimits::default()
        },
    );
    let mut registry = Registry::new(Toy::default());
    let result = registry
        .begin_call(
            count(),
            vec![int(depth)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .and_then(filament_eval::Session::run);
    (result, exec.pending().live())
}

fn completed(result: &Result<Evaluation, CallFailure>) -> bool {
    matches!(
        result,
        Ok(Evaluation {
            outcome: FamilyOutcome::Evaluated(Outcome::Completed(_)),
            ..
        })
    )
}

/// The least bound at which `count(depth)` completes.
fn need(depth: u64) -> u64 {
    let (mut low, mut high) = (0_u64, 1 << 24);
    assert!(completed(&run(high, depth).0), "completes when roomy");
    while low < high {
        let middle = low + (high - low) / 2;
        if completed(&run(middle, depth).0) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

fn pending_denial(result: &Result<Evaluation, CallFailure>) -> (u64, Needed) {
    match result {
        Ok(Evaluation {
            outcome:
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Physical(
                    PhysicalStop::WorkspaceLimit {
                        class: StorageClass::Pending,
                        bound,
                        requested,
                    },
                ))),
            ..
        }) => (*bound, *requested),
        other => panic!("expected a pending-storage stop, got {other:?}"),
    }
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn suspended_tasks_complete_at_the_need_and_stop_one_byte_below() {
    let depth = 24;
    let bound = need(depth);
    let (at, live) = run(bound, depth);
    assert!(completed(&at));
    assert_eq!(live, 0, "no live bytes after completion");
    let (below, live) = run(bound - 1, depth);
    assert_eq!(
        pending_denial(&below),
        (bound - 1, Needed::Exact(bound)),
        "requested is bound + 1"
    );
    assert_eq!(live, 0, "no live bytes after a stop");
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_stop_by_an_undefined_body_leaves_no_live_bytes() {
    let b = bounds();
    let mut exec = support::exec(&b);
    let mut registry = Registry::new(Toy::default());
    let result = registry
        .begin_call(
            recursive_undefined(),
            vec![int(6)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .and_then(filament_eval::Session::run);
    assert!(result.is_ok());
    assert_eq!(exec.pending().live(), 0);
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_dropped_mid_run_session_leaves_no_live_bytes() {
    let b = bounds();
    let mut exec = support::exec(&b);
    let mut registry = Registry::new(Toy::default());
    {
        let mut session = registry
            .begin_call(
                count(),
                vec![int(8)],
                SessionLimits::default(),
                &(),
                &mut exec,
            )
            .expect("admitted");
        for _ in 0..6 {
            match session.step() {
                filament_eval::Progress::Runnable(next) => session = next,
                filament_eval::Progress::Terminal(_) => panic!("outlives six steps"),
            }
        }
        drop(session);
    }
    assert_eq!(exec.pending().live(), 0);
}
