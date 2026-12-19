// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free dispatch descriptors in the checked scope view (FR-400).

use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{Bounds, EffectiveId, Stop, StorageBudget, ValueType};
use ix_trace_rs::implements;

use crate::held::Held;

/// One source-free candidate selected by a checked dispatch table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DispatchCandidate {
    body: usize,
    precondition: Option<usize>,
    precondition_clauses: Vec<usize>,
}

impl DispatchCandidate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        body: usize,
        precondition: Option<usize>,
        precondition_clauses: Vec<usize>,
    ) -> Self {
        Self {
            body,
            precondition,
            precondition_clauses,
        }
    }

    /// Candidate body index in the checked function collection.
    pub const fn body(&self) -> usize {
        self.body
    }

    /// Effective-precondition function index, if evaluation has one.
    pub const fn precondition(&self) -> Option<usize> {
        self.precondition
    }

    /// Every precondition clause index contributing to the static call graph, in producer order.
    pub fn precondition_clauses(&self) -> &[usize] {
        &self.precondition_clauses
    }
}

/// Source-free linked dispatch candidates keyed by receiver identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DispatchTable {
    entries: Vec<(EffectiveId, DispatchCandidate)>,
    candidate_count: u64,
}

impl DispatchTable {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        entries: Vec<(EffectiveId, DispatchCandidate)>,
        candidate_count: u64,
    ) -> Self {
        Self {
            entries,
            candidate_count,
        }
    }

    /// The linked candidate for the receiver's most-specific runtime type.
    pub fn linked_for(&self, subtype: &EffectiveId) -> Option<&DispatchCandidate> {
        self.entries
            .iter()
            .find(|(key, _)| key == subtype)
            .map(|(_, candidate)| candidate)
    }

    /// Number of distinct candidates selected for dispatch charging.
    pub const fn candidate_count(&self) -> u64 {
        self.candidate_count
    }

    /// Every receiver and candidate pair in producer order.
    pub fn entries(&self) -> &[(EffectiveId, DispatchCandidate)] {
        &self.entries
    }
}

/// One FR-151 dispatch-eligible operation in a checked scope view.
///
/// This descriptor records the admitted signature and selected table. It
/// carries no source, checking, or dispatch behavior.
#[derive(Debug)]
pub struct DispatchOperation {
    /// The receiver's required static type, by its effective identity.
    pub receiver_type: EffectiveId,
    /// The unqualified member name a dispatch call site names.
    pub member: String,
    /// The declared parameter types, in order.
    pub parameters: Vec<ValueType>,
    /// Minimum number of positional arguments accepted by this signature.
    pub required_arity: usize,
    /// The declared result type.
    pub result: ValueType,
    /// The declaring model type selected for this operation family.
    pub selected_operation_owner: EffectiveId,
    /// The producer-selected operation member name.
    pub selected_operation: String,
    /// The dispatch table this operation's call sites resolve to.
    pub table: usize,
}

impl DispatchOperation {
    /// Copy this descriptor, its names and parameter types, under the
    /// caller's bounds and storage budget, holding the copied bytes under one
    /// lease.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-8")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        let mut held = Held::new(bounds, storage)?;
        let mut parameters = held.vector(self.parameters.len())?;
        for ty in &self.parameters {
            let ty = held.value_type(ty)?;
            parameters.push(ty);
        }
        Ok(Self {
            receiver_type: self.receiver_type.clone(),
            member: held.text(&self.member)?,
            parameters,
            required_arity: self.required_arity,
            result: held.value_type(&self.result)?,
            selected_operation_owner: self.selected_operation_owner.clone(),
            selected_operation: held.text(&self.selected_operation)?,
            table: self.table,
        })
    }
}
