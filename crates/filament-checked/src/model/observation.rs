// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read observations associated with checked expression locations (FR-400).

use alloc::collections::BTreeMap;
#[cfg(feature = "construct")]
use alloc::vec::Vec;
use filament_semantic_value::location::ExpressionLocation;

/// The state instant a model read in a state clause observes.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Observation {
    /// The invariant's current state.
    Current,
    /// The operation's pre-state.
    Pre,
    /// The operation's post-state.
    Post,
}

/// Immutable observations of model reads keyed by expression location.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observations {
    reads: BTreeMap<ExpressionLocation, Observation>,
}

impl Observations {
    #[cfg(feature = "construct")]
    pub(crate) fn new(reads: Vec<(ExpressionLocation, Observation)>) -> Self {
        Self {
            reads: reads.into_iter().collect(),
        }
    }

    /// Return the observation at a model-read location, if one is recorded.
    pub fn of_read(&self, location: &ExpressionLocation) -> Option<Observation> {
        self.reads.get(location).copied()
    }

    /// The observations keyed by location, borrowed.
    pub fn as_map(&self) -> &BTreeMap<ExpressionLocation, Observation> {
        &self.reads
    }

    /// Return all locations and observations in the map's deterministic key order.
    pub fn iter(&self) -> impl Iterator<Item = (&ExpressionLocation, Observation)> {
        self.reads
            .iter()
            .map(|(location, observation)| (location, *observation))
    }
}
