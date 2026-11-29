// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked hyperproperty values read by evaluators (FR-400).

use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, ValueType};
use filament_semantic_value::fairness::FairnessConstraint;

use super::operation::OperationKey;
use super::temporal::{TemporalClaim, TemporalProfile};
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
    object: EffectiveId,
}

impl ObjectParameter {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: String, object: EffectiveId) -> Self {
        Self { name, object }
    }

    /// Parameter name.
    pub fn name(&self) -> &str {
        &self.name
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
    Argument(ArgumentRead),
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
    mu_universal: Vec<CheckedStepPredicate>,
    mu_existential: Vec<CheckedStepPredicate>,
    claim: TemporalClaim,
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
        mu_universal: Vec<CheckedStepPredicate>,
        mu_existential: Vec<CheckedStepPredicate>,
        claim: TemporalClaim,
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
            mu_universal,
            mu_existential,
            claim,
        }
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
    /// Admitted claim metadata.
    pub fn claim(&self) -> &TemporalClaim {
        &self.claim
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
#[derive(Debug)]
pub struct CheckedModelRelation {
    name: String,
    executions: Vec<RelationExecution>,
    aliases: Vec<String>,
    typed_body: CheckedBody,
    parameters: Vec<(String, ValueType)>,
    claim: TemporalClaim,
}

impl CheckedModelRelation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        executions: Vec<RelationExecution>,
        aliases: Vec<String>,
        typed_body: CheckedBody,
        parameters: Vec<(String, ValueType)>,
        claim: TemporalClaim,
    ) -> Self {
        Self {
            name,
            executions,
            aliases,
            typed_body,
            parameters,
            claim,
        }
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
    /// Claim metadata.
    pub fn claim(&self) -> &TemporalClaim {
        &self.claim
    }
}
