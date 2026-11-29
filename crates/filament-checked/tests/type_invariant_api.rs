// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's checked type-invariant record boundary.

use filament_checked::key::DeclarationKey;
use filament_checked::model::type_invariant::{CheckedTypeInvariant, TypeSlot};
use filament_checked::node::CheckedNode;
use filament_exact::ValueType;
use ix_trace_rs::trace;

fn type_slot_variants(slot: TypeSlot) -> TypeSlot {
    match slot {
        TypeSlot::Composite(node) => TypeSlot::Composite(node),
        TypeSlot::Object(object) => TypeSlot::Object(object),
    }
}

fn invariant_readers<'a>(
    invariant: &'a CheckedTypeInvariant,
    slot: TypeSlot,
) -> (
    &'a DeclarationKey,
    &'a DeclarationKey,
    bool,
    &'a [(String, ValueType)],
    CheckedNode<'a>,
    usize,
) {
    (
        invariant.clause(),
        invariant.owner(),
        invariant.applies_to(slot),
        invariant.parameters(),
        invariant.body(),
        invariant.slots(),
    )
}

#[trace("FR-400-AC-5")]
#[test]
fn checked_type_invariant_record_is_readable_from_provider() {
    let _type_slot_variants: fn(TypeSlot) -> TypeSlot = type_slot_variants;
    let _invariant_readers: for<'a> fn(
        &'a CheckedTypeInvariant,
        TypeSlot,
    ) -> (
        &'a DeclarationKey,
        &'a DeclarationKey,
        bool,
        &'a [(String, ValueType)],
        CheckedNode<'a>,
        usize,
    ) = invariant_readers;
}
