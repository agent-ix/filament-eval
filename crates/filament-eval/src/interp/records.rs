// SPDX-License-Identifier: AGPL-3.0-or-later
//! Record nodes (S2a): `Record` and `OptionSome`.
//!
//! A record evaluates its present fields in declaration order, builds the
//! record under the scope view's type environment, and charges
//! `composite.result-retain` for it. `OptionSome` wraps its operand in a
//! present option of the node's declared payload type and charges nothing.

use alloc::boxed::Box;
use alloc::vec::Vec;

use filament_checked::node::{CheckedNode, RecordSlot};
use filament_checked::NodeKind;
use filament_exact::accounting_v2::{Cursor, EventDescriptor, EventKind, EventLocus};
use filament_exact::{OptionValue, Outcome, ValueType};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{
    CompositeCheckpoint, CompositeEvaluationError, CompositeShape, FieldExpression,
};

use super::dispatch::{control_kinds, integer_kinds, later_family_kinds, record_kinds};
use super::machine::{fault, Flow, Machine};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        record_kinds!() => true,
        control_kinds!() | integer_kinds!() | NodeKind::Order(..) | later_family_kinds!() => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Record { .. } => "record",
        NodeKind::OptionSome(_) => "option_some",
        control_kinds!() | integer_kinds!() | NodeKind::Order(..) | later_family_kinds!() => {
            "records"
        }
    }
}

/// Run one step of `node` at `phase`.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn step(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    if phase == 0 {
        let operands = node.children();
        machine.schedule_operands(node.id(), 1, &operands);
        return Ok(Flow::Continue);
    }
    match node.kind() {
        NodeKind::Record { declaration, slots } => {
            let present = slots
                .iter()
                .filter(|slot| matches!(slot, RecordSlot::Present(_)))
                .count();
            let mut values = machine.pop_many(present)?.into_iter();
            let types = machine.unit.scope.types();
            let declared = match types.composite(declaration.clone()) {
                Some(declaration) => match declaration.shape() {
                    CompositeShape::Record(fields) => fields,
                    CompositeShape::Tuple(_) | CompositeShape::Union(_) => {
                        return Err(fault("record-declaration-not-a-record"));
                    }
                },
                None => return Err(fault("record-declaration-unknown")),
            };
            if declared.len() != slots.len() {
                return Err(fault("record-slots-differ-from-declaration"));
            }
            let mut fields = Vec::with_capacity(present);
            for (field, slot) in declared.iter().zip(slots) {
                match slot {
                    RecordSlot::Absent => {}
                    RecordSlot::Null => fields.push((field.name(), FieldExpression::Null)),
                    RecordSlot::Present(_) => {
                        let value = values.next().ok_or_else(|| fault("value-stack-empty"))?;
                        fields.push((
                            field.name(),
                            FieldExpression::Evaluate(Box::new(move |_: &mut Cursor<'_>| {
                                Ok(Outcome::Completed(value))
                            })),
                        ));
                    }
                }
            }
            match types.evaluate_record(declaration.clone(), fields, machine.meter) {
                Ok(outcome) => Ok(machine.finish(node, outcome)),
                Err(_) => Err(fault("record-construction-refused")),
            }
        }
        NodeKind::OptionSome(_) => {
            let payload = machine.pop()?;
            let ValueType::Option(payload_type) = node.value_type() else {
                return Err(fault("option-some-not-option-typed"));
            };
            match OptionValue::present((**payload_type).clone(), payload) {
                Ok(option) => {
                    machine.push(option);
                    Ok(Flow::Continue)
                }
                Err(_) => Err(fault("option-construction-refused")),
            }
        }
        _ => Err(fault("unreachable-family")),
    }
}
