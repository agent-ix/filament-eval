// SPDX-License-Identifier: AGPL-3.0-or-later
//! Generous kernel bounds and storage for fixture construction.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use filament_exact::{
    Bounds, Cancel, PhysicalStop, Stop, StorageBudget, StorageClass, ValueLimits,
};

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

/// A role with the given spelling.
pub fn role(name: &str) -> filament_exact::Role {
    filament_exact::Role::construct(name.into(), &bounds(), &storage()).expect("a role")
}

/// An origin with the given role spelling and ordinal.
pub fn origin(role_name: &str, ordinal: u64) -> filament_exact::Origin {
    filament_exact::Origin::construct(role(role_name), ordinal, &bounds(), &storage())
        .expect("an origin")
}

/// A lexical identifier.
pub fn identifier(text: &str) -> filament_exact::Identifier {
    filament_exact::Identifier::construct(text.to_owned(), &bounds(), &storage())
        .expect("a valid identifier")
}

/// An integer interval `[low, high]`.
pub fn interval(low: i64, high: i64) -> filament_exact::IntegerInterval {
    filament_exact::IntegerInterval::construct(
        filament_exact::Integer::from(low),
        filament_exact::Integer::from(high),
        &bounds(),
        &storage(),
    )
    .expect("a non-empty interval")
}

/// The rational `value / 1`.
pub fn rational(value: i64) -> filament_exact::Rational {
    filament_exact::Rational::from_parts(
        &filament_exact::Integer::from(value),
        &filament_exact::Integer::from(1_i64),
        &bounds(),
        &storage(),
    )
    .expect("a rational")
}

/// Generous bounds under a cancellation handle the test controls.
pub fn bounds_with(cancel: &Cancel) -> Bounds {
    Bounds::new(limits(), cancel.clone())
}

/// A workspace owner with a fixed live byte bound.
pub fn storage_of(bound: u64) -> StorageBudget {
    StorageBudget::new(StorageClass::Workspace, bound)
}

/// Sweep the storage bound upward: every refusal is a workspace limit that
/// leaves nothing leased, and the bound that finally admits the copy
/// reproduces its source.
pub fn denied_until_it_fits<T>(
    copy: impl Fn(&StorageBudget) -> Result<T, Stop>,
    same: impl Fn(&T) -> bool,
) -> u64 {
    for bound in 0..1 << 16 {
        let storage = storage_of(bound);
        match copy(&storage) {
            Ok(copied) => {
                assert!(bound > 0, "some bound below the need denied the copy");
                assert!(same(&copied));
                assert_eq!(storage.live(), 0);
                return bound;
            }
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => {}
            Err(other) => panic!("expected a workspace limit, got {other:?}"),
        }
        assert_eq!(storage.live(), 0, "a denial retains no bytes");
    }
    panic!("no bound up to 64 KiB admitted the copy");
}

/// The smallest storage bound under which `run` completes, by bisection.
pub fn admitting_bound<T>(run: impl Fn(&StorageBudget) -> Result<T, Stop>) -> u64 {
    let denied = |bound: u64| {
        let storage = storage_of(bound);
        let result = run(&storage);
        assert_eq!(storage.live(), 0, "bound {bound} retains no bytes");
        match result {
            Ok(_) => false,
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => true,
            Err(other) => panic!("expected a workspace limit, got {other:?}"),
        }
    };
    let (mut low, mut high) = (0, 1_u64 << 26);
    assert!(!denied(high), "the operation fits 64 MiB");
    while low < high {
        let middle = low + (high - low) / 2;
        if denied(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}
