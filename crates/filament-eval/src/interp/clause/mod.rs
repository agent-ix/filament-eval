// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause entry (FR-406): the second entry of the evaluator, which shares
//! the `Value` entry's node dispatch, scheduler, task stack, meter and charge
//! points, and evaluates clause bodies in either regime.
//!
//! A [`ClauseRequest`] reaches the registry through
//! `Registry::begin_clause`, which begins `begin_expression` with a clause
//! input, so the entry changes neither the closure's, the registry's nor the
//! session's code. The clause-only nodes `Pre`, `PopulationObjects` and
//! `History` read the clause environment the request carries.

mod causes;
mod contract;
mod entry;
mod nodes;
mod request;
mod state;

pub use causes::{
    HistoryUnresolved, NamedPopulationIncomplete, ProtocolClauseSnapshot, ProtocolClauseUnsupported,
};
pub use contract::{
    ClauseEnvironment, PopulationRead, SelectionStep, Side, TrailEvent, TrailRecorder,
};
pub use request::{ClauseBody, ClauseForm, ClauseRequest, ReadMap, Receiver, Regime};

pub(crate) use entry::{admit, bind};
pub(crate) use state::{ClauseState, ClauseTask};

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_semantic_value::catalog::InternalFault;

use super::machine::{Flow, Machine};

/// Whether the clause family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    nodes::handles(kind)
}

/// The form name `Unsupported` reports for one of the clause family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    nodes::form_name(kind)
}

/// Run one step of `node` at `phase`.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn step(
    machine: &mut Machine<'_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    nodes::step(machine, node, phase)
}
