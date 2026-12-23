// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bytes one bounded copy holds at once.
//!
//! The [`Held`] lease covers the containers, strings and arenas a copy builds
//! itself. A nested kernel copy (a value, a type, an interval) keeps its own
//! lease on the same budget for as long as it lives, so the live total is the
//! sum of both and nothing is charged twice.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;
use filament_exact::{
    Bounds, Needed, PhysicalStop, Stop, StorageBudget, StorageLease, Value, ValueType,
};
use ix_trace_rs::implements;

/// One lease that covers every container and string byte a copy has made so
/// far, so the live total of those is their sum. Dropping it at the end of the operation releases them.
pub(crate) struct Held<'a> {
    bounds: &'a Bounds,
    storage: &'a StorageBudget,
    lease: StorageLease,
}

impl<'a> Held<'a> {
    #[implements("FR-020-AC-8")]
    pub(crate) fn new(bounds: &'a Bounds, storage: &'a StorageBudget) -> Result<Self, Stop> {
        bounds.poll()?;
        Ok(Self {
            bounds,
            storage,
            lease: storage.reserve(0)?,
        })
    }

    pub(crate) fn poll(&self) -> Result<(), Stop> {
        self.bounds.poll()
    }

    /// Reserve `bytes` more before the growth they pay for is made.
    pub(crate) fn grow(&mut self, bytes: usize) -> Result<(), Stop> {
        self.poll()?;
        let capacity = Stop::Physical(PhysicalStop::Capacity {
            requested: Needed::Unrepresentable,
        });
        let bytes = u64::try_from(bytes).map_err(|_| capacity.clone())?;
        let total = self.lease.bytes().checked_add(bytes).ok_or(capacity)?;
        self.lease.resize(total)
    }

    /// An empty vector with room for `count` elements, reserved first.
    pub(crate) fn vector<T>(&mut self, count: usize) -> Result<Vec<T>, Stop> {
        let bytes = count.checked_mul(size_of::<T>()).ok_or_else(|| {
            Stop::Physical(PhysicalStop::Capacity {
                requested: Needed::Unrepresentable,
            })
        })?;
        self.grow(bytes)?;
        let mut values = Vec::new();
        values.try_reserve_exact(count).map_err(|_| {
            Stop::Physical(PhysicalStop::Allocation {
                requested_bytes: bytes,
            })
        })?;
        Ok(values)
    }

    /// Reserve the nodes a `BTreeMap` of `entries` takes before they are made,
    /// since the map allocates infallibly. A non-root node holds at least 5 of
    /// the 11 entries a node takes (B = 6), so `entries` need at most
    /// `ceil(entries / 5) + 1` nodes; each is charged at the size of a full
    /// internal node: 11 key-value slots, 12 child pointers and a 16-byte header.
    pub(crate) fn map_nodes<K, V>(&mut self, entries: usize) -> Result<(), Stop> {
        let node = 11 * size_of::<(K, V)>() + 12 * size_of::<usize>() + 16;
        let bytes = entries
            .div_ceil(5)
            .checked_add(1)
            .and_then(|nodes| nodes.checked_mul(node))
            .ok_or(Stop::Physical(PhysicalStop::Capacity {
                requested: Needed::Unrepresentable,
            }))?;
        self.grow(bytes)
    }

    pub(crate) fn text(&mut self, text: &str) -> Result<String, Stop> {
        self.grow(text.len())?;
        let mut copy = String::new();
        copy.try_reserve_exact(text.len()).map_err(|_| {
            Stop::Physical(PhysicalStop::Allocation {
                requested_bytes: text.len(),
            })
        })?;
        copy.push_str(text);
        Ok(copy)
    }

    pub(crate) fn texts(&mut self, texts: &[String]) -> Result<Vec<String>, Stop> {
        let mut copy = self.vector(texts.len())?;
        for text in texts {
            let text = self.text(text)?;
            copy.push(text);
        }
        Ok(copy)
    }

    pub(crate) fn value_type(&self, ty: &ValueType) -> Result<ValueType, Stop> {
        ty.checked_copy(self.bounds, self.storage)
    }

    /// A copy of `values`, its room reserved first.
    pub(crate) fn slice<T: Copy>(&mut self, values: &[T]) -> Result<Vec<T>, Stop> {
        let mut copy = self.vector(values.len())?;
        copy.extend_from_slice(values);
        Ok(copy)
    }

    /// A copy of `value`. Its bytes live in the copy's own lease, taken from
    /// the same storage budget, for as long as the copy lives.
    pub(crate) fn value(&self, value: &Value) -> Result<Value, Stop> {
        value.checked_copy(self.bounds, self.storage)
    }

    pub(crate) fn bounds(&self) -> &'a Bounds {
        self.bounds
    }

    pub(crate) fn storage(&self) -> &'a StorageBudget {
        self.storage
    }
}
