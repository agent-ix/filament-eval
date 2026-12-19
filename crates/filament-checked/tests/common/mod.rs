// SPDX-License-Identifier: AGPL-3.0-or-later
//! Generous kernel bounds and storage for fixture construction.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use filament_exact::{Bounds, Cancel, StorageBudget, StorageClass, ValueLimits};

/// Value limits that no fixture reaches.
pub fn limits() -> ValueLimits {
    let limit = u64::MAX / 2;
    ValueLimits {
        integer_bits: limit,
        decimal_digits: limit,
        scale_expansion: limit,
        text_input_bytes: limit,
        text_scalars: limit,
        normalized_scalars: limit,
        unit_edges: limit,
        value_occurrences: limit,
    }
}

/// Generous bounds with a fresh cancellation handle.
pub fn bounds() -> Bounds {
    Bounds::new(limits(), Cancel::new())
}

/// A generous workspace owner for fixture construction.
pub fn storage() -> StorageBudget {
    StorageBudget::new(StorageClass::Workspace, u64::MAX / 2)
}

/// A root effective id for the declaration `package`/`node`.
pub fn effective(package: &str, node: &str) -> filament_exact::EffectiveId {
    let (bounds, storage) = (bounds(), storage());
    filament_exact::EffectiveId::construct(
        None,
        filament_exact::OriginalDeclarationKey::construct(
            package.into(),
            node.into(),
            &bounds,
            &storage,
        )
        .expect("an original declaration key"),
        &bounds,
        &storage,
    )
    .expect("an effective id")
}

/// A node key with one text segment.
pub fn node_key(package: &str, segment: &str, ordinal: u64) -> filament_exact::NodeKey {
    filament_exact::NodeKey::construct(
        package.into(),
        vec![filament_exact::PathSegment::Text(segment.into())],
        ordinal,
        &bounds(),
        &storage(),
    )
    .expect("a node key")
}
