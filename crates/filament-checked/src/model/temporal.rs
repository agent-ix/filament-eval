// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked temporal formula values read by evaluators (FR-400).

use super::protocol::CheckedProtocolFairness;
use crate::node::{CheckedBody, CheckedNode, StepIdentityRead};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::Rational;
use filament_exact::{NodeKey, Origin, ValueType};
use filament_semantic_value::bound::{DomainKind, TemporalInterval, TemporalUpper, TimedInterval};
use filament_semantic_value::fairness::FairnessConstraint;
use filament_semantic_value::fairness::FairnessKind;

use super::capability::Capability;
use super::population::PopulationDomain;

/// An admitted temporal interval.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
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
#[derive(Clone, Debug, Eq, PartialEq)]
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
#[derive(Clone, Debug, Eq, PartialEq)]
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

/// One formula aggregate's checked expressions and evaluation slot counts.
#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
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
    ) -> Self {
        Self {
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
        }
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
#[derive(Clone, Debug, PartialEq)]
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

/// The kind of a timed model's time source.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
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
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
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
