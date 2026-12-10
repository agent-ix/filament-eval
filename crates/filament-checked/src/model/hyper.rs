// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked hyperproperty values read by evaluators (FR-400).

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::NodeKey;
use filament_exact::{EffectiveId, ValueType};
use filament_semantic_value::fairness::FairnessConstraint;
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::implements;

use super::observation::Observation;
use super::operation::OperationKey;
use super::temporal::{FormulaNodeId, TemporalClaim, TemporalProfile};
use crate::node::CheckedBody;

/// An admitted hyperproperty quantifier kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuantifierKind {
    /// Universal quantification.
    Forall,
    /// Existential quantification.
    Exists,
}

/// An object parameter bound by a hyperproperty.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectParameter {
    name: String,
    alias: String,
    object: EffectiveId,
}

impl ObjectParameter {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: String, alias: String, object: EffectiveId) -> Self {
        Self {
            name,
            alias,
            object,
        }
    }

    /// Parameter name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The model alias whose model declares the type.
    #[implements("FR-400-AC-51")]
    pub fn alias(&self) -> &str {
        &self.alias
    }
    /// Admitted object type.
    pub fn object(&self) -> &EffectiveId {
        &self.object
    }
}

/// One checked quantifier and its resolved fairness constraints.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedQuantifier {
    kind: QuantifierKind,
    variable: String,
    model_alias: String,
    fairness: Vec<FairnessConstraint>,
}

impl CheckedQuantifier {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        kind: QuantifierKind,
        variable: String,
        model_alias: String,
        fairness: Vec<FairnessConstraint>,
    ) -> Self {
        Self {
            kind,
            variable,
            model_alias,
            fairness,
        }
    }
    /// Quantifier kind.
    pub const fn kind(&self) -> QuantifierKind {
        self.kind
    }
    /// Bound trace variable.
    pub fn variable(&self) -> &str {
        &self.variable
    }
    /// Selected model alias.
    pub fn model_alias(&self) -> &str {
        &self.model_alias
    }
    /// Resolved fairness set in admitted order.
    pub fn fairness(&self) -> &[FairnessConstraint] {
        &self.fairness
    }
}

/// The evaluator-readable value of a step-label argument read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArgumentRead {
    trace: String,
    operation: OperationKey,
    parameter: String,
    index: usize,
    parameter_type: ValueType,
}

impl ArgumentRead {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        trace: String,
        operation: OperationKey,
        parameter: String,
        index: usize,
        parameter_type: ValueType,
    ) -> Self {
        Self {
            trace,
            operation,
            parameter,
            index,
            parameter_type,
        }
    }
    /// Trace variable.
    pub fn trace(&self) -> &str {
        &self.trace
    }
    /// Operation identity.
    pub fn operation(&self) -> &OperationKey {
        &self.operation
    }
    /// Parameter name.
    pub fn parameter(&self) -> &str {
        &self.parameter
    }
    /// Parameter position.
    pub const fn index(&self) -> usize {
        self.index
    }
    /// Parameter's admitted type.
    pub fn parameter_type(&self) -> &ValueType {
        &self.parameter_type
    }
}

/// A source-free step-label read used by a checked relation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StepRead {
    /// Read the operation label.
    Operation {
        /// Trace variable.
        trace: String,
    },
    /// Read the receiver key.
    Receiver {
        /// Trace variable.
        trace: String,
        /// Admitted receiver object type.
        object: EffectiveId,
    },
    /// Read one operation argument.
    Argument(Box<ArgumentRead>),
    /// Match the stutter label.
    Stutter,
}

/// One checked conjunct of the source `match` expression, with syntax and spans removed.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedStepPredicate {
    variables: Vec<String>,
    reads: Vec<StepRead>,
    slots: Vec<StepRead>,
    condition: crate::node::CheckedBody,
    condition_slots: usize,
}
impl CheckedStepPredicate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        variables: Vec<String>,
        reads: Vec<StepRead>,
        slots: Vec<StepRead>,
        condition: crate::node::CheckedBody,
        condition_slots: usize,
    ) -> Self {
        Self {
            variables,
            reads,
            slots,
            condition,
            condition_slots,
        }
    }
    /// Trace variables read by this conjunct.
    pub fn variables(&self) -> &[String] {
        &self.variables
    }
    /// Typed step-label reads in source order.
    pub fn reads(&self) -> &[StepRead] {
        &self.reads
    }
    /// Distinct step reads used as condition slots.
    pub fn slots(&self) -> &[StepRead] {
        &self.slots
    }
    /// Checked Boolean condition.
    pub fn condition(&self) -> (&crate::node::CheckedBody, usize) {
        (&self.condition, self.condition_slots)
    }
}

/// One package-form `match` conjunct: a lowered Boolean node over step-label slots.
///
/// Mirrors `CheckedHyperClause::package_atoms`: the condition is a node key and
/// slot count instead of a source-lowered [`CheckedBody`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageStepPredicate {
    variables: Vec<String>,
    reads: Vec<StepRead>,
    slots: Vec<StepRead>,
    condition: NodeKey,
    condition_slots: usize,
}
impl PackageStepPredicate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        variables: Vec<String>,
        reads: Vec<StepRead>,
        slots: Vec<StepRead>,
        condition: NodeKey,
        condition_slots: usize,
    ) -> Self {
        Self {
            variables,
            reads,
            slots,
            condition,
            condition_slots,
        }
    }
    /// Trace variables read by this conjunct.
    pub fn variables(&self) -> &[String] {
        &self.variables
    }
    /// Typed step-label reads in source order.
    pub fn reads(&self) -> &[StepRead] {
        &self.reads
    }
    /// Distinct step reads used as condition slots.
    pub fn slots(&self) -> &[StepRead] {
        &self.slots
    }
    /// Package condition node and its slot count.
    pub fn condition(&self) -> (&NodeKey, usize) {
        (&self.condition, self.condition_slots)
    }
}

/// Package-form `match` conjuncts and `align_skip` operations of a hyperproperty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PackageSteps {
    mu_universal: Vec<PackageStepPredicate>,
    mu_existential: Vec<PackageStepPredicate>,
    align_skip: Vec<NodeKey>,
}
impl PackageSteps {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        mu_universal: Vec<PackageStepPredicate>,
        mu_existential: Vec<PackageStepPredicate>,
        align_skip: Vec<NodeKey>,
    ) -> Self {
        Self {
            mu_universal,
            mu_existential,
            align_skip,
        }
    }
    /// Package conjuncts that read universal variables only.
    pub fn mu_universal(&self) -> &[PackageStepPredicate] {
        &self.mu_universal
    }
    /// Package conjuncts that read an existential variable.
    pub fn mu_existential(&self) -> &[PackageStepPredicate] {
        &self.mu_existential
    }
    /// Operation anchors skipped during alignment.
    pub fn align_skip(&self) -> &[NodeKey] {
        &self.align_skip
    }
}

/// A permutation generator for interchangeable universal traces.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CopyGenerator {
    first: usize,
    second: usize,
    atoms: Vec<usize>,
}

impl CopyGenerator {
    #[cfg(feature = "construct")]
    pub(crate) fn new(first: usize, second: usize, atoms: Vec<usize>) -> Self {
        Self {
            first,
            second,
            atoms,
        }
    }
    /// First quantifier position.
    pub const fn first(&self) -> usize {
        self.first
    }
    /// Second quantifier position.
    pub const fn second(&self) -> usize {
        self.second
    }
    /// Atom permutation in formula-arena order.
    pub fn atoms(&self) -> &[usize] {
        &self.atoms
    }
}

/// Universals which can be swapped without changing the formula.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CopyGroup {
    classes: Vec<Vec<String>>,
    generators: Vec<CopyGenerator>,
}

impl CopyGroup {
    #[cfg(feature = "construct")]
    pub(crate) fn new(classes: Vec<Vec<String>>, generators: Vec<CopyGenerator>) -> Self {
        Self {
            classes,
            generators,
        }
    }
    /// Swap classes in quantifier order.
    pub fn classes(&self) -> &[Vec<String>] {
        &self.classes
    }
    /// Generators for the symmetric groups.
    pub fn generators(&self) -> &[CopyGenerator] {
        &self.generators
    }
}

/// One slot shared by every atom of a checked hyperproperty.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AtomSlot {
    trace: usize,
    parameter: usize,
}
impl AtomSlot {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(trace: usize, parameter: usize) -> Self {
        Self { trace, parameter }
    }
    /// Trace variable position in quantifier order.
    pub const fn trace(self) -> usize {
        self.trace
    }
    /// Object parameter position.
    pub const fn parameter(self) -> usize {
        self.parameter
    }
}

/// A checked holds-atom body and its component routing.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedAtomCondition {
    body: crate::node::CheckedBody,
    slots: usize,
    components: BTreeMap<ExpressionLocation, usize>,
}
impl CheckedAtomCondition {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        body: crate::node::CheckedBody,
        slots: usize,
        components: BTreeMap<ExpressionLocation, usize>,
    ) -> Self {
        Self {
            body,
            slots,
            components,
        }
    }
    /// Checked Boolean condition.
    pub fn body(&self) -> &crate::node::CheckedBody {
        &self.body
    }
    /// Evaluation slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Trace component selected for each checked model read.
    pub fn components(&self) -> &BTreeMap<ExpressionLocation, usize> {
        &self.components
    }
}

/// Normal-form identity members of a checked hyperproperty.
///
/// Equality compares every member held here. A parameter's overlapping
/// populations are a checker-side fact and no part of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HyperIdentity {
    aliases: Vec<String>,
    parameters: Vec<ObjectParameter>,
    prefix: Vec<(QuantifierKind, String, Vec<FairnessConstraint>)>,
    mu_universal: Vec<u8>,
    mu_existential: Vec<u8>,
    align_skip: Vec<OperationKey>,
    body: Vec<u8>,
    package_steps: PackageSteps,
}
impl HyperIdentity {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        aliases: Vec<String>,
        parameters: Vec<ObjectParameter>,
        prefix: Vec<(QuantifierKind, String, Vec<FairnessConstraint>)>,
        mu_universal: Vec<u8>,
        mu_existential: Vec<u8>,
        align_skip: Vec<OperationKey>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            aliases,
            parameters,
            prefix,
            mu_universal,
            mu_existential,
            align_skip,
            body,
            package_steps: PackageSteps::default(),
        }
    }
    #[cfg(feature = "construct")]
    pub(crate) fn with_package_steps(mut self, package_steps: PackageSteps) -> Self {
        self.package_steps = package_steps;
        self
    }
    /// Package-form match conjuncts and align-skip operations; part of identity equality.
    pub fn package_steps(&self) -> &PackageSteps {
        &self.package_steps
    }
    /// Model aliases in written order.
    pub fn aliases(&self) -> &[String] {
        &self.aliases
    }
    /// Object parameters.
    pub fn parameters(&self) -> &[ObjectParameter] {
        &self.parameters
    }
    /// Quantifier prefix with alias and fairness bindings.
    pub fn prefix(&self) -> &[(QuantifierKind, String, Vec<FairnessConstraint>)] {
        &self.prefix
    }
    /// Normal-form bytes of the universal `match` conjunction; empty
    /// without a `match`.
    #[implements("FR-400-AC-40")]
    pub fn mu_universal(&self) -> &[u8] {
        &self.mu_universal
    }
    /// Normal-form bytes of the existential `match` conjunction; empty
    /// without a `match`.
    #[implements("FR-400-AC-40")]
    pub fn mu_existential(&self) -> &[u8] {
        &self.mu_existential
    }
    /// Aligned operations skipped by the clause.
    pub fn align_skip(&self) -> &[OperationKey] {
        &self.align_skip
    }
    /// Normal-form body bytes.
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

/// The classified evaluator form of a hyperproperty.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum HyperForm {
    /// A relation over executions.
    StepRelation,
    /// Universal quantifiers aligned in lockstep.
    Universal,
    /// Universal then existential safety form.
    ForallExistsSafety,
    /// A single existential quantifier.
    SingleExistential,
    /// Universals aligned on a projection.
    ProjectionAligned,
    /// Negotiation classified the clause outside supported forms.
    Other { reason: HyperUnsupported },
}

/// Why a hyperproperty did not classify into a supported evaluator form.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum HyperUnsupported {
    ExistentialBeforeUniversal,
    ExistentialOutsideSafety,
    ProjectionOutsideSafety,
}

/// A checked hyperproperty's source-free evaluator payload.
#[derive(Clone, Debug)]
pub struct CheckedHyperClause {
    name: String,
    profile: TemporalProfile,
    quantifiers: Vec<CheckedQuantifier>,
    parameters: Vec<ObjectParameter>,
    align_skip: Vec<OperationKey>,
    formula: super::temporal::CheckedFormula,
    form: Option<HyperForm>,
    copy_group: CopyGroup,
    atom_slots: Vec<AtomSlot>,
    atoms: BTreeMap<usize, CheckedAtomCondition>,
    package_atoms: BTreeMap<usize, (NodeKey, usize)>,
    identity: HyperIdentity,
    node: Option<NodeKey>,
    occurrence: Option<OccurrenceKey>,
    mu_universal: Vec<CheckedStepPredicate>,
    mu_existential: Vec<CheckedStepPredicate>,
    claim: TemporalClaim,
    subject_models: Option<BTreeMap<String, Arc<str>>>,
    fairness_preserving_copy_group: CopyGroup,
}

impl CheckedHyperClause {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        name: String,
        profile: TemporalProfile,
        quantifiers: Vec<CheckedQuantifier>,
        parameters: Vec<ObjectParameter>,
        align_skip: Vec<OperationKey>,
        formula: super::temporal::CheckedFormula,
        form: Option<HyperForm>,
        copy_group: CopyGroup,
        atom_slots: Vec<AtomSlot>,
        atoms: BTreeMap<usize, CheckedAtomCondition>,
        package_atoms: BTreeMap<usize, (NodeKey, usize)>,
        identity: HyperIdentity,
        node: Option<NodeKey>,
        occurrence: Option<OccurrenceKey>,
        mu_universal: Vec<CheckedStepPredicate>,
        mu_existential: Vec<CheckedStepPredicate>,
        claim: TemporalClaim,
        subject_models: Option<BTreeMap<String, Arc<str>>>,
        fairness_preserving_copy_group: CopyGroup,
    ) -> Self {
        Self {
            name,
            profile,
            quantifiers,
            parameters,
            align_skip,
            formula,
            form,
            copy_group,
            atom_slots,
            atoms,
            package_atoms,
            identity,
            node,
            occurrence,
            mu_universal,
            mu_existential,
            claim,
            subject_models,
            fairness_preserving_copy_group,
        }
    }
    /// The authenticated model identity of each subject alias of a package
    /// form. A source clause keeps none and resolves through its graph.
    pub fn package_subject_models(&self) -> Option<&BTreeMap<String, Arc<str>>> {
        self.subject_models.as_ref()
    }
    /// [`Self::copy_group`] restricted to the classes without fairness, which
    /// the checker computed at admission: a fair variable keeps its own slot
    /// throughout a behaviour.
    pub fn fairness_preserving_copy_group(&self) -> &CopyGroup {
        &self.fairness_preserving_copy_group
    }
    /// Checked declaration name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Selected temporal profile.
    pub const fn profile(&self) -> TemporalProfile {
        self.profile
    }
    /// Quantifier prefix.
    pub fn quantifiers(&self) -> &[CheckedQuantifier] {
        &self.quantifiers
    }
    /// Bound object parameters.
    pub fn parameters(&self) -> &[ObjectParameter] {
        &self.parameters
    }
    /// Operations skipped during alignment.
    pub fn align_skip(&self) -> &[OperationKey] {
        &self.align_skip
    }
    /// Checked formula.
    pub fn formula(&self) -> &super::temporal::CheckedFormula {
        &self.formula
    }
    /// Negotiated form, if available.
    pub const fn form(&self) -> Option<HyperForm> {
        self.form
    }
    /// Symmetry information for model checking.
    pub fn copy_group(&self) -> &CopyGroup {
        &self.copy_group
    }
    /// Conjuncts that read universal variables only.
    pub fn mu_universal(&self) -> &[CheckedStepPredicate] {
        &self.mu_universal
    }
    /// Conjuncts that read an existential variable.
    pub fn mu_existential(&self) -> &[CheckedStepPredicate] {
        &self.mu_existential
    }
    /// Shared atom slots.
    pub fn atom_slots(&self) -> &[AtomSlot] {
        &self.atom_slots
    }
    /// Checked holds-atom condition by formula node index.
    pub fn condition(&self, atom: FormulaNodeId) -> Option<&CheckedAtomCondition> {
        self.atoms.get(&atom.index())
    }
    /// Package atom identities and slot counts.
    pub fn package_atoms(&self) -> &BTreeMap<usize, (NodeKey, usize)> {
        &self.package_atoms
    }
    /// Package-form match conjuncts and align-skip operations.
    pub fn package_steps(&self) -> &PackageSteps {
        self.identity.package_steps()
    }
    /// Hyperproperty semantic identity members.
    pub fn identity(&self) -> &HyperIdentity {
        &self.identity
    }
    /// Assembled hyperproperty node identity.
    pub fn node(&self) -> Option<&NodeKey> {
        self.node.as_ref()
    }
    /// Claim occurrence identity.
    pub fn occurrence(&self) -> Option<&OccurrenceKey> {
        self.occurrence.as_ref()
    }
    /// Admitted claim metadata.
    pub fn claim(&self) -> &TemporalClaim {
        &self.claim
    }
}

/// The operation text of a terminal stutter step.
pub const STUTTER_TEXT: &str = "stutter";

/// Whether a checked step argument has a canonical value-text decoder.
#[implements("FR-356-AC-11")]
pub fn decodable_argument(value_type: &ValueType) -> bool {
    let mut current = value_type;
    loop {
        match current {
            ValueType::Boolean
            | ValueType::Integer
            | ValueType::Int(_)
            | ValueType::String
            | ValueType::Reference(_) => return true,
            ValueType::Option(payload) => current = payload,
            _ => return false,
        }
    }
}

/// One checked execution in a model relation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelationExecution {
    alias: String,
    operation: OperationKey,
}

impl RelationExecution {
    #[cfg(feature = "construct")]
    pub(crate) fn new(alias: String, operation: OperationKey) -> Self {
        Self { alias, operation }
    }
    /// Model alias.
    pub fn alias(&self) -> &str {
        &self.alias
    }
    /// Selected operation.
    pub fn operation(&self) -> &OperationKey {
        &self.operation
    }
}

/// A span-free checked relation over model executions.
pub struct CheckedModelRelation {
    name: String,
    executions: Vec<RelationExecution>,
    aliases: Vec<String>,
    typed_body: CheckedBody,
    parameters: Vec<(String, ValueType)>,
    component_reads: BTreeMap<ExpressionLocation, (usize, Observation)>,
    claim: TemporalClaim,
    identity: Option<NodeKey>,
    occurrence: Option<OccurrenceKey>,
    execution_aliases: Vec<String>,
}

impl DebugWith for CheckedModelRelation {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            name,
            executions,
            aliases,
            typed_body,
            parameters,
            component_reads,
            claim,
            identity,
            occurrence,
            execution_aliases,
        } = self;
        f.debug_struct("CheckedModelRelation")
            .field("name", name)
            .field("executions", executions)
            .field("aliases", aliases)
            .field("typed_body", typed_body)
            .field("parameters", parameters)
            .field("component_reads", component_reads)
            .field("claim", claim)
            .field(
                "identity",
                &identity.as_ref().map(|key| NodeKeyDebug(key, table)),
            )
            .field("occurrence", occurrence)
            .field("execution_aliases", execution_aliases)
            .finish()
    }
}

impl fmt::Debug for CheckedModelRelation {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedModelRelation {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        name: String,
        executions: Vec<RelationExecution>,
        aliases: Vec<String>,
        typed_body: CheckedBody,
        parameters: Vec<(String, ValueType)>,
        component_reads: BTreeMap<ExpressionLocation, (usize, Observation)>,
        claim: TemporalClaim,
        identity: Option<NodeKey>,
        occurrence: Option<OccurrenceKey>,
        execution_aliases: Vec<String>,
    ) -> Self {
        Self {
            name,
            executions,
            aliases,
            typed_body,
            parameters,
            component_reads,
            claim,
            identity,
            occurrence,
            execution_aliases,
        }
    }
    /// The selected model alias of each execution, in source order.
    pub fn execution_aliases(&self) -> &[String] {
        &self.execution_aliases
    }
    /// Relation name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Executions in source order.
    pub fn executions(&self) -> &[RelationExecution] {
        &self.executions
    }
    /// Used model aliases in declaration order.
    pub fn aliases(&self) -> &[String] {
        &self.aliases
    }
    /// Checked Boolean expression body.
    pub fn body(&self) -> &CheckedBody {
        &self.typed_body
    }
    /// Body binders in slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// The execution index and observation selected by each model read.
    #[implements("FR-400-AC-35")]
    pub fn component_reads(&self) -> &BTreeMap<ExpressionLocation, (usize, Observation)> {
        &self.component_reads
    }
    /// Claim metadata.
    pub fn claim(&self) -> &TemporalClaim {
        &self.claim
    }
    /// Assembled step-relation node identity.
    pub fn identity(&self) -> Option<&NodeKey> {
        self.identity.as_ref()
    }
    /// Claim occurrence identity.
    pub fn occurrence(&self) -> Option<&OccurrenceKey> {
        self.occurrence.as_ref()
    }
}
