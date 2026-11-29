// SPDX-License-Identifier: AGPL-3.0-or-later
//! Span-free timing and scheduling values read by the evaluator (FR-400).

use crate::key::DeclarationKey;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{NodeKey, Rational};

/// A checked periodic or sporadic arrival model.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Arrival {
    /// Periodic release interval.
    Periodic { period: Rational },
    /// Minimum sporadic inter-arrival time.
    Sporadic { min_interarrival: Rational },
}

/// A task's checked execution-time budget.
#[derive(Clone, Debug, Eq, PartialEq)]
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
#[derive(Clone, Debug, Eq, PartialEq)]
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

/// A clock comparison operator.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[allow(missing_docs)]
pub enum ClockOp {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
}

/// One task set's source-free timing domain and tasks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedTaskSet {
    name: String,
    unit: Option<String>,
    unit_node: Option<NodeKey>,
    dimension_node: Option<NodeKey>,
    tasks: Vec<Task>,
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
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum ScheduleClaim {
    /// Analyze the complete task set under one policy.
    Schedulable(SchedulingPolicy),
    /// Bound a task response time.
    Response { task: String, bound: Rational },
}

/// Checked scheduling claim without source spans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedScheduleClaim {
    name: String,
    task_set: String,
    claim: ScheduleClaim,
    node: Option<NodeKey>,
}

impl CheckedScheduleClaim {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        task_set: String,
        claim: ScheduleClaim,
        node: Option<NodeKey>,
    ) -> Self {
        Self {
            name,
            task_set,
            claim,
            node,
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
    /// Effective scheduling policy.
    pub fn policy(&self) -> SchedulingPolicy {
        match self.claim {
            ScheduleClaim::Schedulable(policy) => policy,
            ScheduleClaim::Response { .. } => SchedulingPolicy::FixedPriority,
        }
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
#[derive(Clone, Debug, PartialEq)]
pub struct Workload {
    name: String,
    model: String,
    model_key: Option<DeclarationKey>,
    operations: Vec<(ProbabilisticOperation, Rational)>,
}

impl Workload {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        model: String,
        model_key: Option<DeclarationKey>,
        operations: Vec<(ProbabilisticOperation, Rational)>,
    ) -> Self {
        Self {
            name,
            model,
            model_key,
            operations,
        }
    }
    /// Workload name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Model alias.
    pub fn model(&self) -> &str {
        &self.model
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
