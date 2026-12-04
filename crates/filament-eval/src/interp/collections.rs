// SPDX-License-Identifier: AGPL-3.0-or-later
//! Collection nodes (S4): collections, maps, queries, folds and their reads.

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_semantic_value::catalog::InternalFault;

use super::machine::{fault, Flow, Machine};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Collection { .. }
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
        _ => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Collection { .. } => "collection",
        NodeKind::Map { .. } => "map",
        NodeKind::ConvertCollection { .. } => "convert_collection",
        NodeKind::Query { .. } => "query",
        NodeKind::Flatten(_) => "flatten",
        NodeKind::Fold { .. } => "fold",
        NodeKind::Size(_) => "size",
        NodeKind::Contains(..) => "contains",
        NodeKind::BytesLength(_) => "bytes_length",
        NodeKind::BytesConcat(..) => "bytes_concat",
        NodeKind::DropFirst(_) => "drop_first",
        NodeKind::RemoveOne(..) => "remove_one",
        _ => "collection",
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
