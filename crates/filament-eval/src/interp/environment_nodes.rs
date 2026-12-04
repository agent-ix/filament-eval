// SPDX-License-Identifier: AGPL-3.0-or-later
//! Environment nodes (S5): model reads, navigation, populations, dispatch and imports.

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_semantic_value::catalog::InternalFault;

use super::machine::{fault, Flow, Machine};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Attribute { .. }
        | NodeKind::Navigate { .. }
        | NodeKind::PlaceReference { .. }
        | NodeKind::PlacePresence { .. }
        | NodeKind::SlotPresence { .. }
        | NodeKind::AllInstances { .. }
        | NodeKind::Lookup { .. }
        | NodeKind::Reaches { .. }
        | NodeKind::ReachesEnd { .. }
        | NodeKind::StepRead { .. }
        | NodeKind::Dispatch { .. }
        | NodeKind::ImportedCall { .. }
        | NodeKind::ProtocolReference { .. } => false,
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
    _machine: &mut Machine<'_>,
    _node: CheckedNode<'_>,
    _phase: u32,
) -> Result<Flow, InternalFault> {
    Err(fault("unreachable-family"))
}
