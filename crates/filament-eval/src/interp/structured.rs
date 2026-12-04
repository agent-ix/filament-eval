// SPDX-License-Identifier: AGPL-3.0-or-later
//! Structured nodes (S2b): `Let`, field and tuple reads, `Case`, unions and `Seq`.

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_semantic_value::catalog::InternalFault;

use super::machine::{fault, Flow, Machine};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Let { .. }
        | NodeKind::Field { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Value(_)
        | NodeKind::Present(_)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. } => false,
        _ => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Let { .. } => "let",
        NodeKind::Field { .. } => "field",
        NodeKind::Tuple { .. } => "tuple",
        NodeKind::TupleProject { .. } => "tuple_project",
        NodeKind::Index { .. } => "index",
        NodeKind::Value(_) => "value",
        NodeKind::Present(_) => "present",
        NodeKind::ReferenceLiteral { .. } => "reference_literal",
        NodeKind::Case { .. } => "case",
        NodeKind::UnionValue { .. } => "union_value",
        NodeKind::Seq { .. } => "seq",
        _ => "structured",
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
