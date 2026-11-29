// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free synthesized plan shape values read by evaluators (FR-400).

use crate::key::DeclarationKey;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, NodeKey, ValueType};

/// One operation that a plan step can invoke.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanOperation {
    declaring: EffectiveId,
    name: String,
    parameters: Vec<(String, ValueType)>,
}
impl PlanOperation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declaring: EffectiveId,
        name: String,
        parameters: Vec<(String, ValueType)>,
    ) -> Self {
        Self {
            declaring,
            name,
            parameters,
        }
    }
    /// Declaring object type.
    pub fn declaring(&self) -> &EffectiveId {
        &self.declaring
    }
    /// Operation name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Parameters in declaration order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
}

/// One population listed by a plan's state record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanPopulation {
    field: String,
    key: DeclarationKey,
    object: EffectiveId,
}
impl PlanPopulation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(field: String, key: DeclarationKey, object: EffectiveId) -> Self {
        Self { field, key, object }
    }
    /// State-record field name.
    pub fn field(&self) -> &str {
        &self.field
    }
    /// Population declaration key.
    pub fn key(&self) -> &DeclarationKey {
        &self.key
    }
    /// Population member object type.
    pub fn object(&self) -> &EffectiveId {
        &self.object
    }
}

/// Evaluator-readable declaration shape for one synthesized plan value.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanShape {
    plan: NodeKey,
    state: NodeKey,
    step: NodeKey,
    arguments: NodeKey,
    receiver_type: Option<ValueType>,
    receiver_union: Option<NodeKey>,
    receiver_cases: Vec<(EffectiveId, String)>,
    grammar: EffectiveId,
    inline: Vec<String>,
    objects: BTreeMap<EffectiveId, NodeKey>,
    populations: Vec<PlanPopulation>,
    operations: Vec<PlanOperation>,
    argument_fields: Vec<(String, ValueType)>,
}
impl PlanShape {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        plan: NodeKey,
        state: NodeKey,
        step: NodeKey,
        arguments: NodeKey,
        receiver_type: Option<ValueType>,
        receiver_union: Option<NodeKey>,
        receiver_cases: Vec<(EffectiveId, String)>,
        grammar: EffectiveId,
        inline: Vec<String>,
        objects: BTreeMap<EffectiveId, NodeKey>,
        populations: Vec<PlanPopulation>,
        operations: Vec<PlanOperation>,
        argument_fields: Vec<(String, ValueType)>,
    ) -> Self {
        Self {
            plan,
            state,
            step,
            arguments,
            receiver_type,
            receiver_union,
            receiver_cases,
            grammar,
            inline,
            objects,
            populations,
            operations,
            argument_fields,
        }
    }
    /// Plan record node.
    pub fn plan(&self) -> &NodeKey {
        &self.plan
    }
    /// Model state record node.
    pub fn state(&self) -> &NodeKey {
        &self.state
    }
    /// Step record node.
    pub fn step(&self) -> &NodeKey {
        &self.step
    }
    /// Step argument record node.
    pub fn arguments(&self) -> &NodeKey {
        &self.arguments
    }
    /// Receiver value type when the model has receiver operations.
    pub fn receiver_type(&self) -> Option<&ValueType> {
        self.receiver_type.as_ref()
    }
    /// Receiver union node when heterogeneous receivers require one.
    pub fn receiver_union(&self) -> Option<&NodeKey> {
        self.receiver_union.as_ref()
    }
    /// Receiver union cases in operation declaration order.
    pub fn receiver_cases(&self) -> &[(EffectiveId, String)] {
        &self.receiver_cases
    }
    /// Grammar object type.
    pub fn grammar(&self) -> &EffectiveId {
        &self.grammar
    }
    /// Grammar attributes inlined into each state.
    pub fn inline(&self) -> &[String] {
        &self.inline
    }
    /// Object type to generated record node mapping.
    pub fn objects(&self) -> &BTreeMap<EffectiveId, NodeKey> {
        &self.objects
    }
    /// Model populations in state-record order.
    pub fn populations(&self) -> &[PlanPopulation] {
        &self.populations
    }
    /// Invocable operations in declaration order.
    pub fn operations(&self) -> &[PlanOperation] {
        &self.operations
    }
    /// Argument-record fields and types.
    pub fn argument_fields(&self) -> &[(String, ValueType)] {
        &self.argument_fields
    }
}

/// A checked plan value and its evaluator-readable declaration shape.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedPlan {
    shape: PlanShape,
}
impl CheckedPlan {
    #[cfg(feature = "construct")]
    pub(crate) fn new(shape: PlanShape) -> Self {
        Self { shape }
    }
    /// Plan value's declarations.
    pub fn shape(&self) -> &PlanShape {
        &self.shape
    }
}
