// SPDX-License-Identifier: AGPL-3.0-or-later
//! Record nodes (S2a): `Record` and `OptionSome`.
//!
//! A record evaluates its present fields in declaration order, builds the
//! record under the scope view's type environment, and charges
//! `composite.result-retain` for it. `OptionSome` wraps its operand in a
//! present option of the node's declared payload type and charges nothing.

use alloc::boxed::Box;
use alloc::vec::Vec;

use filament_checked::NodeKind;
use filament_checked::node::{CheckedNode, RecordSlot};
use filament_exact::accounting_v2::{Cursor, EventDescriptor, EventKind, EventLocus};
use filament_exact::{Location, OptionValue, Outcome, ValueType};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{
    CompositeCheckpoint, CompositeEvaluationError, CompositeShape, FieldExpression,
    StructuralCheckpoint, StructuralVisit,
};

use super::dispatch::{control_kinds, integer_kinds, later_family_kinds, record_kinds};
use super::machine::{Flow, Machine, fault};

/// Authenticated loci for the checkpoints emitted by a composite constructor.
pub(crate) struct CompositeDescriptor {
    member: Location,
    continuation: EventDescriptor,
}

impl CompositeDescriptor {
    /// Bind the constructor's member location and its actual next work item.
    pub(crate) fn new(
        machine: &Machine<'_, '_>,
        node: CheckedNode<'_>,
    ) -> Result<Self, InternalFault> {
        Ok(Self {
            member: machine.checked_location(node)?,
            continuation: machine.next_pending(0)?,
        })
    }

    /// Describe one composite event or its fixed continuation.
    pub(crate) fn describe(
        &self,
        checkpoint: CompositeCheckpoint,
        ordinal: u64,
    ) -> EventDescriptor {
        if checkpoint == CompositeCheckpoint::Continue {
            let mut continuation = self.continuation.clone();
            continuation.stream_ordinal = ordinal;
            return continuation;
        }
        EventDescriptor {
            kind: match checkpoint {
                CompositeCheckpoint::Membership {
                    checkpoint: StructuralCheckpoint::Resume { kind, .. },
                    ..
                } => match kind {
                    StructuralVisit::TypeLink | StructuralVisit::ValueOccurrence => {
                        EventKind::CollectionVisit
                    }
                    StructuralVisit::KeyComparison | StructuralVisit::DescriptorQuery => {
                        EventKind::Lookup
                    }
                },
                _ => EventKind::Span,
            },
            stream_ordinal: ordinal,
            phase_block: None,
            locus: EventLocus::Checked(self.member.clone()),
        }
    }
}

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
            let descriptor = CompositeDescriptor::new(machine, node)?;
            match types.evaluate_record(
                declaration.clone(),
                fields,
                machine.cursor,
                &|checkpoint, ordinal| descriptor.describe(checkpoint, ordinal),
            ) {
                Ok(outcome) => Ok(machine.finish(node, outcome)),
                Err(CompositeEvaluationError::Accounting(stop)) => {
                    Ok(Flow::AccountingStop(Box::new(stop.into())))
                }
                Err(CompositeEvaluationError::Environment(failure)) => Ok(Flow::Failed(
                    crate::body::BodyFailure::fsv_environment(failure, None),
                )),
                Err(CompositeEvaluationError::Construction(_)) => {
                    Err(fault("record-construction-refused"))
                }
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
