// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked refinement-row projections (FR-400).

use super::observation::{Observation, Observations};
use crate::key::DeclarationKey;
use crate::node::CheckedBody;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, IntegerInterval, ValueType};
use filament_semantic_value::location::ExpressionLocation;

/// A population-dependent result used by one checked refinement row.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum PopulationValue {
    Objects,
    Count,
    Sum { summand: IntegerInterval },
}

/// Population-use evidence without its source span.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedPopulationUse {
    row: String,
    population: String,
    key: DeclarationKey,
    member: EffectiveId,
    value: PopulationValue,
    required: ValueType,
}
impl CheckedPopulationUse {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        row: String,
        population: String,
        key: DeclarationKey,
        member: EffectiveId,
        value: PopulationValue,
        required: ValueType,
    ) -> Self {
        Self {
            row,
            population,
            key,
            member,
            value,
            required,
        }
    }
    /// Refinement row using this population.
    pub fn row(&self) -> &str {
        &self.row
    }
    /// Population name.
    pub fn population(&self) -> &str {
        &self.population
    }
    /// Population declaration identity.
    pub fn key(&self) -> &DeclarationKey {
        &self.key
    }
    /// Population member type.
    pub fn member(&self) -> &EffectiveId {
        &self.member
    }
    /// Population-dependent value kind.
    pub fn value(&self) -> &PopulationValue {
        &self.value
    }
    /// Required admitted value type.
    pub fn required(&self) -> &ValueType {
        &self.required
    }
}

/// One checked refinement row without source spans or syntax.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedRow {
    name: String,
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
    population_uses: Vec<CheckedPopulationUse>,
    observations: Observations,
    slot_names: Vec<String>,
}
impl CheckedRow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        population_uses: Vec<CheckedPopulationUse>,
        observations: Observations,
        slot_names: Vec<String>,
    ) -> Self {
        Self {
            name,
            parameters,
            body,
            slots,
            population_uses,
            observations,
            slot_names,
        }
    }
    /// Enclosing refinement row label.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Parameters in evaluation-slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Checked expression body.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }
    /// Evaluation-slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Population-size-dependent uses.
    pub fn population_uses(&self) -> &[CheckedPopulationUse] {
        &self.population_uses
    }
    /// Model-read observations keyed by expression location.
    pub fn reads(&self) -> impl Iterator<Item = (&ExpressionLocation, Observation)> {
        self.observations.iter()
    }
    /// Slot names in index order.
    pub fn slot_names(&self) -> &[String] {
        &self.slot_names
    }
}
