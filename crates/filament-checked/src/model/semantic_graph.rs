// SPDX-License-Identifier: AGPL-3.0-or-later
//! The projection of the checker's semantic graph that evaluation reads
//! (FR-400): per node, whether it is a value node, its application operator
//! and its function parameters.

use alloc::vec::Vec;
use core::fmt;

use filament_exact::NodeKey;
use filament_semantic_value::node_table::{
    standalone, DebugTable, DebugWith, NodeKeyDebug, NodeList,
};
use ix_trace_rs::implements;

use crate::budget::GraphBudget;
use crate::key_index::KeyIndex;

/// The closed operator vocabulary of an application node. Its schema
/// spellings belong to the code that writes them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Operator {
    /// `call`.
    Call,
    /// `unary`.
    Unary,
    /// `binary`.
    Binary,
    /// `conditional`.
    Conditional,
    /// `let`.
    Let,
    /// `quantify`.
    Quantify,
    /// `collection`.
    Collection,
    /// `query`.
    Query,
    /// `convert`.
    Convert,
    /// `pre`.
    Pre,
    /// `present`.
    Present,
    /// `value`.
    Value,
    /// `deref`.
    Deref,
    /// `place_ref`: a reference to a timed model's clock place.
    PlaceRef,
    /// `slots`: the domain of a clock collection's slots.
    Slots,
    /// `reaches`.
    Reaches,
    /// `temporal`: the body root of a `temporal`/`temporal_clause` node.
    Temporal,
    /// `temporal_formula`: the body root of a `temporal`/`formula` node.
    TemporalFormula,
    /// `temporal_fairness`: the body root of a `temporal`/`fairness` node.
    TemporalFairness,
    /// `protocol_control`.
    ProtocolControl,
    /// `state_transition`.
    StateTransition,
    /// `state_clause`.
    StateClause,
    /// `claim`.
    Claim,
    /// `case`: the body root of an `expression`/`case` node.
    Case,
}

/// What evaluation reads of one semantic graph node.
#[derive(Clone, Eq, PartialEq)]
pub struct ProjectedNode {
    value_node: bool,
    application: Option<Operator>,
    function_parameters: Option<Vec<NodeKey>>,
}

impl ProjectedNode {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        value_node: bool,
        application: Option<Operator>,
        function_parameters: Option<Vec<NodeKey>>,
    ) -> Self {
        Self {
            value_node,
            application,
            function_parameters,
        }
    }

    /// Whether this is a value node.
    pub const fn is_value_node(&self) -> bool {
        self.value_node
    }

    /// The operator, when the node's body is an application.
    pub const fn application(&self) -> Option<Operator> {
        self.application
    }

    /// The parameter nodes in declaration order, when the node is a function.
    pub fn function_parameters(&self) -> Option<&[NodeKey]> {
        self.function_parameters.as_deref()
    }
}

impl DebugWith for ProjectedNode {
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            value_node,
            application,
            function_parameters,
        } = self;
        f.debug_struct("ProjectedNode")
            .field("value_node", value_node)
            .field("application", application)
            .field(
                "function_parameters",
                &function_parameters
                    .as_ref()
                    .map(|parameters| NodeList(parameters.iter(), table)),
            )
            .finish()
    }
}

impl fmt::Debug for ProjectedNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

/// Every semantic graph node's projection, in the checker's key order.
#[derive(Clone, Eq, PartialEq)]
pub struct SemanticGraphProjection {
    nodes: Vec<(NodeKey, ProjectedNode)>,
    by_key: KeyIndex,
}

impl SemanticGraphProjection {
    #[cfg(feature = "construct")]
    pub(crate) fn new(nodes: Vec<(NodeKey, ProjectedNode)>) -> Self {
        let mut by_key = KeyIndex::default();
        for (position, (key, _)) in nodes.iter().enumerate() {
            by_key.insert(key, position);
        }
        Self { nodes, by_key }
    }

    /// Every node and its key, in the checker's key order.
    pub fn nodes(&self) -> impl Iterator<Item = (&NodeKey, &ProjectedNode)> {
        self.nodes.iter().map(|(key, node)| (key, node))
    }

    /// The node keyed `key`.
    pub fn node(&self, key: &NodeKey) -> Option<&ProjectedNode> {
        let position = self.by_key.find(key, |position| {
            self.nodes
                .get(position)
                .is_some_and(|(held, _)| held == key)
        })?;
        self.nodes.get(position).map(|(_, node)| node)
    }

    /// [`Self::node`] under the caller's budget. The charge covers a scan of
    /// every held key: one unit of work, then per held key one unit and one
    /// comparison with `key`, and one unit for the end of the keys.
    ///
    /// # Errors
    ///
    /// The caller's first refusal, before the next key is read.
    #[implements("FR-226-AC-13")]
    pub fn node_with_budget<B: GraphBudget + ?Sized>(
        &self,
        key: &NodeKey,
        budget: &mut B,
    ) -> Result<Option<&ProjectedNode>, B::Error> {
        budget.work(1)?;
        let mut keys = self.nodes.iter();
        loop {
            budget.work(1)?;
            let Some((held, _)) = keys.next() else {
                break;
            };
            budget.compare(held, key, 1)?;
        }
        Ok(self.node(key))
    }
}

impl DebugWith for SemanticGraphProjection {
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        f.debug_list()
            .entries(self.nodes.iter().map(|(key, node)| {
                (
                    NodeKeyDebug(key, table),
                    filament_semantic_value::node_table::With(node, table),
                )
            }))
            .finish()
    }
}

impl fmt::Debug for SemanticGraphProjection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
