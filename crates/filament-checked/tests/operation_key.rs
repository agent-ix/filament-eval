// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's checked operation identity value.

use std::collections::{BTreeSet, HashSet};

mod common;

use filament_checked::key::DeclarationKey;
use filament_checked::model::operation::OperationKey;
use filament_exact::Identifier;
use ix_trace_rs::trace;

fn key(operation: &str) -> OperationKey {
    OperationKey {
        declaring: DeclarationKey {
            package: "pkg".to_owned(),
            node: "Model".to_owned(),
        },
        operation: Identifier::construct(
            operation.to_owned(),
            &common::bounds(),
            &common::storage(),
        )
        .expect("valid operation identifier"),
    }
}

#[trace("FR-400-AC-5")]
#[test]
fn operation_key_preserves_declaring_identity_and_operation_name() {
    let withdraw = key("withdraw");
    let same = key("withdraw");
    let deposit = key("deposit");

    assert_eq!(withdraw, same);
    assert_ne!(withdraw, deposit);
    assert_eq!(
        HashSet::from([withdraw.clone(), same.clone(), deposit.clone()]).len(),
        2
    );
    assert_eq!(
        BTreeSet::from([withdraw.clone(), deposit.clone()])
            .into_iter()
            .map(|key| key.operation.as_str().to_owned())
            .collect::<Vec<_>>(),
        ["deposit", "withdraw"]
    );
}
