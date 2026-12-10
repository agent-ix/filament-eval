// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked refinement-row projections (FR-400).

use super::observation::{Observation, Observations};
use super::protocol::ProtocolNodeId;
use crate::key::DeclarationKey;
use crate::node::CheckedBody;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{EffectiveId, IntegerInterval, NodeKey, Value, ValueType};
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug, With};
use ix_trace_rs::implements;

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

/// A resolved population row of a checked refinement.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedPopulationRow {
    abstract_population: DeclarationKey,
    order_key: NodeKey,
    concrete_population: DeclarationKey,
}

impl DebugWith for CheckedPopulationRow {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            abstract_population,
            order_key,
            concrete_population,
        } = self;
        f.debug_struct("CheckedPopulationRow")
            .field("abstract_population", abstract_population)
            .field("order_key", &NodeKeyDebug(order_key, table))
            .field("concrete_population", concrete_population)
            .finish()
    }
}

impl fmt::Debug for CheckedPopulationRow {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedPopulationRow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        abstract_population: DeclarationKey,
        order_key: NodeKey,
        concrete_population: DeclarationKey,
    ) -> Self {
        Self {
            abstract_population,
            order_key,
            concrete_population,
        }
    }
    /// Abstract population identity.
    pub fn abstract_population(&self) -> &DeclarationKey {
        &self.abstract_population
    }
    /// Canonical order key.
    pub fn order_key(&self) -> &NodeKey {
        &self.order_key
    }
    /// Concrete source population identity.
    pub fn concrete_population(&self) -> &DeclarationKey {
        &self.concrete_population
    }
}

/// One field expression of a checked refinement object row.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedFieldRow {
    field: DeclarationKey,
    expression: CheckedRow,
}
impl CheckedFieldRow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(field: DeclarationKey, expression: CheckedRow) -> Self {
        Self { field, expression }
    }
    /// Abstract field identity.
    pub fn field(&self) -> &DeclarationKey {
        &self.field
    }
    /// Checked expression over the concrete object.
    pub fn expression(&self) -> &CheckedRow {
        &self.expression
    }
}

/// One object mapping in a checked refinement.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedObjectRow {
    abstract_type: DeclarationKey,
    concrete_type: DeclarationKey,
    fields: Vec<CheckedFieldRow>,
    hidden: Vec<DeclarationKey>,
}
impl CheckedObjectRow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        abstract_type: DeclarationKey,
        concrete_type: DeclarationKey,
        fields: Vec<CheckedFieldRow>,
        hidden: Vec<DeclarationKey>,
    ) -> Self {
        Self {
            abstract_type,
            concrete_type,
            fields,
            hidden,
        }
    }
    /// Abstract object type.
    pub fn abstract_type(&self) -> &DeclarationKey {
        &self.abstract_type
    }
    /// Concrete object type.
    pub fn concrete_type(&self) -> &DeclarationKey {
        &self.concrete_type
    }
    /// Visible field mappings in source order.
    pub fn fields(&self) -> &[CheckedFieldRow] {
        &self.fields
    }
    /// Abstract fields without a mapping.
    pub fn hidden(&self) -> &[DeclarationKey] {
        &self.hidden
    }
}

/// Concrete execution class named by one refinement step row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedProtocolStepKind {
    Event,
    Send,
    Receive,
    Fork,
    Join,
    Timeout,
    Finish,
}

/// Channel execution class named by one refinement step row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedChannelStepKind {
    Duplicate,
    Lose,
}

/// Replicated-role execution class named by one refinement step row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedRoleStepKind {
    Spawn,
    Retire,
}

/// Memory-model execution class named by one refinement step row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedMemoryStepKind {
    Drain,
    Flush,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedStepClass {
    Operation(DeclarationKey),
    AttemptNode(ProtocolNodeId),
    CompensationAttempt(String),
    CompensationEnd(String),
    CompensationFail(String),
    CompensationTimeout(String),
    CompensationExpire(String),
    ProtocolNode {
        kind: CheckedProtocolStepKind,
        node: ProtocolNodeId,
    },
    Channel {
        kind: CheckedChannelStepKind,
        channel: String,
    },
    Role {
        kind: CheckedRoleStepKind,
        role: String,
    },
    Trigger,
    MemoryStep(CheckedMemoryStepKind),
}

/// Target of one checked refinement step row.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedStepTarget {
    Abstract {
        operation: DeclarationKey,
        target_type: DeclarationKey,
        receiver: Box<CheckedRow>,
        arguments: Vec<Option<CheckedRow>>,
        binds_result: bool,
    },
    Node {
        protocol: String,
        node: String,
        arguments: Vec<Option<CheckedRow>>,
    },
    Stutter,
    Any,
}

/// One checked step mapping without its lowering metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedStepRow {
    class: CheckedStepClass,
    target: CheckedStepTarget,
    spelling: String,
}
impl CheckedStepRow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        class: CheckedStepClass,
        target: CheckedStepTarget,
        spelling: String,
    ) -> Self {
        Self {
            class,
            target,
            spelling,
        }
    }
    /// The authored spelling of the row.
    pub fn spelling(&self) -> &str {
        &self.spelling
    }
    /// Resolved concrete step class.
    pub fn class(&self) -> &CheckedStepClass {
        &self.class
    }
    /// Resolved abstract target.
    pub fn target(&self) -> &CheckedStepTarget {
        &self.target
    }
}

/// Update of a refinement history field on one concrete operation.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedHistoryUpdate {
    operation: DeclarationKey,
    expression: CheckedRow,
}
impl CheckedHistoryUpdate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(operation: DeclarationKey, expression: CheckedRow) -> Self {
        Self {
            operation,
            expression,
        }
    }
    /// Concrete operation identity.
    pub fn operation(&self) -> &DeclarationKey {
        &self.operation
    }
    /// Checked update expression.
    pub fn expression(&self) -> &CheckedRow {
        &self.expression
    }
}

/// One checked refinement history field.
#[derive(Clone, Debug)]
pub struct CheckedHistoryRow {
    object_type: DeclarationKey,
    field: String,
    declared: ValueType,
    initial: Value,
    updates: Vec<CheckedHistoryUpdate>,
}
impl CheckedHistoryRow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        object_type: DeclarationKey,
        field: String,
        declared: ValueType,
        initial: Value,
        updates: Vec<CheckedHistoryUpdate>,
    ) -> Self {
        Self {
            object_type,
            field,
            declared,
            initial,
            updates,
        }
    }
    /// Concrete object type receiving the history field.
    pub fn object_type(&self) -> &DeclarationKey {
        &self.object_type
    }
    /// History field name.
    pub fn field(&self) -> &str {
        &self.field
    }
    /// Declared history type.
    pub fn declared(&self) -> &ValueType {
        &self.declared
    }
    /// Initial value of the field.
    pub fn initial(&self) -> &Value {
        &self.initial
    }
    /// Operation updates in declaration order.
    pub fn updates(&self) -> &[CheckedHistoryUpdate] {
        &self.updates
    }
}

/// Evaluator-readable outer owner for checked refinement rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefinementEmissionFailure {
    /// No checked model subject was selected.
    MissingSubject,
    /// The source rows have not been lowered to node keys.
    MissingRows,
    /// A checked row or identity could not be encoded.
    Encoding,
}

/// Identity and proof eligibility of a refinement's emitted V2 node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RefinementEmission<'a> {
    identity: &'a NodeKey,
    proof_eligible: bool,
}
impl<'a> RefinementEmission<'a> {
    /// Emitted refinement node identity.
    pub const fn identity(self) -> &'a NodeKey {
        self.identity
    }
    /// Whether the emitted refinement is eligible for proof.
    pub const fn proof_eligible(self) -> bool {
        self.proof_eligible
    }
}

/// Evaluator-readable outer owner for checked refinement rows and identity.
#[derive(Clone)]
pub struct CheckedRefinement {
    name: String,
    abstract_model: String,
    concrete_model: String,
    populations: Vec<CheckedPopulationRow>,
    objects: Vec<CheckedObjectRow>,
    steps: Vec<CheckedStepRow>,
    history: Vec<CheckedHistoryRow>,
    identity: Option<NodeKey>,
    abstract_protocol: Option<NodeKey>,
    concrete_protocol: Option<NodeKey>,
    abstract_subject: Option<NodeKey>,
    concrete_subject: Option<NodeKey>,
    proof_eligible: bool,
    emission_failure: Option<RefinementEmissionFailure>,
    concrete_object_types: Vec<EffectiveId>,
}

impl DebugWith for CheckedRefinement {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            name,
            abstract_model,
            concrete_model,
            populations,
            objects,
            steps,
            history,
            concrete_object_types,
            concrete_protocol,
            abstract_protocol,
            abstract_subject,
            concrete_subject,
            identity,
            proof_eligible,
            emission_failure,
        } = self;
        f.debug_struct("CheckedRefinement")
            .field("name", name)
            .field("abstract_model", abstract_model)
            .field("concrete_model", concrete_model)
            .field("populations", &With(populations, table))
            .field("objects", objects)
            .field("steps", steps)
            .field("history", history)
            .field("concrete_object_types", concrete_object_types)
            .field(
                "concrete_protocol",
                &concrete_protocol
                    .as_ref()
                    .map(|key| NodeKeyDebug(key, table)),
            )
            .field(
                "abstract_protocol",
                &abstract_protocol
                    .as_ref()
                    .map(|key| NodeKeyDebug(key, table)),
            )
            .field(
                "abstract_subject",
                &abstract_subject
                    .as_ref()
                    .map(|key| NodeKeyDebug(key, table)),
            )
            .field(
                "concrete_subject",
                &concrete_subject
                    .as_ref()
                    .map(|key| NodeKeyDebug(key, table)),
            )
            .field(
                "identity",
                &identity.as_ref().map(|key| NodeKeyDebug(key, table)),
            )
            .field("proof_eligible", proof_eligible)
            .field("emission_failure", emission_failure)
            .finish()
    }
}

impl fmt::Debug for CheckedRefinement {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedRefinement {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        name: String,
        abstract_model: String,
        concrete_model: String,
        populations: Vec<CheckedPopulationRow>,
        objects: Vec<CheckedObjectRow>,
        steps: Vec<CheckedStepRow>,
        history: Vec<CheckedHistoryRow>,
        identity: Option<NodeKey>,
        abstract_protocol: Option<NodeKey>,
        concrete_protocol: Option<NodeKey>,
        abstract_subject: Option<NodeKey>,
        concrete_subject: Option<NodeKey>,
        proof_eligible: bool,
        emission_failure: Option<RefinementEmissionFailure>,
        concrete_object_types: Vec<EffectiveId>,
    ) -> Self {
        Self {
            name,
            abstract_model,
            concrete_model,
            populations,
            objects,
            steps,
            history,
            identity,
            abstract_protocol,
            concrete_protocol,
            abstract_subject,
            concrete_subject,
            proof_eligible,
            emission_failure,
            concrete_object_types,
        }
    }
    /// The concrete model's object types, in checker order.
    #[implements("FR-400-AC-52")]
    pub fn concrete_object_types(&self) -> &[EffectiveId] {
        &self.concrete_object_types
    }
    /// Refinement declaration name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Abstract model alias.
    pub fn abstract_model(&self) -> &str {
        &self.abstract_model
    }
    /// Concrete model alias.
    pub fn concrete_model(&self) -> &str {
        &self.concrete_model
    }
    /// Population mappings in source order.
    pub fn populations(&self) -> &[CheckedPopulationRow] {
        &self.populations
    }
    /// Object mappings in source order.
    pub fn objects(&self) -> &[CheckedObjectRow] {
        &self.objects
    }
    /// Step mappings in source order.
    pub fn steps(&self) -> &[CheckedStepRow] {
        &self.steps
    }
    /// History rows in source order.
    pub fn history(&self) -> &[CheckedHistoryRow] {
        &self.history
    }
    /// Lowered refinement node identity when available.
    pub fn identity(&self) -> Option<&NodeKey> {
        self.identity.as_ref()
    }
    /// Abstract protocol node when the refinement selects a protocol subject.
    pub fn abstract_protocol(&self) -> Option<&NodeKey> {
        self.abstract_protocol.as_ref()
    }
    /// Concrete protocol node when the refinement selects a protocol subject.
    pub fn concrete_protocol(&self) -> Option<&NodeKey> {
        self.concrete_protocol.as_ref()
    }
    /// Abstract model root identity when available.
    pub fn abstract_subject(&self) -> Option<&NodeKey> {
        self.abstract_subject.as_ref()
    }
    /// Concrete model root identity when available.
    pub fn concrete_subject(&self) -> Option<&NodeKey> {
        self.concrete_subject.as_ref()
    }
    /// Emitted refinement identity and proof eligibility, or the checked reason emission is unavailable.
    pub fn emission(&self) -> Result<RefinementEmission<'_>, RefinementEmissionFailure> {
        if let Some(failure) = self.emission_failure {
            return Err(failure);
        }
        let identity = self
            .identity
            .as_ref()
            .ok_or(RefinementEmissionFailure::MissingRows)?;
        Ok(RefinementEmission {
            identity,
            proof_eligible: self.proof_eligible,
        })
    }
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
