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

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_semantic_value::catalog::InternalFault;

use crate::body::ChildRequest;
use crate::cause::{ProtocolReferenceUnsupported, StepReadNoProtocolPosition};
use crate::result::{FamilyOutcome, FamilyResult};

use super::machine::{fault, Flow, Machine, Stop};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::ImportedCall { .. }
        | NodeKind::ProtocolReference { .. }
        | NodeKind::StepRead { .. } => true,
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
        _ => false,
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
        NodeKind::Dispatch { .. } => "dispatch",
        NodeKind::ImportedCall { .. } => "call",
        NodeKind::ProtocolReference { .. } => "protocol_reference",
        _ => "environment",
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
    machine: &mut Machine<'_>,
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
                let arguments = machine.pop_many(arguments.len())?;
                Ok(Flow::Call(ChildRequest {
                    callee: callee.clone(),
                    arguments,
                    site: node.location().clone(),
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
