// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared checked population-domain value used by clause claims (FR-400).

use filament_exact::EffectiveId;
use filament_exact::Identifier;

/// A population domain carried by a checked claim.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PopulationDomain {
    object: EffectiveId,
    ordinal: usize,
    maximum: Option<u64>,
}

impl PopulationDomain {
    #[cfg(feature = "construct")]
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

/// An authored upper bound on one model population.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedPopulationBound {
    label: alloc::string::String,
    model: alloc::string::String,
    population: Identifier,
    maximum: u64,
}

impl CheckedPopulationBound {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        label: alloc::string::String,
        model: alloc::string::String,
        population: Identifier,
        maximum: u64,
    ) -> Self {
        Self {
            label,
            model,
            population,
            maximum,
        }
    }

    /// Return the bound declaration's label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Return the selected model alias.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Return the population artifact identity.
    pub fn population(&self) -> &Identifier {
        &self.population
    }

    /// Return the inclusive maximum object count.
    pub const fn maximum(&self) -> u64 {
        self.maximum
    }
}
