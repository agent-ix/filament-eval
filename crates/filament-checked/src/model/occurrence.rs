// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluation-visible occurrence identities and their source locations (FR-400).

use alloc::vec::Vec;

use filament_exact::Role;
use filament_semantic_value::provenance::OccurrenceKey;

/// Ordered, read-only occurrence identities and the expression locations they resolve to.
///
/// The checker supplies records in its canonical order. This value preserves that order while
/// allowing evaluators to read all records or only those with a selected role.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OccurrenceMap<Location> {
    records: Vec<(OccurrenceKey, Location)>,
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
    pub fn iter_role<'a>(
        &'a self,
        role: &'a Role,
    ) -> impl Iterator<Item = (&'a OccurrenceKey, &'a Location)> + 'a {
        self.records.iter().filter_map(move |(key, location)| {
            (key.origin().role() == role).then_some((key, location))
        })
    }
}
