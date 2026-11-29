// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared checked population-domain value used by clause claims (FR-400).

use filament_exact::EffectiveId;

/// A population domain carried by a checked claim.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PopulationDomain {
    object: EffectiveId,
    ordinal: usize,
    maximum: Option<u64>,
}

impl PopulationDomain {
    pub(crate) fn new(object: EffectiveId, ordinal: usize, maximum: Option<u64>) -> Self {
        Self {
            object,
            ordinal,
            maximum,
        }
    }

    /// Return the population's declared object type identity.
    pub fn object(&self) -> EffectiveId {
        self.object.clone()
    }

    /// Return the population's ordinal in its package.
    pub const fn ordinal(&self) -> usize {
        self.ordinal
    }

    /// Return the authored maximum, if one exists.
    pub const fn maximum(&self) -> Option<u64> {
        self.maximum
    }
}
