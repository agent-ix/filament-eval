// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluation-visible occurrence identities and their source locations (FR-400).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use core::fmt;
use filament_exact::{NodeKey, Origin, Role};
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::implements;

use crate::key_index::KeyIndex;

/// Ordered, read-only occurrence identities and the expression locations they resolve to.
///
/// The checker supplies records in its canonical order. This value preserves that order while
/// allowing evaluators to read all records or only those with a selected role, and to find
/// them by node or by location.
#[derive(Clone, Eq, PartialEq)]
pub struct OccurrenceMap<Location> {
    records: Vec<(OccurrenceKey, Location)>,
    /// Each node's record positions, ascending by origin.
    nodes: Vec<Vec<usize>>,
    /// Positions in `nodes`, by node key.
    by_node: KeyIndex,
    /// The occurrences at each location, in record order.
    by_location: BTreeMap<Location, Vec<(NodeKey, Origin)>>,
}

/// Each record writes its node, origin and location.
impl<Location: fmt::Debug> DebugWith for OccurrenceMap<Location> {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        f.debug_list()
            .entries(
                self.records.iter().map(|(key, location)| {
                    (NodeKeyDebug(key.node(), table), key.origin(), location)
                }),
            )
            .finish()
    }
}

impl<Location: fmt::Debug> fmt::Debug for OccurrenceMap<Location> {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl<Location: Ord> OccurrenceMap<Location> {
    #[cfg(feature = "construct")]
    pub(crate) fn new(records: Vec<(OccurrenceKey, Location)>) -> Self
    where
        Location: Clone,
    {
        let mut nodes: Vec<Vec<usize>> = Vec::new();
        let mut by_node = KeyIndex::default();
        let mut by_location: BTreeMap<Location, Vec<(NodeKey, Origin)>> = BTreeMap::new();
        for (position, (key, location)) in records.iter().enumerate() {
            by_location
                .entry(location.clone())
                .or_default()
                .push((key.node().clone(), key.origin().clone()));
            let held = by_node.find(key.node(), |node| holds(&records, &nodes, node, key.node()));
            match held.and_then(|node| nodes.get_mut(node)) {
                Some(positions) => positions.push(position),
                None => {
                    by_node.insert(key.node(), nodes.len());
                    nodes.push(alloc::vec![position]);
                }
            }
        }
        for positions in &mut nodes {
            positions.sort_by_key(|position| records.get(*position).map(|(key, _)| key.origin()));
        }
        Self {
            records,
            nodes,
            by_node,
            by_location,
        }
    }

    /// The location of the occurrence of `node` at exactly `origin`.
    pub fn resolve(&self, node: &NodeKey, origin: &Origin) -> Option<&Location> {
        let held = self
            .by_node
            .find(node, |held| holds(&self.records, &self.nodes, held, node))?;
        let positions = self.nodes.get(held)?;
        let at = positions
            .binary_search_by(|position| {
                self.records
                    .get(*position)
                    .map(|(key, _)| key.origin())
                    .cmp(&Some(origin))
            })
            .ok()?;
        self.records
            .get(*positions.get(at)?)
            .map(|(_, location)| location)
    }

    /// The occurrences at `location`, in record order.
    pub fn at(&self, location: &Location) -> &[(NodeKey, Origin)] {
        self.by_location.get(location).map_or(&[], Vec::as_slice)
    }

    /// Every location with its occurrences, ascending by location.
    pub(crate) fn locations(&self) -> impl Iterator<Item = (&Location, &[(NodeKey, Origin)])> {
        self.by_location
            .iter()
            .map(|(location, rows)| (location, rows.as_slice()))
    }

    /// Every occurrence key and its location, in the order supplied by the checker.
    pub fn iter(&self) -> impl Iterator<Item = (&OccurrenceKey, &Location)> {
        self.records.iter().map(|(key, location)| (key, location))
    }

    /// Occurrences whose role equals `role`, preserving the checker's record order.
    pub fn iter_role(&self, role: Role) -> impl Iterator<Item = (&OccurrenceKey, &Location)> + '_ {
        self.records.iter().filter_map(move |(key, location)| {
            (key.origin().role() == &role).then_some((key, location))
        })
    }
}

/// Whether the node group at `group` holds the records of `node`.
fn holds<Location>(
    records: &[(OccurrenceKey, Location)],
    nodes: &[Vec<usize>],
    group: usize,
    node: &NodeKey,
) -> bool {
    nodes
        .get(group)
        .and_then(|positions| positions.first())
        .and_then(|position| records.get(*position))
        .is_some_and(|(key, _)| key.node() == node)
}
