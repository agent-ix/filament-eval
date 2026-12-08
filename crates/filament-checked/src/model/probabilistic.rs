// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked probabilistic claims and model values (FR-400).

use super::task::{ProbabilisticOperation, Workload};
use super::temporal::{CheckedFormula, TemporalProfile};
use crate::key::DeclarationKey;
use crate::model::domain_package::DomainPackageRef;
use crate::node::CheckedBody;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{Identifier, NodeKey, Rational, ValueType};
use filament_semantic_value::fairness::FairnessConstraint;
use ix_trace_rs::implements;

/// One value and exact probability in a checked random support.
#[derive(Clone, Debug, PartialEq)]
pub struct SupportValue {
    value: crate::node::CheckedLiteral,
    weight: Rational,
    probability: Rational,
}

impl SupportValue {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        value: crate::node::CheckedLiteral,
        weight: Rational,
        probability: Rational,
    ) -> Self {
        Self {
            value,
            weight,
            probability,
        }
    }

    /// Typed support value.
    pub fn value(&self) -> &crate::node::CheckedLiteral {
        &self.value
    }
    /// Reduced positive source weight.
    pub fn weight(&self) -> &Rational {
        &self.weight
    }
    /// Normalized probability.
    pub fn probability(&self) -> &Rational {
        &self.probability
    }
}

/// Source-free evaluator view of one checked random operation parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedRandomParameter {
    declared: usize,
    operation: ProbabilisticOperation,
    parameter: String,
    position: usize,
    value_type: ValueType,
    support: Vec<SupportValue>,
}

impl CheckedRandomParameter {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declared: usize,
        operation: ProbabilisticOperation,
        parameter: String,
        position: usize,
        value_type: ValueType,
        support: Vec<SupportValue>,
    ) -> Self {
        Self {
            declared,
            operation,
            parameter,
            position,
            value_type,
            support,
        }
    }

    /// Declaration order in the probabilistic model.
    pub const fn declared(&self) -> usize {
        self.declared
    }
    /// Operation identity.
    pub fn operation(&self) -> &ProbabilisticOperation {
        &self.operation
    }
    /// Parameter name.
    pub fn parameter(&self) -> &str {
        &self.parameter
    }
    /// Position in the operation signature.
    pub const fn position(&self) -> usize {
        self.position
    }
    /// Parameter type.
    pub fn value_type(&self) -> &ValueType {
        &self.value_type
    }
    /// Support values in source order.
    pub fn support(&self) -> &[SupportValue] {
        &self.support
    }
}

/// Source-free checked reward expression and lowering identity.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedReward {
    declared: usize,
    name: String,
    operation: ProbabilisticOperation,
    parameters: Vec<(String, ValueType)>,
    value_type: ValueType,
    body: CheckedBody,
    slots: usize,
    slot_names: Vec<String>,
    function: Option<NodeKey>,
    expression_operand: Option<filament_exact::PathSegment>,
    declaring_node: Option<NodeKey>,
    function_mode: Option<filament_semantic_value::checking::CheckMode>,
}

impl CheckedReward {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        declared: usize,
        name: String,
        operation: ProbabilisticOperation,
        parameters: Vec<(String, ValueType)>,
        value_type: ValueType,
        body: CheckedBody,
        slots: usize,
        slot_names: Vec<String>,
        function: Option<NodeKey>,
        expression_operand: Option<filament_exact::PathSegment>,
        declaring_node: Option<NodeKey>,
        function_mode: Option<filament_semantic_value::checking::CheckMode>,
    ) -> Self {
        Self {
            declared,
            name,
            operation,
            parameters,
            value_type,
            body,
            slots,
            slot_names,
            function,
            expression_operand,
            declaring_node,
            function_mode,
        }
    }
    /// Declaration order.
    pub const fn declared(&self) -> usize {
        self.declared
    }
    /// Reward name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Rewarded operation.
    pub fn operation(&self) -> &ProbabilisticOperation {
        &self.operation
    }
    /// Operation parameters in order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Reward value type.
    pub fn value_type(&self) -> &ValueType {
        &self.value_type
    }
    /// Checked reward expression.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }
    /// Evaluation slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Slot names in parameter order.
    pub fn slot_names(&self) -> &[String] {
        &self.slot_names
    }
    /// Lowered function identity when available.
    pub fn function(&self) -> Option<&NodeKey> {
        self.function.as_ref()
    }
    /// Content identity of the lowered expression.
    pub fn expression_operand(&self) -> Option<&filament_exact::PathSegment> {
        self.expression_operand.as_ref()
    }
    /// Declaring model node when available.
    pub fn declaring_node(&self) -> Option<&NodeKey> {
        self.declaring_node.as_ref()
    }
    /// Checked function mode when lowering produced a function.
    pub const fn function_mode(&self) -> Option<filament_semantic_value::checking::CheckMode> {
        self.function_mode
    }
}

/// Reward projection read from an admitted package node.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedReadReward {
    declared: usize,
    name: String,
    operation: ProbabilisticOperation,
    parameters: Vec<(String, ValueType)>,
    value_type: NodeKey,
    function: NodeKey,
}

impl CheckedReadReward {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declared: usize,
        name: String,
        operation: ProbabilisticOperation,
        parameters: Vec<(String, ValueType)>,
        value_type: NodeKey,
        function: NodeKey,
    ) -> Self {
        Self {
            declared,
            name,
            operation,
            parameters,
            value_type,
            function,
        }
    }
    /// Declaration order.
    pub const fn declared(&self) -> usize {
        self.declared
    }
    /// Reward name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Rewarded operation.
    pub fn operation(&self) -> &ProbabilisticOperation {
        &self.operation
    }
    /// Operation parameters in order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Reward type node identity.
    pub fn value_type(&self) -> &NodeKey {
        &self.value_type
    }
    /// Reward function identity.
    pub fn function(&self) -> &NodeKey {
        &self.function
    }
}

/// Source-free checked probabilistic model projections consumed by evaluators.
#[derive(Clone, Debug, Default)]
pub struct CheckedProbabilisticModel {
    random_parameters: Vec<CheckedRandomParameter>,
    rewards: Vec<CheckedReward>,
    read_rewards: Vec<CheckedReadReward>,
    workloads: Vec<super::task::Workload>,
    delays: Vec<CheckedDelay>,
    claims: Vec<CheckedProbabilisticClaim>,
}

impl CheckedProbabilisticModel {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        random_parameters: Vec<CheckedRandomParameter>,
        rewards: Vec<CheckedReward>,
        read_rewards: Vec<CheckedReadReward>,
        workloads: Vec<super::task::Workload>,
        delays: Vec<CheckedDelay>,
        claims: Vec<CheckedProbabilisticClaim>,
    ) -> Self {
        Self {
            random_parameters,
            rewards,
            read_rewards,
            workloads,
            delays,
            claims,
        }
    }
    /// Random parameters in declaration order.
    pub fn random_parameters(&self) -> &[CheckedRandomParameter] {
        &self.random_parameters
    }
    /// Random parameter lookup by operation and parameter name.
    pub fn random_parameter(
        &self,
        operation: &crate::key::DeclarationKey,
        parameter: &str,
    ) -> Option<&CheckedRandomParameter> {
        self.random_parameters
            .iter()
            .find(|item| item.operation.key() == operation && item.parameter() == parameter)
    }
    /// Checked source reward expressions.
    pub fn rewards(&self) -> &[CheckedReward] {
        &self.rewards
    }
    /// Package reward projections.
    pub fn read_rewards(&self) -> &[CheckedReadReward] {
        &self.read_rewards
    }
    /// Workloads in declaration order.
    pub fn workloads(&self) -> &[super::task::Workload] {
        &self.workloads
    }
    /// Workload by name.
    pub fn workload(&self, name: &str) -> Option<&super::task::Workload> {
        self.workloads.iter().find(|item| item.name() == name)
    }
    /// Delay distributions in declaration order.
    pub fn delays(&self) -> &[CheckedDelay] {
        &self.delays
    }
    /// Delay distribution for an operation identity.
    pub fn delay(&self, operation: &crate::key::DeclarationKey) -> Option<&DelayDistribution> {
        self.delays
            .iter()
            .find(|item| item.operation().key() == operation)
            .map(CheckedDelay::distribution)
    }
    /// Claims in declaration order.
    pub fn claims(&self) -> &[CheckedProbabilisticClaim] {
        &self.claims
    }
}

/// Scheduler selected by a probabilistic claim.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum ProbScheduler {
    Workload(String),
    Every,
}

/// Inclusive probability or measure comparison bound.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Bound {
    AtLeast(Rational),
    AtMost(Rational),
}

/// The model a claim is over: the `model` alias it names and the domain
/// package the alias selects. A plain value that admits nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelSubjectRef {
    /// The `model` alias, as written.
    pub alias: String,
    /// The domain package the alias selects.
    pub package: DomainPackageRef,
}

impl ModelSubjectRef {
    /// Whether the operation of `model` with the declaration key `key` is an
    /// operation of this subject's model. Two units may bind one alias to two
    /// packages (FR-480), so the alias alone does not name the model.
    #[implements("FR-400-AC-55", "FR-480-AC-20")]
    pub fn owns_operation(&self, model: &str, key: &DeclarationKey) -> bool {
        self.owns(model, &key.package)
    }

    /// Whether `workload` is declared on this subject's model.
    #[implements("FR-400-AC-55", "FR-480-AC-20")]
    pub fn owns_workload(&self, workload: &Workload) -> bool {
        self.owns(workload.model(), workload.package())
    }

    /// Whether the model `alias` on the package `package` is this subject's
    /// model, for a record that carries the two as its own parts.
    #[implements("FR-400-AC-55", "FR-480-AC-20")]
    pub fn owns(&self, alias: &str, package: &str) -> bool {
        alias == self.alias && package == self.package.identity
    }
}

/// A checked Boolean predicate used by a probabilistic claim.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedPredicate {
    body: Option<CheckedBody>,
    package_node: Option<NodeKey>,
    slots: usize,
}
impl CheckedPredicate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        body: Option<CheckedBody>,
        package_node: Option<NodeKey>,
        slots: usize,
    ) -> Self {
        Self {
            body,
            package_node,
            slots,
        }
    }
    /// Source-checked body, absent for a package predicate.
    pub fn body(&self) -> Option<&CheckedBody> {
        self.body.as_ref()
    }
    /// Package expression node, absent for a source body.
    pub fn package_node(&self) -> Option<&NodeKey> {
        self.package_node.as_ref()
    }
    /// Evaluation slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }
}

/// Checked predicates attached to formula atoms of a bounded event.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedTemporalFormula {
    formula: CheckedFormula,
    conditions: BTreeMap<usize, CheckedPredicate>,
}
impl CheckedTemporalFormula {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        formula: CheckedFormula,
        conditions: BTreeMap<usize, CheckedPredicate>,
    ) -> Self {
        Self {
            formula,
            conditions,
        }
    }
    /// Checked temporal formula.
    pub fn formula(&self) -> &CheckedFormula {
        &self.formula
    }
    /// Predicate attached to one holds atom.
    pub fn condition(&self, index: usize) -> Option<&CheckedPredicate> {
        self.conditions.get(&index)
    }
    /// All atom predicates keyed by formula-arena index.
    pub fn conditions(&self) -> &BTreeMap<usize, CheckedPredicate> {
        &self.conditions
    }
}

/// A bounded probabilistic event.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum Event {
    /// A checked bounded temporal formula.
    Formula {
        formula: CheckedTemporalFormula,
        horizon: u64,
        timed_horizon: Option<Rational>,
    },
    /// A measured quantity compared with a bound.
    Compare {
        measure: BoundedMeasure,
        bound: Bound,
    },
}

/// A reward or delay weighting for a position.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Weighting {
    Delay,
    Reward(Identifier),
}

/// A checked fraction over the first bounded window.
#[derive(Clone, Debug, PartialEq)]
pub struct FractionMeasure {
    predicate: CheckedPredicate,
    window: u64,
    timed_window: Option<Rational>,
    weight: Option<Weighting>,
}
impl FractionMeasure {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        predicate: CheckedPredicate,
        window: u64,
        timed_window: Option<Rational>,
        weight: Option<Weighting>,
    ) -> Self {
        Self {
            predicate,
            window,
            timed_window,
            weight,
        }
    }
    /// Fraction predicate.
    pub fn predicate(&self) -> &CheckedPredicate {
        &self.predicate
    }
    /// Discrete window bound.
    pub const fn window(&self) -> u64 {
        self.window
    }
    /// Timed window bound when present.
    pub fn timed_window(&self) -> Option<&Rational> {
        self.timed_window.as_ref()
    }
    /// Position weighting.
    pub fn weight(&self) -> Option<&Weighting> {
        self.weight.as_ref()
    }
}

/// One bounded measure used by probabilistic claims.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum BoundedMeasure {
    /// Accumulated reward until a predicate is reached.
    Accumulate {
        reward: Identifier,
        from: Box<CheckedPredicate>,
        until: Box<CheckedPredicate>,
        within: u64,
        timed_within: Option<Rational>,
    },
    /// Number of steps until a predicate is reached.
    Steps {
        from: Box<CheckedPredicate>,
        until: Box<CheckedPredicate>,
        within: u64,
        timed_within: Option<Rational>,
    },
    /// Elapsed time until a predicate is reached.
    Elapsed {
        from: Box<CheckedPredicate>,
        until: Box<CheckedPredicate>,
        within: Rational,
    },
    /// Fraction of positions satisfying a predicate.
    Fraction(FractionMeasure),
}

/// Target predicate form for unbounded reachability claims.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum ReachTarget {
    Eventually(CheckedPredicate),
    Until(CheckedPredicate, CheckedPredicate),
    Always(CheckedPredicate),
}

/// One checked form of a probabilistic claim.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum ProbForm {
    /// Probability of a bounded event.
    Probability { bound: Bound, event: Event },
    /// Quantile of a bounded measure.
    Quantile {
        q: Rational,
        measure: BoundedMeasure,
        threshold: Bound,
    },
    /// Mean of a fraction.
    MeanOfFraction {
        bound: Bound,
        fraction: FractionMeasure,
    },
    /// Long-run fraction, optionally weighted by a reward or delay.
    LongRunFraction {
        bound: Bound,
        predicate: CheckedPredicate,
        weight: Option<Weighting>,
    },
    /// Unbounded reachability over an infinite trace.
    Reach { bound: Bound, target: ReachTarget },
    /// Expected reward until a target predicate.
    ExpectedReward {
        bound: Bound,
        reward: Identifier,
        until: CheckedPredicate,
    },
    /// Mean elapsed time until a target predicate.
    MeanTime {
        bound: Bound,
        until: CheckedPredicate,
    },
}

/// Statistical confidence parameters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Confidence {
    alpha: Rational,
    beta: Rational,
    indifference: Rational,
}
impl Confidence {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(alpha: Rational, beta: Rational, indifference: Rational) -> Self {
        Self {
            alpha,
            beta,
            indifference,
        }
    }
    /// Type-I error bound.
    pub fn alpha(&self) -> &Rational {
        &self.alpha
    }
    /// Type-II error bound.
    pub fn beta(&self) -> &Rational {
        &self.beta
    }
    /// Indifference half-width.
    pub fn indifference(&self) -> &Rational {
        &self.indifference
    }
}

/// Evaluation guard for an `on each` claim activation.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaimActivation {
    binder: Option<String>,
    value_type: Option<Box<ValueType>>,
    guard: Option<CheckedPredicate>,
}
impl ClaimActivation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        binder: Option<String>,
        value_type: Option<Box<ValueType>>,
        guard: Option<CheckedPredicate>,
    ) -> Self {
        Self {
            binder,
            value_type,
            guard,
        }
    }
    /// Whether this claim activates on each population member.
    pub const fn is_each(&self) -> bool {
        self.binder.is_some()
    }
    /// Activation binder when present.
    pub fn binder(&self) -> Option<&str> {
        self.binder.as_deref()
    }
    /// Instance type when present.
    pub fn value_type(&self) -> Option<&ValueType> {
        self.value_type.as_deref()
    }
    /// Checked source or package guard when present.
    #[implements("FR-186-AC-8")]
    pub fn guard(&self) -> Option<&CheckedPredicate> {
        self.guard.as_ref()
    }
    /// Guard slot count, or zero when no guard is present.
    #[implements("FR-186-AC-8")]
    pub fn guard_slots(&self) -> usize {
        self.guard.as_ref().map_or(0, CheckedPredicate::slots)
    }
}

/// A checked probabilistic claim's evaluator-readable value.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedProbabilisticClaim {
    name: String,
    subject: ModelSubjectRef,
    profile: TemporalProfile,
    scheduler: ProbScheduler,
    fairness: Vec<FairnessConstraint>,
    activation: ClaimActivation,
    form: ProbForm,
    confidence: Option<Confidence>,
    over: Option<(String, ValueType, Option<NodeKey>)>,
}
impl CheckedProbabilisticClaim {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        name: String,
        subject: ModelSubjectRef,
        profile: TemporalProfile,
        scheduler: ProbScheduler,
        fairness: Vec<FairnessConstraint>,
        activation: ClaimActivation,
        form: ProbForm,
        confidence: Option<Confidence>,
        over: Option<(String, ValueType, Option<NodeKey>)>,
    ) -> Self {
        Self {
            name,
            subject,
            profile,
            scheduler,
            fairness,
            activation,
            form,
            confidence,
            over,
        }
    }
    /// Claim name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The selected model alias and the package it selects.
    #[implements("FR-400-AC-54")]
    pub fn subject(&self) -> &ModelSubjectRef {
        &self.subject
    }
    /// Checked temporal profile.
    pub const fn profile(&self) -> TemporalProfile {
        self.profile
    }
    /// Selected scheduler.
    pub fn scheduler(&self) -> &ProbScheduler {
        &self.scheduler
    }
    /// Fairness set.
    pub fn fairness(&self) -> &[FairnessConstraint] {
        &self.fairness
    }
    /// Activation behavior.
    pub fn activation(&self) -> &ClaimActivation {
        &self.activation
    }
    /// Claim form.
    pub fn form(&self) -> &ProbForm {
        &self.form
    }
    /// Statistical confidence parameters.
    pub fn confidence(&self) -> Option<&Confidence> {
        self.confidence.as_ref()
    }
    /// `over` binding name, type and package node identity when present.
    pub fn over(&self) -> Option<(&str, &ValueType, Option<&NodeKey>)> {
        self.over
            .as_ref()
            .map(|(name, ty, node)| (name.as_str(), ty, node.as_ref()))
    }
}

/// Distribution of an operation's exact delay.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum DelayDistribution {
    Uniform,
    UniformRange { lower: Rational, upper: Rational },
    Exponential { rate: Rational },
    Discrete(Vec<(Rational, Rational)>),
}

/// A checked delay distribution keyed by operation identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedDelay {
    declared: usize,
    operation: ProbabilisticOperation,
    distribution: DelayDistribution,
}

impl CheckedDelay {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declared: usize,
        operation: ProbabilisticOperation,
        distribution: DelayDistribution,
    ) -> Self {
        Self {
            declared,
            operation,
            distribution,
        }
    }

    /// Declaration order in the probabilistic model.
    pub const fn declared(&self) -> usize {
        self.declared
    }
    /// Resolved operation identity.
    pub fn operation(&self) -> &ProbabilisticOperation {
        &self.operation
    }
    /// Checked delay distribution.
    pub fn distribution(&self) -> &DelayDistribution {
        &self.distribution
    }
}
