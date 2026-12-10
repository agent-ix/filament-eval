// SPDX-License-Identifier: AGPL-3.0-or-later
//! The resolved time units of a checked package (FR-230, FR-251).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;

use filament_exact::Rational;
use ix_trace_rs::implements;

/// What a unit name means as a time unit, in the order the checker decides it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeUnitScale<'a> {
    /// No base `Time` dimension applies to the name.
    NoTimeDimension,
    /// No declared unit has the name.
    Unknown,
    /// The unit is declared and is no linear unit of that `Time` dimension.
    Unreadable,
    /// The exact scale from the unit to its root: `root = scale * unit`.
    Scale(&'a Rational),
}

/// Every declared unit's resolved scale, with the owners that declare a
/// `Time` dimension.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimeUnitTable {
    base_time: bool,
    time_owners: BTreeSet<String>,
    units: BTreeMap<String, Option<Rational>>,
}

impl TimeUnitTable {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        base_time: bool,
        time_owners: BTreeSet<String>,
        units: BTreeMap<String, Option<Rational>>,
    ) -> Self {
        Self {
            base_time,
            time_owners,
            units,
        }
    }

    /// The meaning of the unit `name`. An `owner::unit` name reads its
    /// owner's `Time` dimension, else the base one.
    #[implements("FR-230-AC-5")]
    pub fn scale(&self, name: &str) -> TimeUnitScale<'_> {
        let owned = name
            .split_once("::")
            .is_some_and(|(owner, _)| self.time_owners.contains(owner));
        if !owned && !self.base_time {
            return TimeUnitScale::NoTimeDimension;
        }
        match self.units.get(name) {
            None => TimeUnitScale::Unknown,
            Some(None) => TimeUnitScale::Unreadable,
            Some(Some(scale)) => TimeUnitScale::Scale(scale),
        }
    }
}
