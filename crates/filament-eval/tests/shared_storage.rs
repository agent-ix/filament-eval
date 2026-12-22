// SPDX-License-Identifier: AGPL-3.0-or-later
//! Caller-owned storage is one ledger across evaluator contexts.

#[path = "support/term.rs"]
mod term;

use filament_eval::Exec;
use filament_exact::{Needed, PhysicalStop, Stop, StorageBudget, StorageClass};
use ix_trace_rs::trace;
use term::NO_ORIGINS;

#[trace("FR-020-AC-12")]
#[test]
fn pending_storage_uses_the_callers_shared_ledger() {
    let bounds = term::bounds();
    let storage = StorageBudget::new(StorageClass::Builder, 10);
    let first = Exec::new_with_storage(&bounds, &NO_ORIGINS, storage.clone());
    let second = Exec::new_with_storage(&bounds, &NO_ORIGINS, storage.clone());

    let held = first.builder().reserve(6).expect("first owner reserves");
    let stop = second
        .pending()
        .reserve(5)
        .expect_err("pending storage shares the caller's builder ledger");

    assert!(matches!(
        stop,
        Stop::Physical(PhysicalStop::WorkspaceLimit {
            class: StorageClass::Builder,
            bound: 10,
            requested: Needed::Exact(11),
        })
    ));
    assert_eq!(storage.live(), 6);
    drop(held);
    assert_eq!(storage.live(), 0);
}
