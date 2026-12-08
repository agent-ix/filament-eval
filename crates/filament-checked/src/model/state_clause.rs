// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluator-facing checked state clause values (FR-400).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};

use filament_exact::{EffectiveId, NodeKey, Origin, ValueType};
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::temporal::StateClauseKind;
use ix_trace_rs::implements;

use crate::model::observation::{Observation, Observations};
use crate::model::operation::ClauseOperation;
use crate::node::{AuthoredBound, CheckedBody};

/// One checked invariant, constraint, precondition, or postcondition.
/// Source spans remain checker-side and are keyed by this record's identity.
#[derive(Clone, PartialEq)]
pub struct CheckedStateClause {
    name: String,
    kind: StateClauseKind,
    context: EffectiveId,
    operation: Option<ClauseOperation>,
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
    observations: Observations,
    identity: NodeKey,
    claim: Origin,
    has_result: bool,
    bounds: Vec<AuthoredBound>,
}

impl DebugWith for CheckedStateClause {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            name,
            kind,
            context,
            operation,
            parameters,
            body,
            slots,
            observations,
            identity,
            claim,
            has_result,
            bounds,
        } = self;
        f.debug_struct("CheckedStateClause")
            .field("name", name)
            .field("kind", kind)
            .field("context", context)
            .field("operation", operation)
            .field("parameters", parameters)
            .field("body", body)
            .field("slots", slots)
            .field("observations", observations)
            .field("identity", &NodeKeyDebug(identity, table))
            .field("claim", claim)
            .field("has_result", has_result)
            .field("bounds", bounds)
            .finish()
    }
}

impl fmt::Debug for CheckedStateClause {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedStateClause {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        name: String,
        kind: StateClauseKind,
        context: EffectiveId,
        operation: Option<ClauseOperation>,
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        observations: Observations,
        identity: NodeKey,
        claim: Origin,
        has_result: bool,
        bounds: Vec<AuthoredBound>,
    ) -> Self {
        Self {
            name,
            kind,
            context,
            operation,
            parameters,
            body,
            slots,
            observations,
            identity,
            claim,
            has_result,
            bounds,
        }
    }

    /// Return the declared clause name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return the clause kind.
    pub const fn kind(&self) -> StateClauseKind {
        self.kind
    }

    /// Return whether the clause is an invariant.
    pub const fn is_invariant(&self) -> bool {
        matches!(self.kind, StateClauseKind::Invariant)
    }

    /// Return the observation selected by the clause kind.
    pub const fn observation(&self) -> Observation {
        match self.kind {
            StateClauseKind::Invariant | StateClauseKind::Constraint => Observation::Current,
            StateClauseKind::Precondition => Observation::Pre,
            StateClauseKind::Postcondition => Observation::Post,
        }
    }

    /// Return the context object's effective identity.
    pub fn context(&self) -> &EffectiveId {
        &self.context
    }

    /// Return the operation named by a precondition or postcondition.
    pub fn operation(&self) -> Option<&ClauseOperation> {
        self.operation.as_ref()
    }

    /// Return the clause's self, result, and operation parameters in slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// Return the checked Boolean expression body.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }

    /// Return the evaluation slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }

    /// Return each model-read location with the observation it uses.
    pub fn reads(&self) -> impl Iterator<Item = (&ExpressionLocation, Observation)> {
        self.observations.iter()
    }

    /// The observations keyed by model-read location, borrowed.
    #[implements("FR-400-AC-39")]
    pub fn read_observations(
        &self,
    ) -> &alloc::collections::BTreeMap<ExpressionLocation, Observation> {
        self.observations.as_map()
    }

    /// Return the state-clause node identity.
    pub fn identity(&self) -> &NodeKey {
        &self.identity
    }

    /// Return the claim occurrence on the state-clause node.
    pub fn claim(&self) -> &Origin {
        &self.claim
    }

    /// Return whether this postcondition binds the operation result slot.
    pub const fn binds_result(&self) -> bool {
        self.has_result
    }

    /// Return authored population bounds in their checked order.
    pub fn population_bounds(&self) -> &[AuthoredBound] {
        &self.bounds
    }
}
