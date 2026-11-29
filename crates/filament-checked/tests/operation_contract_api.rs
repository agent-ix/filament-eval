// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-7's operation contract reader surface.

use filament_checked::model::domain_package::OperationEffect;
use filament_checked::model::operation::{OperationDeclaration, OperationLookup, OperationTable};
use ix_trace_rs::trace;

#[trace("FR-400-AC-7")]
#[test]
fn operation_contract_terms_are_available_from_the_provider_crate() {
    let _ = core::mem::size_of::<OperationEffect>();
    let _ = core::mem::size_of::<OperationDeclaration>();
    let _ = core::mem::size_of::<OperationTable>();
    let _ = core::mem::size_of::<OperationLookup<'static>>();
}
