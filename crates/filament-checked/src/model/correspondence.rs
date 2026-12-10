// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checked node to domain declaration correspondence the checker records
//! (ADR-013 O-04, FR-303).

#[cfg(feature = "construct")]
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use core::fmt;

use filament_exact::NodeKey;
use filament_semantic_value::node_table::{
    standalone, DebugTable, DebugWith, NodeKeyDebug, NodeMap,
};
#[cfg(feature = "construct")]
use ix_trace_rs::implements;

use crate::key::DeclarationKey;

/// Which domain declaration each checked model node was declared by, as the
/// checker recorded it. A reader never derives the pair another way.
///
/// One-to-one in both directions: a node has at most one declaration and a
/// declaration at most one node.
#[derive(Clone, Eq, PartialEq)]
pub struct ModelCorrespondence {
    entries: BTreeMap<NodeKey, DeclarationKey>,
    nodes: BTreeMap<DeclarationKey, NodeKey>,
}

impl DebugWith for ModelCorrespondence {
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        f.debug_struct("ModelCorrespondence")
            .field("entries", &NodeMap(self.entries.iter(), table))
            .field(
                "nodes",
                &self
                    .nodes
                    .iter()
                    .map(|(declaration, node)| (declaration, NodeKeyDebug(node, table)))
                    .collect::<BTreeMap<_, _>>(),
            )
            .finish()
    }
}

impl fmt::Debug for ModelCorrespondence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

/// A second, different correspondence entry for a node or a declaration
/// already recorded (FR-303): the recorded pair and the offered pair. The
/// correspondence keeps the recorded pair.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum CorrespondenceConflict {
    /// `(node, offered)` offered while `(node, recorded)` is recorded.
    NodeRebound {
        /// The node both pairs name.
        node: NodeKey,
        /// The declaration already recorded for `node`.
        recorded: DeclarationKey,
        /// The different declaration offered for `node`.
        offered: DeclarationKey,
    },
    /// `(offered, declaration)` offered while `(recorded, declaration)` is
    /// recorded.
    DeclarationRebound {
        /// The declaration both pairs name.
        declaration: DeclarationKey,
        /// The node already recorded for `declaration`.
        recorded: NodeKey,
        /// The different node offered for `declaration`.
        offered: NodeKey,
    },
}

impl ModelCorrespondence {
    #[cfg(feature = "construct")]
    pub(crate) fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            nodes: BTreeMap::new(),
        }
    }

    /// Recording a pair already present changes nothing; a pair that would
    /// give `node` a second declaration, or `declaration` a second node, is
    /// refused and leaves the correspondence unchanged.
    #[cfg(feature = "construct")]
    #[implements("FR-303-AC-1", "FR-303-AC-2", "FR-303-AC-3")]
    pub(crate) fn record(
        &mut self,
        node: NodeKey,
        declaration: DeclarationKey,
    ) -> Result<(), Box<CorrespondenceConflict>> {
        if let Some(recorded) = self.entries.get(&node) {
            if *recorded == declaration {
                return Ok(());
            }
            return Err(Box::new(CorrespondenceConflict::NodeRebound {
                node,
                recorded: recorded.clone(),
                offered: declaration,
            }));
        }
        if let Some(recorded) = self.nodes.get(&declaration) {
            return Err(Box::new(CorrespondenceConflict::DeclarationRebound {
                declaration,
                recorded: recorded.clone(),
                offered: node,
            }));
        }
        self.nodes.insert(declaration.clone(), node.clone());
        self.entries.insert(node, declaration);
        Ok(())
    }

    /// The declaration recorded for `node`, or `None` when none was.
    pub fn resolve(&self, node: &NodeKey) -> Option<&DeclarationKey> {
        self.entries.get(node)
    }
}
