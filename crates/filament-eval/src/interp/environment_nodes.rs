// SPDX-License-Identifier: AGPL-3.0-or-later
//! Environment nodes (S5): imported calls, protocol references and step reads.
//!
//! An `ImportedCall` is a source application like `Call`: it evaluates its
//! arguments left to right and hands one child request to the scheduler, which
//! charges `function.call`. A protocol reference and a step read have no
//! subject or protocol position on the `Value`-family entry, so each ends the
//! frame with its typed refusal and no charge (FR-403, FR-828).
//!
//! The reads through the environment contract (`Attribute`, `Navigate`,
//! `AllInstances`, `Lookup`, `Reaches`, `ReachesEnd`), the clock-place nodes and
//! `Dispatch` are not handled here: the coverage scan reports them as typed
//! `Unsupported` until the questions recorded on IR-590 are answered.

use alloc::boxed::Box;
use alloc::vec::Vec;

use filament_checked::NodeKind;
use filament_checked::node::CheckedNode;
use filament_exact::accounting_v2::{EventDescriptor, EventKind, EventLocus};
use filament_semantic_value::catalog::InternalFault;

use crate::accounting;
use crate::body::ChildRequest;
use crate::cause::{ProtocolReferenceUnsupported, StepReadNoProtocolPosition};
use crate::result::{FamilyOutcome, FamilyResult};

use super::machine::{Flow, Machine, Stop, fault};

/// Whether this family evaluates `kind`. Every kind is named, so a new
/// checked node kind does not compile until it is placed here.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::ImportedCall { .. }
        | NodeKind::ProtocolReference { .. }
        | NodeKind::StepRead { .. } => true,
        // Typed `Unsupported` until the questions on IR-590 are answered.
        NodeKind::Attribute { .. }
        | NodeKind::Navigate { .. }
        | NodeKind::PlaceReference { .. }
        | NodeKind::PlacePresence { .. }
        | NodeKind::SlotPresence { .. }
        | NodeKind::AllInstances { .. }
        | NodeKind::Lookup { .. }
        | NodeKind::Reaches { .. }
        | NodeKind::ReachesEnd { .. }
        | NodeKind::Dispatch { .. } => false,
        // Other families.
        NodeKind::Literal(_)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Coerce(..)
        | NodeKind::Local(_)
        | NodeKind::Let { .. }
        | NodeKind::If { .. }
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(_)
        | NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::Connective(..)
        | NodeKind::Not(_)
        | NodeKind::StepIdentityProject { .. }
        | NodeKind::Field { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Present(_)
        | NodeKind::Value(_)
        | NodeKind::OptionSome(_)
        | NodeKind::Call { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::Record { .. }
        | NodeKind::ConvertScalar(..)
        | NodeKind::ConvertText(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Pre(_)
        | NodeKind::PopulationObjects { .. }
        | NodeKind::NamedPopulation { .. }
        | NodeKind::History { .. }
        | NodeKind::Collection { .. }
        | NodeKind::Map { .. }
        | NodeKind::ConvertCollection { .. }
        | NodeKind::Query { .. }
        | NodeKind::Flatten(_)
        | NodeKind::Fold { .. }
        | NodeKind::Size(_)
        | NodeKind::Contains(..)
        | NodeKind::BytesLength(_)
        | NodeKind::BytesConcat(..)
        | NodeKind::DropFirst(_)
        | NodeKind::RemoveOne(..) => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Attribute { .. } => "attribute",
        NodeKind::Navigate { .. } => "navigate",
        NodeKind::PlaceReference { .. } => "place_reference",
        NodeKind::PlacePresence { .. } => "place_presence",
        NodeKind::SlotPresence { .. } => "slot_presence",
        NodeKind::AllInstances { .. } => "all_instances",
        NodeKind::Lookup { .. } => "lookup",
        NodeKind::Reaches { .. } => "reaches",
        NodeKind::ReachesEnd { .. } => "reaches_end",
        NodeKind::StepRead { .. } => "step_read",
        NodeKind::StepIdentityProject { .. } => "step_identity_project",
        NodeKind::Dispatch { .. } => "dispatch",
        NodeKind::ImportedCall { .. } => "call",
        NodeKind::ProtocolReference { .. } => "protocol_reference",
        // Other families never reach this family's form name.
        NodeKind::Literal(_)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Coerce(..)
        | NodeKind::Local(_)
        | NodeKind::Let { .. }
        | NodeKind::If { .. }
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(_)
        | NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::Connective(..)
        | NodeKind::Not(_)
        | NodeKind::Field { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Present(_)
        | NodeKind::Value(_)
        | NodeKind::OptionSome(_)
        | NodeKind::Call { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::Record { .. }
        | NodeKind::ConvertScalar(..)
        | NodeKind::ConvertText(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Pre(_)
        | NodeKind::PopulationObjects { .. }
        | NodeKind::NamedPopulation { .. }
        | NodeKind::History { .. }
        | NodeKind::Collection { .. }
        | NodeKind::Map { .. }
        | NodeKind::ConvertCollection { .. }
        | NodeKind::Query { .. }
        | NodeKind::Flatten(_)
        | NodeKind::Fold { .. }
        | NodeKind::Size(_)
        | NodeKind::Contains(..)
        | NodeKind::BytesLength(_)
        | NodeKind::BytesConcat(..)
        | NodeKind::DropFirst(_)
        | NodeKind::RemoveOne(..) => "environment",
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
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    match node.kind() {
        NodeKind::ImportedCall {
            callee, arguments, ..
        } => match phase {
            0 => {
                let operands = arguments
                    .iter()
                    .map(|argument| node.at(*argument))
                    .collect::<Vec<_>>();
                machine.schedule_operands(node.id(), 1, &operands);
                Ok(Flow::Continue)
            }
            _ => {
                let site = machine.checked_location(node)?;
                let ordinal = match accounting::next_ordinal(machine.cursor) {
                    Ok(ordinal) => ordinal,
                    Err(stop) => {
                        return Ok(Flow::AccountingStop(Box::new(stop)));
                    }
                };
                let next_pending = EventDescriptor {
                    kind: EventKind::FunctionCall,
                    stream_ordinal: ordinal,
                    phase_block: None,
                    locus: EventLocus::Checked(site.clone()),
                };
                if let Err(stop) = machine.dispatch_checkpoint(site.clone(), 1, next_pending) {
                    return Ok(Flow::AccountingStop(Box::new(stop)));
                }
                let arguments = machine.pop_many(arguments.len())?;
                Ok(Flow::Call(ChildRequest {
                    callee: callee.clone(),
                    arguments,
                    site,
                }))
            }
        },
        NodeKind::ProtocolReference { .. } => Ok(refused(
            node,
            FamilyResult::Refused(Box::new(ProtocolReferenceUnsupported)),
        )),
        NodeKind::StepRead { .. } => Ok(refused(
            node,
            FamilyResult::Refused(Box::new(StepReadNoProtocolPosition)),
        )),
        _ => Err(fault("unreachable-family")),
    }
}

/// End the frame at `node` with a family-owned result and no charge.
fn refused(node: CheckedNode<'_>, result: FamilyResult) -> Flow {
    Flow::Stop(Stop {
        outcome: FamilyOutcome::FamilyEvaluated(result),
        location: node.location().clone(),
    })
}
