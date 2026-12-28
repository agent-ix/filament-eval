// SPDX-License-Identifier: AGPL-3.0-or-later
//! Catalog identities for the checked text-to-number conversion.

use filament_exact::{IeeeWidth, IllTypedCause, ValueType};
use ix_trace_rs::implements;

const OPERATIONS: [[&str; 6]; 2] = [
    [
        "filament.op.text.to_integer",
        "filament.op.text.to_decimal",
        "filament.op.text.to_rational",
        "filament.op.text.to_float32",
        "filament.op.text.to_float64",
        "filament.op.text.to_quantity",
    ],
    [
        "filament.op.string.to_integer",
        "filament.op.string.to_decimal",
        "filament.op.string.to_rational",
        "filament.op.string.to_float32",
        "filament.op.string.to_float64",
        "filament.op.string.to_quantity",
    ],
];

/// Selects the catalog operation using the checked operand and target descriptors.
#[implements("FSpec-FR-478-AC-13")]
pub fn text_conversion_operation(
    source: &ValueType,
    target: &ValueType,
) -> Result<&'static str, IllTypedCause> {
    let target = match target {
        ValueType::Integer | ValueType::Int(_) => 0,
        ValueType::Decimal(_) => 1,
        ValueType::Rational(_) => 2,
        ValueType::Float(float) => match float.width() {
            IeeeWidth::Binary32 => 3,
            IeeeWidth::Binary64 => 4,
        },
        ValueType::Quantity(_) => 5,
        _ => return Err(IllTypedCause::OperatorIneligible),
    };
    let source = match source {
        ValueType::Text(_) => 0,
        ValueType::String => 1,
        _ => return Err(IllTypedCause::TypeMismatch),
    };
    Ok(OPERATIONS[source][target])
}

/// Returns the shared static identity for an exact catalog spelling.
#[must_use]
#[implements("FSpec-FR-478-AC-13")]
pub fn admitted_text_conversion_operation(spelling: &str) -> Option<&'static str> {
    OPERATIONS.into_iter().flatten().find(|id| *id == spelling)
}
