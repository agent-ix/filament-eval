// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's selected domain-package identity value.

use filament_checked::model::domain_package::DomainPackageRef;
use ix_trace_rs::trace;

#[trace("FR-400-AC-5")]
#[test]
fn domain_package_ref_is_a_public_identity_value() {
    let selected = DomainPackageRef {
        identity: "test/orders".to_owned(),
    };
    let same = selected.clone();

    assert_eq!(selected, same);
    assert_eq!(selected.identity, "test/orders");
}
