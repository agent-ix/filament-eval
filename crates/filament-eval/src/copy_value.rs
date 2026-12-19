// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one owned copy of a kernel value.
//!
//! The kernel exposes `Value::checked_copy` only as a storage-boxed value that
//! cannot be unwrapped. Until the kernel exports an owned copy
//! (`Value::checked_clone(bounds, storage)`), this composition of each leaf's
//! public `checked_copy` with the shared-frame clones is the only place the
//! evaluator duplicates a value. Delete this module when that export lands.

use filament_exact::{Bounds, Stop, StorageBudget, Value};

/// An owned copy of `value`, admitted under the caller's bounds and storage.
pub(crate) fn copy_value(
    value: &Value,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<Value, Stop> {
    bounds.poll()?;
    Ok(match value {
        Value::UnavailableSequenceOccurrence => Value::UnavailableSequenceOccurrence,
        Value::Boolean(flag) => Value::Boolean(*flag),
        Value::Integer(number) => Value::Integer(number.checked_copy(bounds, storage)?),
        Value::Rational(number) => Value::Rational(number.checked_copy(bounds, storage)?),
        Value::Decimal(number) => Value::Decimal(number.checked_copy(bounds, storage)?),
        Value::Float(bits) => Value::Float(*bits),
        Value::Quantity(quantity) => Value::Quantity(quantity.checked_copy(bounds, storage)?),
        Value::Text(text) => Value::Text(text.checked_copy(bounds, storage)?),
        Value::String(text) => Value::String(text.clone()),
        Value::Bytes(bytes) => Value::Bytes(bytes.clone()),
        Value::JsonObject(object) => Value::JsonObject(object.checked_copy(bounds, storage)?),
        Value::ClockReference(place) => Value::ClockReference(place.checked_copy(bounds, storage)?),
        Value::Uuid(uuid) => Value::Uuid(*uuid),
        Value::Timestamp(stamp) => Value::Timestamp(*stamp),
        Value::Enum(member) => Value::Enum(member.clone()),
        Value::Population(id) => Value::Population(id.clone()),
        Value::Option(frame) => Value::Option(frame.clone()),
        Value::Composite(frame) => Value::Composite(frame.clone()),
        Value::Union(frame) => Value::Union(frame.clone()),
        Value::Collection(frame) => Value::Collection(frame.clone()),
        Value::Map(frame) => Value::Map(frame.clone()),
        Value::Reference(object) => Value::Reference(object.clone()),
    })
}
