// SPDX-License-Identifier: AGPL-3.0-or-later
//! Numeric nodes (S3): rational, decimal, IEEE, quantity and conversions.

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_semantic_value::catalog::InternalFault;

use super::machine::{fault, Flow, Machine};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertScalar(..)
        | NodeKind::ConvertText(..) => false,
        _ => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Divide { .. } => "divide",
        NodeKind::Rational { .. } => "rational",
        NodeKind::RationalNegate(..) => "rational_negate",
        NodeKind::Decimal { .. } => "decimal",
        NodeKind::DecimalNegate(..) => "decimal_negate",
        NodeKind::ConvertDecimal(..) => "convert_decimal",
        NodeKind::Ieee(..) => "ieee",
        NodeKind::IeeeSquareRoot(..) => "ieee_square_root",
        NodeKind::IeeeFloat32Fma(..) | NodeKind::IeeeFloat64Fma(..) => "ieee_fma",
        NodeKind::IeeeNumericEquality(..) => "ieee_numeric_equality",
        NodeKind::IeeeTotalOrder(..) => "ieee_total_order",
        NodeKind::IeeeBitIdentical(..) => "ieee_bit_identical",
        NodeKind::IeeeToRational(..) => "ieee_to_rational",
        NodeKind::Quantity(..) => "quantity",
        NodeKind::QuantityScale { .. } => "quantity_scale",
        NodeKind::QuantityScaleDiv { .. } => "quantity_scale_div",
        NodeKind::QuantityNegate(_) => "quantity_negate",
        NodeKind::QuantityPower(..) => "quantity_power",
        NodeKind::ConvertScalar(..) => "convert_scalar",
        NodeKind::ConvertText(..) => "convert_text",
        _ => "numeric",
    }
}

/// Run one step of `node` at `phase`.
///
/// Phase 0 enters the node; a family defines every later phase for its own
/// nodes. The coverage scan refuses a kind that [`handles`] does not accept
/// before any charge, so this is unreachable for such a kind.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn step(
    _machine: &mut Machine<'_>,
    _node: CheckedNode<'_>,
    _phase: u32,
) -> Result<Flow, InternalFault> {
    Err(fault("unreachable-family"))
}
