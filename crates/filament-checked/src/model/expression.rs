// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked expression projections read by evaluators (FR-400).

use super::function::FormedUnits;
use crate::graph::{CheckedGraph, GraphIdentity};
use crate::node::CheckedBody;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::ValueType;
use filament_semantic_value::checking::CheckingLimits;
use ix_trace_rs::implements;

/// One checked expression and its evaluation bindings.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedExpression {
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
    formed_units: FormedUnits,
}
impl CheckedExpression {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        formed_units: FormedUnits,
    ) -> Self {
        Self {
            parameters,
            body,
            slots,
            formed_units,
        }
    }
    /// Parameters in evaluation-slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Checked expression body.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }
    /// Number of evaluation slots.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Compound units formed while checking this expression.
    #[implements("FR-400-AC-31")]
    pub fn formed_units(&self) -> &FormedUnits {
        &self.formed_units
    }
}

/// A standalone checked expression with the identity of the graph that
/// established its typing and the ceilings it was checked under.
#[derive(Debug)]
pub struct ExpressionRecord {
    graph: GraphIdentity,
    term: CheckedExpression,
    effective_limits: CheckingLimits,
}

impl ExpressionRecord {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        graph: GraphIdentity,
        term: CheckedExpression,
        effective_limits: CheckingLimits,
    ) -> Self {
        Self {
            graph,
            term,
            effective_limits,
        }
    }

    /// Whether this expression was checked against `graph` itself. Package
    /// names and source references do not identify a checked graph.
    pub fn is_from_graph(&self, graph: &CheckedGraph) -> bool {
        self.graph.ptr_eq(graph.identity())
    }

    /// The checked term: its parameters, body, slot count and formed units.
    pub fn term(&self) -> &CheckedExpression {
        &self.term
    }

    /// The ceilings this expression was checked under. A standalone check
    /// applies the node ceiling only; the others are recorded as given.
    pub fn effective_limits(&self) -> CheckingLimits {
        self.effective_limits
    }
}
