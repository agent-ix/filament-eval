// SPDX-License-Identifier: AGPL-3.0-or-later
//! Caller-owned storage is one ledger across evaluator contexts.

#[path = "support/term.rs"]
mod term;

use filament_eval::Exec;
use filament_exact::{StorageBudget, StorageClass};
use term::NO_ORIGINS;

#[test]
fn executions_built_from_one_budget_exhaust_it_together() {
    let bounds = term::bounds();
    let storage = StorageBudget::new(StorageClass::Builder, 10);
    let first = Exec::new_with_storage(&bounds, &NO_ORIGINS, storage.clone());
    let second = Exec::new_with_storage(&bounds, &NO_ORIGINS, storage.clone());

    let held = first.builder().reserve(6).expect("first owner reserves");
    let stop = second
        .builder()
        .reserve(5)
        .expect_err("the second owner shares the first ledger");

    assert!(matches!(stop, filament_exact::Stop::Physical(_)));
    assert_eq!(storage.live(), 6);
    drop(held);
    assert_eq!(storage.live(), 0);
}
