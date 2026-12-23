// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked temporal formula values read by evaluators (FR-400).

use super::protocol::CheckedProtocolFairness;
use super::task::ClockOp;
use crate::node::{CheckedBody, CheckedNode, NodeId, NodeKind, StepIdentityRead};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{
    evaluate_rational_arithmetic, Bounds, Integer, NodeKey, Origin, Outcome, Rational,
    RationalArithmetic, Stop, StorageBudget, ValueType,
};
use filament_semantic_value::bound::{DomainKind, TemporalInterval, TemporalUpper, TimedInterval};
use filament_semantic_value::fairness::FairnessConstraint;
use filament_semantic_value::fairness::{FairnessKind, PropertyForm};
use filament_semantic_value::node_table::{
    standalone, DebugTable, DebugWith, NodeKeyDebug, NodeList, With,
};
use ix_trace_rs::implements;

use super::capability::Capability;
use super::population::PopulationDomain;

mod copy;

/// An admitted temporal interval.
#[derive(Debug, Eq, Hash, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "bounded numbers are held inline; boxing them costs an allocation per node"
)]
pub enum CheckedInterval {
    /// A discrete step interval.
    Steps(TemporalInterval),
    /// An exact timed interval.
    Timed(TimedInterval),
}

/// A formula node, identified by its position in the arena.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FormulaNodeId(usize);

impl FormulaNodeId {
    /// Identify a node at an arena position.
    pub const fn from_arena_index(index: usize) -> Self {
        Self(index)
    }

    /// Return this node's arena position.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A unary temporal operator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnaryTemporal {
    /// Eventually.
    Eventually,
    /// Always.
    Always,
    /// Once.
    Once,
    /// Historically.
    Historically,
}

/// A binary temporal operator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryTemporal {
    /// Until.
    Until,
    /// Release.
    Release,
    /// Since.
    Since,
    /// Triggered.
    Triggered,
}

/// One span-free node of a checked formula arena.
#[derive(Debug, Eq, PartialEq)]
pub enum FormulaNode {
    /// A boolean constant.
    Constant(bool),
    /// A `holds` atom; its source span remains checker-side.
    Holds,
    /// An aggregate atom; its source span remains checker-side.
    Aggregate,
    /// Negation.
    Not(FormulaNodeId),
    /// Conjunction.
    And(FormulaNodeId, FormulaNodeId),
    /// Disjunction.
    Or(FormulaNodeId, FormulaNodeId),
    /// Implication.
    Implies(FormulaNodeId, FormulaNodeId),
    /// A unary temporal operator.
    Unary {
        /// Operator kind.
        operator: UnaryTemporal,
        /// Optional admitted interval.
        interval: Option<CheckedInterval>,
        /// Operand node.
        operand: FormulaNodeId,
    },
    /// A binary temporal operator.
    Binary {
        /// Operator kind.
        operator: BinaryTemporal,
        /// Optional admitted interval.
        interval: Option<CheckedInterval>,
        /// Left operand node.
        left: FormulaNodeId,
        /// Right operand node.
        right: FormulaNodeId,
    },
}

impl FormulaNode {
    /// Return this operator's operands in source order.
    pub fn operands(&self) -> impl Iterator<Item = FormulaNodeId> + '_ {
        let operands = match self {
            Self::Constant(_) | Self::Holds | Self::Aggregate => [None, None],
            Self::Not(operand) => [Some(*operand), None],
            Self::And(left, right) | Self::Or(left, right) | Self::Implies(left, right) => {
                [Some(*left), Some(*right)]
            }
            Self::Unary { operand, .. } => [Some(*operand), None],
            Self::Binary { left, right, .. } => [Some(*left), Some(*right)],
        };
        operands.into_iter().flatten()
    }
}

/// A checked temporal formula arena, retained in checker-produced order.
#[derive(Debug, Eq, PartialEq)]
pub struct CheckedFormula {
    nodes: Vec<FormulaNode>,
    root: FormulaNodeId,
}

impl CheckedFormula {
    #[cfg(feature = "construct")]
    pub(crate) fn new(nodes: Vec<FormulaNode>, root: FormulaNodeId) -> Self {
        Self { nodes, root }
    }

    /// Return whether the formula belongs to the admitted safety fragment.
    /// The arena's operator-before-operands ordering makes polarity propagation a single pass.
    pub fn is_safety(&self) -> bool {
        let mut negated = alloc::vec![false; self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate() {
            let here = negated.get(index).copied().unwrap_or(false);
            let (admitted, first, second) = match node {
                FormulaNode::Constant(_)
                | FormulaNode::Holds
                | FormulaNode::Aggregate
                | FormulaNode::And(..)
                | FormulaNode::Or(..) => (true, here, here),
                FormulaNode::Not(_) | FormulaNode::Implies(..) => (true, !here, here),
                FormulaNode::Unary {
                    operator, interval, ..
                } => {
                    let closed = is_closed(interval.as_ref());
                    let admitted = match operator {
                        UnaryTemporal::Once | UnaryTemporal::Historically => true,
                        UnaryTemporal::Always => !here || closed,
                        UnaryTemporal::Eventually => here || closed,
                    };
                    (admitted, here, here)
                }
                FormulaNode::Binary {
                    operator, interval, ..
                } => {
                    let closed = is_closed(interval.as_ref());
                    let admitted = match operator {
                        BinaryTemporal::Since | BinaryTemporal::Triggered => true,
                        BinaryTemporal::Release => !here || closed,
                        BinaryTemporal::Until => here || closed,
                    };
                    (admitted, here, here)
                }
            };
            if !admitted {
                return false;
            }
            for (operand, polarity) in node.operands().zip([first, second]) {
                if let Some(slot) = negated.get_mut(operand.index()) {
                    *slot = polarity;
                }
            }
        }
        true
    }

    /// Return the formula root.
    pub const fn root(&self) -> FormulaNodeId {
        self.root
    }

    /// Return the formula nodes in their admitted arena order.
    pub fn nodes(&self) -> &[FormulaNode] {
        &self.nodes
    }

    /// Return the identifier at an arena index, if it exists.
    pub fn node_id(&self, index: usize) -> Option<FormulaNodeId> {
        (index < self.nodes.len()).then_some(FormulaNodeId(index))
    }
}

fn is_closed(interval: Option<&CheckedInterval>) -> bool {
    match interval {
        Some(CheckedInterval::Steps(interval)) => {
            matches!(interval.upper(), TemporalUpper::Finite(_))
        }
        Some(CheckedInterval::Timed(_)) => true,
        None => false,
    }
}

/// A temporal trace profile selected for a checked clause.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TemporalProfile {
    /// Event-position finite-window profile.
    EventPositionFalseExtension,
    /// Fixed-sample finite-window profile.
    FixedSampleFalseExtension,
    /// Timestamped-event finite-window profile.
    TimestampedEventFiniteWindow,
    /// Infinite-trace profile.
    InfiniteTrace,
    /// Exact timed profile.
    Timed,
}

impl TemporalProfile {
    /// Every profile, in enum order.
    pub const ALL: [Self; 5] = [
        Self::EventPositionFalseExtension,
        Self::FixedSampleFalseExtension,
        Self::TimestampedEventFiniteWindow,
        Self::InfiniteTrace,
        Self::Timed,
    ];

    /// Return the profile's definition identity.
    pub const fn identity(self) -> &'static str {
        match self {
            Self::EventPositionFalseExtension => {
                "filament.temporal.event-position.false-extension/v1"
            }
            Self::FixedSampleFalseExtension => "filament.temporal.fixed-sample.false-extension/v1",
            Self::TimestampedEventFiniteWindow => {
                "filament.temporal.timestamped-event.finite-window/v1"
            }
            Self::InfiniteTrace => "filament.temporal.infinite-trace/v1",
            Self::Timed => "filament.temporal.timed/v1",
        }
    }

    /// Return what one tick counts under the profile.
    pub const fn tick(self) -> &'static str {
        match self {
            Self::EventPositionFalseExtension => "one admitted event position",
            Self::FixedSampleFalseExtension => "one sample of the configured period",
            Self::TimestampedEventFiniteWindow => "one tick of the configured timestamp unit",
            Self::InfiniteTrace => "one position of the trace",
            Self::Timed => "an exact time quantity in the configured unit",
        }
    }

    /// Return whether the profile requires closed intervals and has a finite horizon.
    pub const fn is_bounded(self) -> bool {
        matches!(
            self,
            Self::EventPositionFalseExtension
                | Self::FixedSampleFalseExtension
                | Self::TimestampedEventFiniteWindow
        )
    }
}

/// How a temporal clause is activated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activation {
    /// At position zero.
    Origin,
    /// At each activating position.
    Each {
        /// Whether the activation has a guard.
        guarded: bool,
    },
}

/// The span-free temporal-satisfaction claim on a checked clause.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporalClaim {
    kind: Capability,
    parameter_domains: BTreeMap<(usize, Vec<u32>), DomainKind>,
    infinite_trace: bool,
    populations: Vec<PopulationDomain>,
    fairness: BTreeSet<FairnessKind>,
    model_subject: bool,
}

impl TemporalClaim {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        parameter_domains: BTreeMap<(usize, Vec<u32>), DomainKind>,
        infinite_trace: bool,
        populations: Vec<PopulationDomain>,
        fairness: BTreeSet<FairnessKind>,
        model_subject: bool,
    ) -> Self {
        Self {
            kind: Capability::TemporalSatisfaction,
            parameter_domains,
            infinite_trace,
            populations,
            fairness,
            model_subject,
        }
    }

    /// Return the capability requested by this claim.
    pub const fn kind(&self) -> Capability {
        self.kind
    }

    /// Return parameter domain classifications by parameter index and type path.
    pub fn parameter_domains(&self) -> &BTreeMap<(usize, Vec<u32>), DomainKind> {
        &self.parameter_domains
    }

    /// Return whether the formula contributes an infinite-trace domain.
    pub const fn infinite_trace(&self) -> bool {
        self.infinite_trace
    }

    /// Return the unbounded populations covered by this claim.
    pub fn populations(&self) -> &[PopulationDomain] {
        &self.populations
    }

    /// Return the fairness kinds required by this claim.
    pub fn fairness(&self) -> &BTreeSet<FairnessKind> {
        &self.fairness
    }

    /// Return whether the claim is over a model subject.
    pub const fn model_subject(&self) -> bool {
        self.model_subject
    }
}

/// When checked capture initializers are evaluated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CaptureSite {
    Never,
    Origin,
    Activations,
}

/// A window aggregate's kind.
#[derive(Debug, Eq, PartialEq)]
pub enum AggregateKind {
    /// `count`.
    Count,
    /// `sum`.
    Sum,
    /// `min`.
    Min,
    /// `max`.
    Max,
    /// `fraction holds(P)`.
    Fraction,
    /// `quantile q`, with its exact level `0 < q < 1`.
    Quantile(Rational),
}

/// A checked `past[a, b]` window.
#[derive(Debug, Eq, PartialEq)]
pub enum AggregateWindow {
    /// Position offsets, under the event-position profile.
    Positions {
        /// The nearest offset `a`.
        lower: u64,
        /// The farthest offset `b`.
        upper: u64,
    },
    /// Durations, under the timestamped-event profile.
    Duration(Box<DurationWindow>),
}

/// A checked duration window: both bounds in one time unit.
#[derive(Debug, Eq, PartialEq)]
pub struct DurationWindow {
    lower: Rational,
    upper: Rational,
    unit: NodeKey,
}
impl DurationWindow {
    #[cfg(feature = "construct")]
    pub(crate) fn new(lower: Rational, upper: Rational, unit: NodeKey) -> Self {
        Self { lower, upper, unit }
    }
    /// The nearest age `a`.
    #[implements("FR-400-AC-44")]
    pub fn lower(&self) -> &Rational {
        &self.lower
    }
    /// The farthest age `b`.
    #[implements("FR-400-AC-44")]
    pub fn upper(&self) -> &Rational {
        &self.upper
    }
    /// The node of the time unit both bounds are expressed in.
    #[implements("FR-400-AC-44")]
    pub fn unit(&self) -> &NodeKey {
        &self.unit
    }
}

/// The checked term of one window aggregate atom, beside its typed value,
/// filter, predicate and threshold expressions.
#[derive(Debug, Eq, PartialEq)]
pub struct CheckedAggregate {
    kind: AggregateKind,
    window: AggregateWindow,
    min_count: u64,
    comparison: ClockOp,
}
impl CheckedAggregate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        kind: AggregateKind,
        window: AggregateWindow,
        min_count: u64,
        comparison: ClockOp,
    ) -> Self {
        Self {
            kind,
            window,
            min_count,
            comparison,
        }
    }
    /// The aggregate kind.
    #[implements("FR-400-AC-44")]
    pub fn kind(&self) -> &AggregateKind {
        &self.kind
    }
    /// The past window.
    #[implements("FR-400-AC-44")]
    pub fn window(&self) -> &AggregateWindow {
        &self.window
    }
    /// The normalized minimum count.
    #[implements("FR-400-AC-44")]
    pub const fn min_count(&self) -> u64 {
        self.min_count
    }
    /// The comparison with the threshold.
    #[implements("FR-400-AC-44", "FR-400-AC-47")]
    pub const fn comparison(&self) -> ClockOp {
        self.comparison
    }
}

/// A timed clause's property form (FR-234 "Forms").
#[derive(Debug, Eq, Hash, PartialEq)]
pub enum TimedPropertyForm {
    /// `always holds(I)`.
    TimedInvariant,
    /// Activation `on origin` with only bounded interval operators.
    BoundedWindow {
        /// The sum of the formula's upper bounds, in the binding's unit.
        horizon: Rational,
    },
    /// A formula in the safety fragment.
    TimedSafety,
    /// Any other admitted formula.
    TimedLiveness,
}

impl TimedPropertyForm {
    /// The form of a timed clause with `formula` and `activation`, tried in
    /// FR-234's order.
    #[implements("FR-400-AC-46")]
    pub fn of(
        formula: &CheckedFormula,
        activation: Activation,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Self, Stop> {
        let nodes = formula.nodes();
        let invariant = match nodes.get(formula.root().index()) {
            Some(FormulaNode::Unary {
                operator: UnaryTemporal::Always,
                interval: None,
                operand,
            }) => matches!(nodes.get(operand.index()), Some(FormulaNode::Holds)),
            _ => false,
        };
        if invariant {
            return Ok(Self::TimedInvariant);
        }
        let only_interval_operators = nodes
            .iter()
            .filter(|node| matches!(node, FormulaNode::Unary { .. } | FormulaNode::Binary { .. }))
            .all(|node| timed_interval(node).is_some_and(TimedInterval::is_bounded));
        if activation == Activation::Origin && only_interval_operators {
            let mut horizon =
                Rational::from_parts(&Integer::zero(), &Integer::one(), bounds, storage)?;
            for upper in nodes
                .iter()
                .filter_map(timed_interval)
                .filter_map(TimedInterval::upper)
            {
                horizon = match evaluate_rational_arithmetic(
                    RationalArithmetic::Add(&horizon, upper),
                    None,
                    bounds,
                    storage,
                ) {
                    Outcome::Completed(sum) => sum,
                    Outcome::Stopped(stop) => return Err(stop),
                };
            }
            return Ok(Self::BoundedWindow { horizon });
        }
        Ok(if formula.is_safety() {
            Self::TimedSafety
        } else {
            Self::TimedLiveness
        })
    }
}

fn timed_interval(node: &FormulaNode) -> Option<&TimedInterval> {
    match node {
        FormulaNode::Unary {
            interval: Some(CheckedInterval::Timed(interval)),
            ..
        }
        | FormulaNode::Binary {
            interval: Some(CheckedInterval::Timed(interval)),
            ..
        } => Some(interval),
        FormulaNode::Unary { .. }
        | FormulaNode::Binary { .. }
        | FormulaNode::Constant(_)
        | FormulaNode::Holds
        | FormulaNode::Aggregate
        | FormulaNode::Not(_)
        | FormulaNode::And(..)
        | FormulaNode::Or(..)
        | FormulaNode::Implies(..) => None,
    }
}

/// One formula aggregate's checked expressions and evaluation slot counts.
#[derive(Debug)]
pub struct CheckedAggregateConditions {
    value: Option<(CheckedBody, usize)>,
    filter: Option<(CheckedBody, usize)>,
    predicate: Option<(CheckedBody, usize)>,
    threshold: (CheckedBody, usize),
}
impl CheckedAggregateConditions {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        value: Option<(CheckedBody, usize)>,
        filter: Option<(CheckedBody, usize)>,
        predicate: Option<(CheckedBody, usize)>,
        threshold: (CheckedBody, usize),
    ) -> Self {
        Self {
            value,
            filter,
            predicate,
            threshold,
        }
    }
    /// Aggregate value expression when present.
    pub fn value(&self) -> Option<(&CheckedBody, usize)> {
        self.value.as_ref().map(|(body, slots)| (body, *slots))
    }
    /// Window filter expression when present.
    pub fn filter(&self) -> Option<(&CheckedBody, usize)> {
        self.filter.as_ref().map(|(body, slots)| (body, *slots))
    }
    /// Fraction predicate when present.
    pub fn predicate(&self) -> Option<(&CheckedBody, usize)> {
        self.predicate.as_ref().map(|(body, slots)| (body, *slots))
    }
    /// Threshold expression.
    pub fn threshold(&self) -> (&CheckedBody, usize) {
        (&self.threshold.0, self.threshold.1)
    }

    /// Borrow the evaluator-facing roots of each checked aggregate expression.
    pub fn read(&self) -> CheckedAggregateConditionsRef<'_> {
        CheckedAggregateConditionsRef {
            value: self
                .value
                .as_ref()
                .map(|(body, slots)| (body.root(), *slots)),
            filter: self
                .filter
                .as_ref()
                .map(|(body, slots)| (body.root(), *slots)),
            predicate: self
                .predicate
                .as_ref()
                .map(|(body, slots)| (body.root(), *slots)),
            threshold: (self.threshold.0.root(), self.threshold.1),
        }
    }
}

/// Borrowed evaluator-facing projection of a checked temporal aggregate.
#[derive(Clone, Copy, Debug)]
pub struct CheckedAggregateConditionsRef<'a> {
    /// Aggregate value expression when present.
    pub value: Option<(CheckedNode<'a>, usize)>,
    /// Window filter when present.
    pub filter: Option<(CheckedNode<'a>, usize)>,
    /// Fraction predicate when present.
    pub predicate: Option<(CheckedNode<'a>, usize)>,
    /// Threshold expression.
    pub threshold: (CheckedNode<'a>, usize),
}

/// A checked temporal clause with its evaluator-readable expressions.
#[derive(PartialEq)]
pub struct CheckedTemporalClause {
    name: String,
    profile: TemporalProfile,
    over: (String, ValueType),
    clock: String,
    clock_binding: NodeKey,
    horizon: Option<u64>,
    formula: CheckedFormula,
    activation: Activation,
    trigger: Option<(String, ValueType)>,
    captures: Vec<(String, ValueType)>,
    fairness: Vec<FairnessConstraint>,
    protocol_fairness: Vec<CheckedProtocolFairness>,
    claim: TemporalClaim,
    capture_site: CaptureSite,
    aggregates: BTreeMap<usize, CheckedAggregate>,
    property_form: Option<PropertyForm>,
    timed_form: Option<TimedPropertyForm>,
}

impl DebugWith for CheckedTemporalClause {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            name,
            profile,
            over,
            clock,
            clock_binding,
            horizon,
            formula,
            activation,
            trigger,
            captures,
            fairness,
            protocol_fairness,
            claim,
            capture_site,
            aggregates,
            property_form,
            timed_form,
        } = self;
        f.debug_struct("CheckedTemporalClause")
            .field("name", name)
            .field("profile", profile)
            .field("over", over)
            .field("clock", clock)
            .field("clock_binding", &NodeKeyDebug(clock_binding, table))
            .field("horizon", horizon)
            .field("claim", claim)
            .field("formula", formula)
            .field("activation", activation)
            .field("trigger", trigger)
            .field("captures", captures)
            .field("fairness", fairness)
            .field("protocol_fairness", protocol_fairness)
            .field("aggregates", aggregates)
            .field("property_form", property_form)
            .field("timed_form", timed_form)
            .field("capture_site", capture_site)
            .finish()
    }
}

impl fmt::Debug for CheckedTemporalClause {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedTemporalClause {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        name: String,
        profile: TemporalProfile,
        over: (String, ValueType),
        clock: String,
        clock_binding: NodeKey,
        horizon: Option<u64>,
        formula: CheckedFormula,
        activation: Activation,
        trigger: Option<(String, ValueType)>,
        captures: Vec<(String, ValueType)>,
        fairness: Vec<FairnessConstraint>,
        protocol_fairness: Vec<CheckedProtocolFairness>,
        claim: TemporalClaim,
        capture_site: CaptureSite,
        aggregates: BTreeMap<usize, CheckedAggregate>,
        property_form: Option<PropertyForm>,
        time_bound: bool,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Self, Stop> {
        let timed_form = if time_bound {
            Some(TimedPropertyForm::of(
                &formula, activation, bounds, storage,
            )?)
        } else {
            None
        };
        Ok(Self {
            name,
            profile,
            over,
            clock,
            clock_binding,
            horizon,
            formula,
            activation,
            trigger,
            captures,
            fairness,
            protocol_fairness,
            claim,
            capture_site,
            aggregates,
            property_form,
            timed_form,
        })
    }
    /// Each window aggregate's term, keyed by formula node index.
    #[implements("FR-400-AC-44")]
    pub fn aggregates(&self) -> &BTreeMap<usize, CheckedAggregate> {
        &self.aggregates
    }
    /// The property form the checker classified the clause as, if any.
    #[implements("FR-400-AC-45")]
    pub const fn property_form(&self) -> Option<PropertyForm> {
        self.property_form
    }
    /// The FR-234 form of a clause whose intervals are read in a time
    /// binding; none for any other clause.
    #[implements("FR-400-AC-46")]
    pub fn timed_form(&self) -> Option<&TimedPropertyForm> {
        self.timed_form.as_ref()
    }
    /// Clause name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Admitted temporal profile.
    pub const fn profile(&self) -> TemporalProfile {
        self.profile
    }
    /// Over parameter and type.
    pub fn over(&self) -> &(String, ValueType) {
        &self.over
    }
    /// Clock role name.
    pub fn clock(&self) -> &str {
        &self.clock
    }
    /// Clock binding identity.
    pub fn clock_binding(&self) -> &NodeKey {
        &self.clock_binding
    }
    /// Finite horizon when present.
    pub const fn horizon(&self) -> Option<u64> {
        self.horizon
    }
    /// Checked formula arena.
    pub fn formula(&self) -> &CheckedFormula {
        &self.formula
    }
    /// Activation behavior.
    pub const fn activation(&self) -> Activation {
        self.activation
    }
    /// Trigger binding when the activation is guarded.
    pub fn trigger(&self) -> Option<&(String, ValueType)> {
        self.trigger.as_ref()
    }
    /// Captured variables and their types.
    pub fn captures(&self) -> &[(String, ValueType)] {
        &self.captures
    }
    /// Operation fairness constraints.
    pub fn fairness(&self) -> &[FairnessConstraint] {
        &self.fairness
    }
    /// Protocol fairness constraints.
    pub fn protocol_fairness(&self) -> &[CheckedProtocolFairness] {
        &self.protocol_fairness
    }
    /// Claim domain metadata.
    pub fn claim(&self) -> &TemporalClaim {
        &self.claim
    }
    /// Capture evaluation location class.
    pub const fn capture_site(&self) -> CaptureSite {
        self.capture_site
    }
}

/// A formula aggregate attached to its owning temporal clause claim.
#[derive()]
pub struct CheckedTemporalClauseNode {
    clause: CheckedTemporalClause,
    identity: NodeKey,
    claim: Origin,
    over: NodeKey,
    formula_nodes: Vec<NodeKey>,
    conditions: BTreeMap<usize, (CheckedBody, usize)>,
    aggregates: BTreeMap<usize, CheckedAggregateConditions>,
    guard: Option<(CheckedBody, usize)>,
    captures: Vec<(CheckedBody, usize)>,
}

impl DebugWith for CheckedTemporalClauseNode {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            clause,
            identity,
            claim,
            over,
            formula_nodes,
            conditions,
            aggregates,
            guard,
            captures,
        } = self;
        f.debug_struct("CheckedTemporalClauseNode")
            .field("clause", &With(clause, table))
            .field("identity", &NodeKeyDebug(identity, table))
            .field("claim", claim)
            .field("over", &NodeKeyDebug(over, table))
            .field("formula_nodes", &NodeList(formula_nodes.iter(), table))
            .field("conditions", conditions)
            .field("aggregates", aggregates)
            .field("guard", guard)
            .field("captures", captures)
            .finish()
    }
}

impl fmt::Debug for CheckedTemporalClauseNode {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedTemporalClauseNode {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        clause: CheckedTemporalClause,
        identity: NodeKey,
        claim: Origin,
        over: NodeKey,
        formula_nodes: Vec<NodeKey>,
        conditions: BTreeMap<usize, (CheckedBody, usize)>,
        aggregates: BTreeMap<usize, CheckedAggregateConditions>,
        guard: Option<(CheckedBody, usize)>,
        captures: Vec<(CheckedBody, usize)>,
    ) -> Self {
        Self {
            clause,
            identity,
            claim,
            over,
            formula_nodes,
            conditions,
            aggregates,
            guard,
            captures,
        }
    }
    /// Checked temporal clause.
    pub fn clause(&self) -> &CheckedTemporalClause {
        &self.clause
    }
    /// Temporal clause node identity.
    pub fn identity(&self) -> &NodeKey {
        &self.identity
    }
    /// Claim occurrence identity.
    pub fn claim(&self) -> &Origin {
        &self.claim
    }
    /// Over-parameter node identity.
    pub fn over(&self) -> &NodeKey {
        &self.over
    }
    /// Formula arena node identities.
    pub fn formula_nodes(&self) -> &[NodeKey] {
        &self.formula_nodes
    }
    /// Checked holds conditions keyed by formula node index.
    pub fn conditions(&self) -> &BTreeMap<usize, (CheckedBody, usize)> {
        &self.conditions
    }
    /// Checked aggregate projections keyed by formula node index.
    pub fn aggregates(&self) -> &BTreeMap<usize, CheckedAggregateConditions> {
        &self.aggregates
    }
    /// Activation guard when present.
    pub fn guard(&self) -> Option<(&CheckedBody, usize)> {
        self.guard.as_ref().map(|(body, slots)| (body, *slots))
    }
    /// Capture initializers in source order.
    pub fn captures(&self) -> &[(CheckedBody, usize)] {
        &self.captures
    }

    /// The slots the clause's captures take: after `over` and the trigger
    /// binder, when there is one.
    fn capture_slots(&self) -> core::ops::Range<usize> {
        let first = 1 + usize::from(self.clause.trigger().is_some());
        first..first + self.clause.captures().len()
    }

    /// The index among the captures that `kind` reads, if it reads one.
    fn capture_read_by(slots: &core::ops::Range<usize>, kind: &NodeKind<NodeId>) -> Option<usize> {
        match kind {
            NodeKind::Local(slot) if slots.contains(slot) => Some(slot - slots.start),
            _ => None,
        }
    }

    /// Whether the `holds` or aggregate atom `atom` reads one of the clause's
    /// captures, so that its value depends on the activation it is read for.
    #[implements("FR-400-AC-48")]
    pub fn atom_reads_captures(&self, atom: FormulaNodeId) -> bool {
        let slots = self.capture_slots();
        if slots.is_empty() {
            return false;
        }
        let reads = |root: CheckedNode<'_>| {
            subtree(root).any(|node| Self::capture_read_by(&slots, node.kind()).is_some())
        };
        if let Some((body, _)) = self.conditions.get(&atom.index()) {
            return reads(body.root());
        }
        self.aggregates.get(&atom.index()).is_some_and(|aggregate| {
            let aggregate = aggregate.read();
            [aggregate.value, aggregate.filter, aggregate.predicate]
                .into_iter()
                .flatten()
                .chain([aggregate.threshold])
                .any(|(root, _)| reads(root))
        })
    }

    /// The first capture, in source order, that a `holds` condition reads.
    #[implements("FR-400-AC-49")]
    pub fn captured_read(&self) -> Option<usize> {
        self.captured_reads().into_iter().next()
    }

    /// Every capture a `holds` condition reads, ascending and each once.
    #[implements("FR-400-AC-49")]
    pub fn captured_reads(&self) -> Vec<usize> {
        let slots = self.capture_slots();
        let reads: BTreeSet<usize> = self
            .conditions
            .values()
            .flat_map(|(body, _)| subtree(body.root()))
            .filter_map(|node| Self::capture_read_by(&slots, node.kind()))
            .collect();
        reads.into_iter().collect()
    }

    /// The captures among [`Self::captured_reads`] whose every read in a
    /// `holds` condition is a direct operand of `=` or `!=` whose other
    /// operand reads a step identity and no capture. Once the protocol
    /// instance an obligation is bound to is removed, no comparison can
    /// depend on such a value.
    #[implements("FR-400-AC-50")]
    pub fn dead_capture_reads(&self) -> Vec<usize> {
        let slots = self.capture_slots();
        let mut total = alloc::vec![0_usize; slots.len()];
        let mut shielded = alloc::vec![0_usize; slots.len()];
        for (body, _) in self.conditions.values() {
            for node in subtree(body.root()) {
                if let Some(count) = Self::capture_read_by(&slots, node.kind())
                    .and_then(|index| total.get_mut(index))
                {
                    *count += 1;
                }
                let NodeKind::Equality(_, _, left, right) = node.kind() else {
                    continue;
                };
                for (operand, other) in [(*left, *right), (*right, *left)] {
                    let Some(index) = Self::capture_read_by(&slots, node.at(operand).kind()) else {
                        continue;
                    };
                    let other = node.at(other);
                    let reads_step = subtree(other)
                        .any(|inner| matches!(inner.kind(), NodeKind::StepRead { .. }));
                    let reads_capture = subtree(other)
                        .any(|inner| Self::capture_read_by(&slots, inner.kind()).is_some());
                    if reads_step && !reads_capture {
                        if let Some(count) = shielded.get_mut(index) {
                            *count += 1;
                        }
                    }
                }
            }
        }
        total
            .iter()
            .zip(&shielded)
            .enumerate()
            .filter(|(_, (total, shielded))| **total > 0 && total == shielded)
            .map(|(index, _)| index)
            .collect()
    }

    /// The step-identity reads held by this clause's own expression bodies:
    /// holds conditions, aggregate expressions, activation guard and capture
    /// initializers.
    ///
    /// This does not follow `Call`, `ImportedCall` or `Dispatch` into callee
    /// bodies. It is complete only because FR-828 refuses a step read in a
    /// predicate or an operation body, so a read can only sit in the clause's
    /// own bodies. The FSL checker enforces that rule; `construct::step_read`
    /// does not, so a consumer that cannot rule it out must treat every node
    /// as read.
    pub fn step_reads(&self) -> BTreeSet<StepIdentityRead> {
        let aggregates = self.aggregates.values().flat_map(|aggregate| {
            [
                aggregate.value(),
                aggregate.filter(),
                aggregate.predicate(),
                Some(aggregate.threshold()),
            ]
            .into_iter()
            .flatten()
            .map(|(body, _)| body)
        });
        self.conditions
            .values()
            .map(|(body, _)| body)
            .chain(aggregates)
            .chain(self.guard.as_ref().map(|(body, _)| body))
            .chain(self.captures.iter().map(|(body, _)| body))
            .flat_map(CheckedBody::step_reads)
            .collect()
    }
}

/// `root` and every node under it, without recursion.
fn subtree(root: CheckedNode<'_>) -> impl Iterator<Item = CheckedNode<'_>> {
    let mut pending = alloc::vec![root];
    core::iter::from_fn(move || {
        let node = pending.pop()?;
        pending.extend(node.children_iter());
        Some(node)
    })
}

/// The kind of a timed model's time source.
#[derive(Debug, Eq, Hash, PartialEq)]
pub enum TimeSourceKind {
    /// Dense time.
    Dense,
    /// A discrete tick operation with an exact positive period.
    Tick {
        /// The resolved tick operation name.
        operation: String,
        /// The exact period in the configured unit.
        period: Rational,
    },
}

/// The model-time clock bound to a temporal clause.
#[derive(Debug, Eq, Hash, PartialEq)]
pub struct ModelTimeBinding {
    model: String,
    source: TimeSourceKind,
    unit: String,
}

impl ModelTimeBinding {
    #[cfg(feature = "construct")]
    pub(crate) fn new(model: String, source: TimeSourceKind, unit: String) -> Self {
        Self {
            model,
            source,
            unit,
        }
    }

    /// Return the model name whose clock this clause uses.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Return the model's resolved time source.
    pub fn source(&self) -> &TimeSourceKind {
        &self.source
    }

    /// Return the unit used by the interval bounds.
    pub fn unit(&self) -> &str {
        &self.unit
    }
}
