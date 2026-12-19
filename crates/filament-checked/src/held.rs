// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bytes one bounded copy holds at once.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;
use filament_exact::{
    Bounds, Integer, Needed, PhysicalStop, Stop, StorageBudget, StorageLease, Value, ValueType,
};
use ix_trace_rs::implements;

/// One lease that covers every byte a copy has made so far, so the live
/// total is their sum. Dropping it at the end of the operation releases them.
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

    /// A copy of `ty` whose descriptor is reserved before it is made and then
    /// held with the rest of the copy.
    pub(crate) fn held_type(&mut self, ty: &ValueType) -> Result<ValueType, Stop> {
        self.grow(size_of::<ValueType>())?;
        self.value_type(ty)
    }

    /// Reserve the inline size of a descriptor and the bytes of the integers
    /// it holds, before the descriptor is copied.
    pub(crate) fn descriptor<T>(&mut self, integers: &[&Integer]) -> Result<(), Stop> {
        let mut bytes = size_of::<T>();
        for integer in integers {
            let integer =
                usize::try_from(integer.magnitude_bits().div_ceil(8)).unwrap_or(usize::MAX);
            bytes = bytes.saturating_add(integer);
        }
        self.grow(bytes)
    }

    /// A copy of `value`, the bytes it retains reserved first.
    pub(crate) fn value(&mut self, value: &Value) -> Result<Value, Stop> {
        let retained = value.checked_retained_bytes(self.bounds, self.storage)?;
        self.grow(retained)?;
        value.checked_copy(self.bounds, self.storage)
    }

    pub(crate) fn bounds(&self) -> &'a Bounds {
        self.bounds
    }

    pub(crate) fn storage(&self) -> &'a StorageBudget {
        self.storage
    }
}
