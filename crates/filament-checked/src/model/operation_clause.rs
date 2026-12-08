// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked operation clause values (FR-400).

use super::observation::{Observation, Observations};
use crate::key::DeclarationKey;
use crate::node::CheckedBody;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, ValueType};
use filament_semantic_value::location::OperationClauseKind;
use ix_trace_rs::implements;

use crate::model::state_graph::StatePredicate;
use crate::node::CheckedNode;

/// A checked precondition or postcondition attached to a model operation.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedOperationClause {
    operation: DeclarationKey,
    declaring: EffectiveId,
    operation_name: String,
    kind: OperationClauseKind,
    position: usize,
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    observations: Observations,
    slots: usize,
    has_result: bool,
}
impl CheckedOperationClause {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        operation: DeclarationKey,
        declaring: EffectiveId,
        operation_name: String,
        kind: OperationClauseKind,
        position: usize,
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        observations: Observations,
        slots: usize,
        has_result: bool,
    ) -> Self {
        Self {
            operation,
            declaring,
            operation_name,
            kind,
            position,
            parameters,
            body,
            observations,
            slots,
            has_result,
        }
    }
    /// Declaring operation identity.
    pub fn operation(&self) -> &DeclarationKey {
        &self.operation
    }
    /// Type that declares the operation.
    pub fn declaring(&self) -> &EffectiveId {
        &self.declaring
    }
    /// Operation name.
    pub fn operation_name(&self) -> &str {
        &self.operation_name
    }
    /// Precondition or postcondition kind.
    pub const fn kind(&self) -> OperationClauseKind {
        self.kind
    }
    /// Zero-based position among this operation's clauses of the same kind.
    pub const fn position(&self) -> usize {
        self.position
    }
    /// Evaluation parameters in slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Checked Boolean expression.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }
    /// Expression observations keyed by their checked locations.
    pub fn reads(
        &self,
    ) -> impl Iterator<
        Item = (
            &filament_semantic_value::location::ExpressionLocation,
            Observation,
        ),
    > {
        self.observations.iter()
    }
    /// The observations keyed by model-read location, borrowed.
    #[implements("FR-400-AC-39")]
    pub fn read_observations(
        &self,
    ) -> &BTreeMap<filament_semantic_value::location::ExpressionLocation, Observation> {
        self.observations.as_map()
    }
    /// Number of evaluation slots.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Whether the operation has a result binder.
    pub const fn has_result(&self) -> bool {
        self.has_result
    }
}

impl StatePredicate for CheckedOperationClause {
    #[implements("FR-400-AC-42")]
    fn body(&self) -> Option<CheckedNode<'_>> {
        Some(self.body.root())
    }
    #[implements("FR-400-AC-42")]
    fn slots(&self) -> usize {
        self.slots
    }
}
