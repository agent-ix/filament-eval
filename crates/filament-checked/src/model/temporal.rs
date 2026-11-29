// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked temporal formula values read by evaluators (FR-400).

use alloc::vec::Vec;
use filament_semantic_value::bound::{TemporalInterval, TemporalUpper, TimedInterval};

/// An admitted temporal interval.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum CheckedInterval {
    /// A discrete step interval.
    Steps(TemporalInterval),
    /// An exact timed interval.
    Timed(TimedInterval),
}

/// A formula node, identified by its position in the arena.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FormulaNodeId(usize);

impl FormulaNodeId {
    /// Identify a node at an arena position.
    pub const fn from_arena_index(index: usize) -> Self {
        Self(index)
    }

    /// Return this node's arena position.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A unary temporal operator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnaryTemporal {
    /// Eventually.
    Eventually,
    /// Always.
    Always,
    /// Once.
    Once,
    /// Historically.
    Historically,
}

/// A binary temporal operator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryTemporal {
    /// Until.
    Until,
    /// Release.
    Release,
    /// Since.
    Since,
    /// Triggered.
    Triggered,
}

/// One span-free node of a checked formula arena.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FormulaNode {
    /// A boolean constant.
    Constant(bool),
    /// A `holds` atom; its source span remains checker-side.
    Holds,
    /// An aggregate atom; its source span remains checker-side.
    Aggregate,
    /// Negation.
    Not(FormulaNodeId),
    /// Conjunction.
    And(FormulaNodeId, FormulaNodeId),
    /// Disjunction.
    Or(FormulaNodeId, FormulaNodeId),
    /// Implication.
    Implies(FormulaNodeId, FormulaNodeId),
    /// A unary temporal operator.
    Unary {
        /// Operator kind.
        operator: UnaryTemporal,
        /// Optional admitted interval.
        interval: Option<CheckedInterval>,
        /// Operand node.
        operand: FormulaNodeId,
    },
    /// A binary temporal operator.
    Binary {
        /// Operator kind.
        operator: BinaryTemporal,
        /// Optional admitted interval.
        interval: Option<CheckedInterval>,
        /// Left operand node.
        left: FormulaNodeId,
        /// Right operand node.
        right: FormulaNodeId,
    },
}

impl FormulaNode {
    /// Return this operator's operands in source order.
    pub fn operands(&self) -> impl Iterator<Item = FormulaNodeId> + '_ {
        let operands = match self {
            Self::Constant(_) | Self::Holds | Self::Aggregate => [None, None],
            Self::Not(operand) => [Some(*operand), None],
            Self::And(left, right) | Self::Or(left, right) | Self::Implies(left, right) => {
                [Some(*left), Some(*right)]
            }
            Self::Unary { operand, .. } => [Some(*operand), None],
            Self::Binary { left, right, .. } => [Some(*left), Some(*right)],
        };
        operands.into_iter().flatten()
    }
}

/// A checked temporal formula arena, retained in checker-produced order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedFormula {
    nodes: Vec<FormulaNode>,
    root: FormulaNodeId,
}

impl CheckedFormula {
    pub(crate) fn new(nodes: Vec<FormulaNode>, root: FormulaNodeId) -> Self {
        Self { nodes, root }
    }

    /// Return whether the formula belongs to the admitted safety fragment.
    /// The arena's operator-before-operands ordering makes polarity propagation a single pass.
    pub fn is_safety(&self) -> bool {
        let mut negated = alloc::vec![false; self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate() {
            let here = negated.get(index).copied().unwrap_or(false);
            let (admitted, first, second) = match node {
                FormulaNode::Constant(_)
                | FormulaNode::Holds
                | FormulaNode::Aggregate
                | FormulaNode::And(..)
                | FormulaNode::Or(..) => (true, here, here),
                FormulaNode::Not(_) | FormulaNode::Implies(..) => (true, !here, here),
                FormulaNode::Unary {
                    operator, interval, ..
                } => {
                    let closed = is_closed(interval.as_ref());
                    let admitted = match operator {
                        UnaryTemporal::Once | UnaryTemporal::Historically => true,
                        UnaryTemporal::Always => !here || closed,
                        UnaryTemporal::Eventually => here || closed,
                    };
                    (admitted, here, here)
                }
                FormulaNode::Binary {
                    operator, interval, ..
                } => {
                    let closed = is_closed(interval.as_ref());
                    let admitted = match operator {
                        BinaryTemporal::Since | BinaryTemporal::Triggered => true,
                        BinaryTemporal::Release => !here || closed,
                        BinaryTemporal::Until => here || closed,
                    };
                    (admitted, here, here)
                }
            };
            if !admitted {
                return false;
            }
            for (operand, polarity) in node.operands().zip([first, second]) {
                if let Some(slot) = negated.get_mut(operand.index()) {
                    *slot = polarity;
                }
            }
        }
        true
    }

    /// Return the formula root.
    pub const fn root(&self) -> FormulaNodeId {
        self.root
    }

    /// Return the formula nodes in their admitted arena order.
    pub fn nodes(&self) -> &[FormulaNode] {
        &self.nodes
    }

    /// Return the identifier at an arena index, if it exists.
    pub fn node_id(&self, index: usize) -> Option<FormulaNodeId> {
        (index < self.nodes.len()).then_some(FormulaNodeId(index))
    }
}

fn is_closed(interval: Option<&CheckedInterval>) -> bool {
    match interval {
        Some(CheckedInterval::Steps(interval)) => {
            matches!(interval.upper(), TemporalUpper::Finite(_))
        }
        Some(CheckedInterval::Timed(_)) => true,
        None => false,
    }
}
