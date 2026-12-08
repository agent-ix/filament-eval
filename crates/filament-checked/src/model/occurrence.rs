// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluation-visible occurrence identities and their source locations (FR-400).

use alloc::vec::Vec;

use core::fmt;
use filament_exact::Role;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::implements;

/// Ordered, read-only occurrence identities and the expression locations they resolve to.
///
/// The checker supplies records in its canonical order. This value preserves that order while
/// allowing evaluators to read all records or only those with a selected role.
#[derive(Clone, Eq, PartialEq)]
pub struct OccurrenceMap<Location> {
    records: Vec<(OccurrenceKey, Location)>,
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

impl<Location> OccurrenceMap<Location> {
    #[cfg(feature = "construct")]
    pub(crate) fn new(records: Vec<(OccurrenceKey, Location)>) -> Self {
        Self { records }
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
