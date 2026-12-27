// SPDX-License-Identifier: AGPL-3.0-or-later
//! The native loss discriminants and the closed IEEE flag vocabulary.

use filament_canonical::{Node, NodeRef, Sink, Writer};
use filament_exact::{DecimalLoss, IeeeExactLoss, IeeeFlag, IeeeFlags};
use filament_semantic_value::loss::ValueLoss;
use ix_trace_rs::implements;

use super::{ResultReadScope, ResultWireError, WireResult, array, fields, text};

/// Write a native loss member, delegating exact decimal data to its owner.
///
/// # Errors
/// An empty IEEE flag set, caller refusal, or decimal leaf refusal.
#[implements("FSL-FR-1059-AC-3")]
pub fn write_value_loss<S: Sink + ?Sized>(
    loss: &ValueLoss,
    writer: &mut Writer<'_, S>,
    write_decimal: impl FnOnce(&DecimalLoss, &mut Writer<'_, S>) -> WireResult<()>,
) -> WireResult<()> {
    if matches!(loss, ValueLoss::IeeeFlags(flags) if flags.is_empty()) {
        return Err(ResultWireError::Invalid);
    }
    writer.begin_array()?;
    match loss {
        ValueLoss::Decimal(loss) => {
            writer.string("decimal")?;
            write_decimal(loss, writer)?;
        }
        ValueLoss::IeeeExact(IeeeExactLoss::NegativeZeroSign) => {
            writer.string("ieee-negative-zero-sign")?;
            writer.null()?;
        }
        ValueLoss::IeeeFlags(flags) => {
            writer.string("ieee-flags")?;
            writer.begin_array()?;
            for flag in flags.iter() {
                writer.string(flag.as_str())?;
            }
            writer.end_array()?;
        }
    }
    Ok(writer.end_array()?)
}

/// Read one loss member without changing its owning semantic type.
///
/// # Errors
/// The original caller stop, malformed loss or decimal leaf refusal.
#[implements("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
pub fn read_value_loss(
    node: NodeRef<'_>,
    scope: &mut ResultReadScope<'_>,
    read_decimal: impl FnOnce(NodeRef<'_>, &mut ResultReadScope<'_>) -> WireResult<DecimalLoss>,
) -> WireResult<ValueLoss> {
    scope.bounds().poll()?;
    let [kind, payload] = fields(node)?;
    match text(kind)? {
        "decimal" => read_decimal(payload, scope).map(ValueLoss::Decimal),
        "ieee-negative-zero-sign" if matches!(payload.node(), Node::Null) => {
            Ok(ValueLoss::IeeeExact(IeeeExactLoss::NegativeZeroSign))
        }
        "ieee-flags" => read_flags(payload).map(ValueLoss::IeeeFlags),
        _ => Err(ResultWireError::Invalid),
    }
}

fn read_flags(node: NodeRef<'_>) -> WireResult<IeeeFlags> {
    let members = array(node)?;
    let count = members.len();
    if count == 0 || count > IeeeFlag::ALL.len() {
        return Err(ResultWireError::Invalid);
    }
    let mut flags = [IeeeFlag::Invalid; IeeeFlag::ALL.len()];
    let mut vocabulary = IeeeFlag::ALL.into_iter();
    for (slot, member) in flags.iter_mut().zip(members) {
        let name = text(member)?;
        *slot = vocabulary
            .find(|flag| flag.as_str() == name)
            .ok_or(ResultWireError::Invalid)?;
    }
    Ok(flags[..count].iter().copied().collect())
}
