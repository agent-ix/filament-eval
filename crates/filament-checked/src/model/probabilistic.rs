// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked probabilistic claims and model values (FR-400).

use super::temporal::{CheckedFormula, TemporalProfile};
use crate::node::CheckedBody;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{Identifier, NodeKey, Rational, ValueType};
use filament_semantic_value::fairness::FairnessConstraint;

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
    guard: Option<CheckedBody>,
    guard_slots: usize,
}
impl ClaimActivation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        binder: Option<String>,
        value_type: Option<Box<ValueType>>,
        guard: Option<CheckedBody>,
        guard_slots: usize,
    ) -> Self {
        Self {
            binder,
            value_type,
            guard,
            guard_slots,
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
    /// Guard body when present.
    pub fn guard(&self) -> Option<&CheckedBody> {
        self.guard.as_ref()
    }
    /// Guard slot count.
    pub const fn guard_slots(&self) -> usize {
        self.guard_slots
    }
}

/// A checked probabilistic claim's evaluator-readable value.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedProbabilisticClaim {
    name: String,
    subject: String,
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
    pub(crate) fn new(
        name: String,
        subject: String,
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
    /// Selected model alias.
    pub fn subject(&self) -> &str {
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
    operation: crate::model::operation::OperationKey,
    distribution: DelayDistribution,
}
impl CheckedDelay {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        operation: crate::model::operation::OperationKey,
        distribution: DelayDistribution,
    ) -> Self {
        Self {
            operation,
            distribution,
        }
    }
    /// Operation whose transition delay is drawn.
    pub fn operation(&self) -> &crate::model::operation::OperationKey {
        &self.operation
    }
    /// Delay distribution.
    pub fn distribution(&self) -> &DelayDistribution {
        &self.distribution
    }
}
