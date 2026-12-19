// SPDX-License-Identifier: AGPL-3.0-or-later
//! Span-free timing and scheduling values read by the evaluator (FR-400).

use crate::key::DeclarationKey;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{
    order_numbers, Bounds, NodeKey, OrderedOperands, OrderingOperator, Outcome, Rational, Stop,
    StorageBudget,
};
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug, With};
use ix_trace_rs::implements;

/// A checked periodic or sporadic arrival model.
#[derive(Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Arrival {
    /// Periodic release interval.
    Periodic { period: Rational },
    /// Minimum sporadic inter-arrival time.
    Sporadic { min_interarrival: Rational },
}

/// A task's checked execution-time budget.
#[derive(Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Wcet {
    /// Single criticality budget.
    Single(Rational),
    /// Low and high criticality budgets.
    Dual { lo: Rational, hi: Rational },
}

/// Task criticality.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Criticality {
    Lo,
    Hi,
}

/// One span-free checked task.
#[derive(Debug, Eq, PartialEq)]
pub struct Task {
    name: String,
    arrival: Arrival,
    deadline: Rational,
    bcet: Rational,
    wcet: Wcet,
    priority: Option<u64>,
    criticality: Criticality,
    jitter: Rational,
    blocking: Rational,
}

impl Task {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        name: String,
        arrival: Arrival,
        deadline: Rational,
        bcet: Rational,
        wcet: Wcet,
        priority: Option<u64>,
        criticality: Criticality,
        jitter: Rational,
        blocking: Rational,
    ) -> Self {
        Self {
            name,
            arrival,
            deadline,
            bcet,
            wcet,
            priority,
            criticality,
            jitter,
            blocking,
        }
    }
    /// Task name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Arrival model.
    pub fn arrival(&self) -> &Arrival {
        &self.arrival
    }
    /// Relative deadline.
    pub fn deadline(&self) -> &Rational {
        &self.deadline
    }
    /// Best-case execution time.
    pub fn bcet(&self) -> &Rational {
        &self.bcet
    }
    /// Worst-case execution-time bound.
    pub fn wcet(&self) -> &Wcet {
        &self.wcet
    }
    /// Declared priority, where smaller is higher.
    pub const fn priority(&self) -> Option<u64> {
        self.priority
    }
    /// Criticality level.
    pub const fn criticality(&self) -> Criticality {
        self.criticality
    }
    /// Release jitter.
    pub fn jitter(&self) -> &Rational {
        &self.jitter
    }
    /// Blocking term.
    pub fn blocking(&self) -> &Rational {
        &self.blocking
    }
}

/// A checked scheduling policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum SchedulingPolicy {
    FixedPriority,
    Edf,
    Amc,
}

/// The five-way comparison a clock constraint and a window aggregate apply.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ClockOp {
    /// Strictly less than the bound.
    Less,
    /// Less than or equal to the bound.
    LessOrEqual,
    /// Equal to the bound.
    Equal,
    /// Greater than or equal to the bound.
    GreaterOrEqual,
    /// Strictly greater than the bound.
    Greater,
}
impl ClockOp {
    /// Whether `value` satisfies the comparison with `bound`.
    pub fn holds(
        self,
        value: &Rational,
        bound: &Rational,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<bool, Stop> {
        let operands = OrderedOperands::Rationals(value, bound);
        let order = |operator| match order_numbers(operator, operands, bounds, storage) {
            Outcome::Completed(holds) => Ok(holds),
            Outcome::Stopped(stop) => Err(stop),
        };
        Ok(match self {
            Self::Less => order(OrderingOperator::Less)?,
            Self::LessOrEqual => order(OrderingOperator::LessOrEqual)?,
            Self::GreaterOrEqual => order(OrderingOperator::GreaterOrEqual)?,
            Self::Greater => order(OrderingOperator::Greater)?,
            Self::Equal => {
                !order(OrderingOperator::Less)? && !order(OrderingOperator::Greater)?
            }
        })
    }
}

/// One task set's source-free timing domain and tasks.
#[derive(Eq, PartialEq)]
pub struct CheckedTaskSet {
    name: String,
    unit: Option<String>,
    unit_node: Option<NodeKey>,
    dimension_node: Option<NodeKey>,
    tasks: Vec<Task>,
}

impl DebugWith for CheckedTaskSet {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            name,
            unit,
            unit_node,
            dimension_node,
            tasks,
        } = self;
        f.debug_struct("CheckedTaskSet")
            .field("name", name)
            .field("unit", unit)
            .field(
                "unit_node",
                &unit_node.as_ref().map(|key| NodeKeyDebug(key, table)),
            )
            .field(
                "dimension_node",
                &dimension_node.as_ref().map(|key| NodeKeyDebug(key, table)),
            )
            .field("tasks", tasks)
            .finish()
    }
}

impl fmt::Debug for CheckedTaskSet {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedTaskSet {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        unit: Option<String>,
        unit_node: Option<NodeKey>,
        dimension_node: Option<NodeKey>,
        tasks: Vec<Task>,
    ) -> Self {
        Self {
            name,
            unit,
            unit_node,
            dimension_node,
            tasks,
        }
    }
    /// Task-set name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Time-unit name, if a task declared one.
    pub fn unit(&self) -> Option<&str> {
        self.unit.as_deref()
    }
    /// Unit node identity, if present.
    pub fn unit_node(&self) -> Option<&NodeKey> {
        self.unit_node.as_ref()
    }
    /// Unit dimension identity, if present.
    pub fn dimension_node(&self) -> Option<&NodeKey> {
        self.dimension_node.as_ref()
    }
    /// Tasks in declaration order.
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }
}

/// A task-set schedulability claim.
#[derive(Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum ScheduleClaim {
    /// Analyze the complete task set under one policy.
    Schedulable(SchedulingPolicy),
    /// Bound a task response time.
    Response { task: String, bound: Rational },
}

/// Checked scheduling claim without source spans.
#[derive(Debug, Eq, PartialEq)]
pub struct CheckedScheduleClaim {
    name: String,
    task_set: String,
    claim: ScheduleClaim,
    node: Option<NodeKey>,
    occurrence: u64,
}

impl CheckedScheduleClaim {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        task_set: String,
        claim: ScheduleClaim,
        node: Option<NodeKey>,
        occurrence: u64,
    ) -> Self {
        Self {
            name,
            task_set,
            claim,
            node,
            occurrence,
        }
    }
    /// Claim name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Referenced task set.
    pub fn task_set(&self) -> &str {
        &self.task_set
    }
    /// Claim payload.
    pub fn claim(&self) -> &ScheduleClaim {
        &self.claim
    }
    /// Package claim-node identity when available.
    pub fn node(&self) -> Option<&NodeKey> {
        self.node.as_ref()
    }
    /// Claim occurrence ordinal on its normalized package node.
    pub const fn occurrence(&self) -> u64 {
        self.occurrence
    }
    /// Effective scheduling policy.
    pub fn policy(&self) -> SchedulingPolicy {
        match self.claim {
            ScheduleClaim::Schedulable(policy) => policy,
            ScheduleClaim::Response { .. } => SchedulingPolicy::FixedPriority,
        }
    }
}

/// One evaluator-readable operation release of a checked task.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedRelease {
    task_set: String,
    task: String,
    operation: ProbabilisticOperation,
}

impl CheckedRelease {
    #[cfg(feature = "construct")]
    pub(crate) fn new(task_set: String, task: String, operation: ProbabilisticOperation) -> Self {
        Self {
            task_set,
            task,
            operation,
        }
    }
    /// Task set name.
    pub fn task_set(&self) -> &str {
        &self.task_set
    }
    /// Released task name.
    pub fn task(&self) -> &str {
        &self.task
    }
    /// Operation that releases one task job per step.
    pub fn operation(&self) -> &ProbabilisticOperation {
        &self.operation
    }
}

/// One evaluator-readable criticality mode switch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedModeSwitch {
    task_set: String,
    operation: ProbabilisticOperation,
}

impl CheckedModeSwitch {
    #[cfg(feature = "construct")]
    pub(crate) fn new(task_set: String, operation: ProbabilisticOperation) -> Self {
        Self {
            task_set,
            operation,
        }
    }
    /// Task set whose product switches to high mode.
    pub fn task_set(&self) -> &str {
        &self.task_set
    }
    /// Operation whose step switches the mode.
    pub fn operation(&self) -> &ProbabilisticOperation {
        &self.operation
    }
}

/// Source-free task sets and evaluator-visible scheduling premises.
#[derive(Default, Eq, PartialEq)]
pub struct CheckedTaskSets {
    task_sets: Vec<CheckedTaskSet>,
    claims: Vec<CheckedScheduleClaim>,
    releases: Vec<CheckedRelease>,
    mode_switches: Vec<CheckedModeSwitch>,
}

impl DebugWith for CheckedTaskSets {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            task_sets,
            claims,
            releases,
            mode_switches,
        } = self;
        f.debug_struct("CheckedTaskSets")
            .field("task_sets", &With(task_sets, table))
            .field("claims", claims)
            .field("releases", releases)
            .field("mode_switches", mode_switches)
            .finish()
    }
}

impl fmt::Debug for CheckedTaskSets {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedTaskSets {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        task_sets: Vec<CheckedTaskSet>,
        claims: Vec<CheckedScheduleClaim>,
        releases: Vec<CheckedRelease>,
        mode_switches: Vec<CheckedModeSwitch>,
    ) -> Self {
        Self {
            task_sets,
            claims,
            releases,
            mode_switches,
        }
    }
    /// Task sets in checker-supplied order.
    pub fn task_sets(&self) -> &[CheckedTaskSet] {
        &self.task_sets
    }
    /// Claims in checker-supplied order.
    pub fn claims(&self) -> &[CheckedScheduleClaim] {
        &self.claims
    }
    /// Release premises in checker-supplied order.
    pub fn releases(&self) -> &[CheckedRelease] {
        &self.releases
    }
    /// Mode-switch premises in checker-supplied order.
    pub fn mode_switches(&self) -> &[CheckedModeSwitch] {
        &self.mode_switches
    }
    /// Releases selected by operation identity.
    pub fn released_by<'a>(
        &'a self,
        operation: &'a crate::key::DeclarationKey,
    ) -> impl Iterator<Item = &'a CheckedRelease> + 'a {
        self.releases
            .iter()
            .filter(move |release| release.operation().key() == operation)
    }
    /// Task set selected by a claim's name.
    pub fn task_set_of(&self, claim: &CheckedScheduleClaim) -> Option<&CheckedTaskSet> {
        self.task_sets
            .iter()
            .find(|task_set| task_set.name() == claim.task_set())
    }
}

/// A probabilistic operation resolved against a model package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProbabilisticOperation {
    model: String,
    key: DeclarationKey,
    declaring: filament_exact::EffectiveId,
    declaring_key: Option<DeclarationKey>,
    name: String,
}
impl ProbabilisticOperation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        model: String,
        key: DeclarationKey,
        declaring: filament_exact::EffectiveId,
        declaring_key: Option<DeclarationKey>,
        name: String,
    ) -> Self {
        Self {
            model,
            key,
            declaring,
            declaring_key,
            name,
        }
    }
    /// Model alias.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// Operation declaration key.
    pub fn key(&self) -> &DeclarationKey {
        &self.key
    }
    /// Declaring object type.
    pub fn declaring(&self) -> &filament_exact::EffectiveId {
        &self.declaring
    }
    /// Declaring model member key when present.
    pub fn declaring_key(&self) -> Option<&DeclarationKey> {
        self.declaring_key.as_ref()
    }
    /// Operation name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A named per-operation workload weight set.
#[derive(Debug, PartialEq)]
pub struct Workload {
    declared: usize,
    name: String,
    model: String,
    package: String,
    model_key: Option<DeclarationKey>,
    operations: Vec<(ProbabilisticOperation, Rational)>,
}

impl Workload {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declared: usize,
        name: String,
        model: String,
        package: String,
        model_key: Option<DeclarationKey>,
        operations: Vec<(ProbabilisticOperation, Rational)>,
    ) -> Self {
        Self {
            declared,
            name,
            model,
            package,
            model_key,
            operations,
        }
    }
    /// Declaration order in the probabilistic model.
    pub const fn declared(&self) -> usize {
        self.declared
    }
    /// Workload name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Model alias.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// The identity of the domain package the model alias is bound to.
    #[implements("FR-400-AC-56")]
    pub fn package(&self) -> &str {
        &self.package
    }
    /// Model node identity when the alias has a package node.
    pub fn model_key(&self) -> Option<&DeclarationKey> {
        self.model_key.as_ref()
    }
    /// Operation weights in declaration order.
    pub fn operations(&self) -> &[(ProbabilisticOperation, Rational)] {
        &self.operations
    }
}
