// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause entry (FR-406): the second entry of the evaluator, which shares
//! the `Value` entry's node dispatch, scheduler, task stack, meter and charge
//! points, and evaluates clause bodies in either regime.
//!
//! The machine and dispatch interface here is final; the clause request, the
//! clause context, the clause-only nodes and `Registry::begin_clause` are
//! filled in by the clause slice (S7).

mod causes;

pub use causes::{
    HistoryUnresolved, NamedPopulationIncomplete, ProtocolClauseSnapshot, ProtocolClauseUnsupported,
};

use filament_checked::node::{CheckedNode, NodeId};
use filament_checked::{CheckedBody, NodeKind};
use filament_exact::{Meter, Value};
use filament_semantic_value::catalog::InternalFault;

use crate::result::CallFailure;

use super::env::ValueEnvironment;
use super::machine::{fault, Flow, Machine};
use super::view::UnitView;

/// A clause entry request, carried by `InterpInput::Clause`.
#[derive(Clone, Debug)]
pub struct ClauseRequest {
    _entry: (),
}

/// The clause context a clause frame carries between steps: the regime, the
/// read map, the receiver correspondence and the recorder.
#[derive(Debug, Default)]
pub(crate) struct ClauseState {
    _context: (),
}

/// The saved frame of a clause entry: the body it evaluates, its root node and
/// its slot count, and its clause context.
pub(crate) struct ClauseTask {
    body: CheckedBody,
    root: NodeId,
    slots: usize,
    state: ClauseState,
}

impl ClauseTask {
    /// The body, its clause context and the node ids to start from.
    pub(crate) fn parts(&mut self) -> (&CheckedBody, &mut ClauseState) {
        (&self.body, &mut self.state)
    }

    /// The root node evaluated first.
    pub(crate) fn root(&self) -> NodeId {
        self.root
    }

    /// The frame's slot count.
    pub(crate) fn slots(&self) -> usize {
        self.slots
    }

    /// The frame's initial slots, with `parameters` in the first of them.
    pub(crate) fn frame(
        &self,
        parameters: alloc::vec::Vec<Value>,
    ) -> alloc::vec::Vec<Option<Value>> {
        let mut slots = alloc::vec::Vec::new();
        slots.resize(self.slots.max(parameters.len()), None);
        for (slot, value) in slots.iter_mut().zip(parameters) {
            *slot = Some(value);
        }
        slots
    }
}

/// Admit a clause entry before any charge.
///
/// # Errors
///
/// The pre-charge failure of the request.
pub(crate) fn admit(
    _units: &[UnitView<'_>],
    _request: &ClauseRequest,
    _parameters: &[Value],
    _environment: &dyn ValueEnvironment,
    _meter: &Meter,
) -> Result<(), CallFailure> {
    Err(CallFailure::Fault(fault("clause-entry-unavailable")))
}

/// Bind an admitted clause request and its parameters to its first frame.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn bind(
    _units: &[UnitView<'_>],
    _request: &ClauseRequest,
) -> Result<ClauseTask, InternalFault> {
    Err(fault("clause-entry-unavailable"))
}

/// Whether the clause family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Pre(_)
        | NodeKind::NamedPopulation { .. }
        | NodeKind::PopulationObjects { .. }
        | NodeKind::History { .. } => false,
        _ => false,
    }
}

/// The form name `Unsupported` reports for one of the clause family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Pre(_) => "pre",
        NodeKind::NamedPopulation { .. } => "named_population",
        NodeKind::PopulationObjects { .. } => "population_objects",
        NodeKind::History { .. } => "history",
        _ => "clause",
    }
}

/// Run one step of `node` at `phase`.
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
