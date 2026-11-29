// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-4's public checked expression names.

use filament_checked::node::{CheckedBody, Node, NodeId, Slot};
use ix_trace_rs::trace;

#[trace("FR-400-AC-4")]
#[test]
fn checked_expression_terms_are_available_from_the_provider_crate() {
    let _ = core::mem::size_of::<CheckedBody>();
    let _ = core::mem::size_of::<Node>();
    let _ = core::mem::size_of::<NodeId>();
    let _ = core::mem::size_of::<Slot>();
}
