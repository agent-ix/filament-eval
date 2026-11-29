// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free protocol projections read by evaluators (FR-400).

use super::operation::ClauseOperation;
use crate::node::CheckedBody;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, NodeKey, ValueType};
use filament_semantic_value::fairness::{FairnessGranularity, FairnessKind};
use filament_semantic_value::protocol::AccessOrdering;

/// Identity of one control node in a checked protocol tree.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ProtocolNodeId(usize);
impl ProtocolNodeId {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(index: usize) -> Self {
        Self(index)
    }
    /// Control-node position.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// How a parallel join handles branches it leaves outstanding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedOutstanding {
    Continue,
    Cancel,
}

/// Policy for joining parallel protocol branches.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedJoinPolicy {
    /// Wait for all branches.
    All,
    /// Continue after one branch.
    Any,
    /// Continue after the stated number of branches.
    Quorum(u64),
    /// Use a checked predicate function node.
    Predicate { function: NodeKey },
}

/// Protocol control kinds the evaluator interprets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum ControlKind {
    Sequence,
    Branch,
    Parallel,
    Attempt,
    Choice,
    Case,
    Repeat,
    Await,
    Check,
    Send,
    Receive,
    Event,
    Fence,
    Finish,
    CompensationTemplate,
}

/// Evaluator action associated with a protocol control kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum ControlStep {
    Sequence,
    Branch,
    Parallel,
    Attempt,
    Choice,
    Case,
    Repeat,
    Await,
    Check,
    Send,
    Receive,
    Event,
    Fence,
    Finish,
    CompensationTemplate,
}

/// Evaluator-readable ordering premise for a protocol channel.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedOrdering {
    /// Messages have no declared ordering guarantee.
    Unordered,
    /// FIFO ordering by a checked key expression.
    Fifo {
        binder: String,
        value_type: ValueType,
        key: CheckedBody,
        slots: usize,
    },
}

/// One source-free checked protocol channel.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedChannel {
    name: String,
    from: String,
    to: String,
    carries: ValueType,
    ordering: CheckedOrdering,
    delivery: filament_semantic_value::protocol::ChannelDelivery,
    capacity: filament_semantic_value::protocol::ChannelCapacity,
    overflow: filament_semantic_value::protocol::ChannelOverflow,
}
impl CheckedChannel {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        from: String,
        to: String,
        carries: ValueType,
        ordering: CheckedOrdering,
        delivery: filament_semantic_value::protocol::ChannelDelivery,
        capacity: filament_semantic_value::protocol::ChannelCapacity,
        overflow: filament_semantic_value::protocol::ChannelOverflow,
    ) -> Self {
        Self {
            name,
            from,
            to,
            carries,
            ordering,
            delivery,
            capacity,
            overflow,
        }
    }
    /// Channel name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Sender role name.
    pub fn from(&self) -> &str {
        &self.from
    }
    /// Receiver role name.
    pub fn to(&self) -> &str {
        &self.to
    }
    /// Payload type.
    pub fn carries(&self) -> &ValueType {
        &self.carries
    }
    /// Ordering premise.
    pub fn ordering(&self) -> &CheckedOrdering {
        &self.ordering
    }
    /// Delivery premise.
    pub const fn delivery(&self) -> filament_semantic_value::protocol::ChannelDelivery {
        self.delivery
    }
    /// Capacity premise.
    pub fn capacity(&self) -> &filament_semantic_value::protocol::ChannelCapacity {
        &self.capacity
    }
    /// Overflow premise.
    pub const fn overflow(&self) -> filament_semantic_value::protocol::ChannelOverflow {
        self.overflow
    }
}

/// Checked loop invariant and ranking variant.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedLoopProof {
    invariant: CheckedBody,
    variant: CheckedBody,
}
impl CheckedLoopProof {
    #[cfg(feature = "construct")]
    pub(crate) fn new(invariant: CheckedBody, variant: CheckedBody) -> Self {
        Self { invariant, variant }
    }
    /// Loop invariant expression.
    pub fn invariant(&self) -> &CheckedBody {
        &self.invariant
    }
    /// Termination ranking expression.
    pub fn variant(&self) -> &CheckedBody {
        &self.variant
    }
}

/// The identity and routing information of one checked attempt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedAttempt {
    declaration: usize,
    operation: ClauseOperation,
    receiver: EffectiveId,
    anchor: NodeKey,
    frame: NodeKey,
    contracts: Vec<NodeKey>,
}
impl CheckedAttempt {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declaration: usize,
        operation: ClauseOperation,
        receiver: EffectiveId,
        anchor: NodeKey,
        frame: NodeKey,
        contracts: Vec<NodeKey>,
    ) -> Self {
        Self {
            declaration,
            operation,
            receiver,
            anchor,
            frame,
            contracts,
        }
    }
    /// Declaration index.
    pub const fn declaration(&self) -> usize {
        self.declaration
    }
    /// Selected operation.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    /// Receiver type.
    pub fn receiver(&self) -> &EffectiveId {
        &self.receiver
    }
    /// Operation anchor identity.
    pub fn anchor(&self) -> &NodeKey {
        &self.anchor
    }
    /// Operation frame identity.
    pub fn frame(&self) -> &NodeKey {
        &self.frame
    }
    /// Referenced contract clause identities.
    pub fn contracts(&self) -> &[NodeKey] {
        &self.contracts
    }
}

/// One side-effect-free operation recommendation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedRecommendation {
    declaration: usize,
    role: String,
    operation: ClauseOperation,
    receiver: EffectiveId,
    anchor: NodeKey,
    contracts: Vec<NodeKey>,
}
impl CheckedRecommendation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        declaration: usize,
        role: String,
        operation: ClauseOperation,
        receiver: EffectiveId,
        anchor: NodeKey,
        contracts: Vec<NodeKey>,
    ) -> Self {
        Self {
            declaration,
            role,
            operation,
            receiver,
            anchor,
            contracts,
        }
    }
    /// Source declaration position.
    pub const fn declaration(&self) -> usize {
        self.declaration
    }
    /// Owning role name.
    pub fn role(&self) -> &str {
        &self.role
    }
    /// Selected operation.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    /// Receiver type.
    pub fn receiver(&self) -> &EffectiveId {
        &self.receiver
    }
    /// Operation anchor identity.
    pub fn anchor(&self) -> &NodeKey {
        &self.anchor
    }
    /// Contract clause identities.
    pub fn contracts(&self) -> &[NodeKey] {
        &self.contracts
    }
}

/// A port of one protocol control.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[allow(missing_docs)]
pub enum Port {
    Enter,
    Exit,
}

/// One port reference in the checked causal graph.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PortRef {
    node: ProtocolNodeId,
    port: Port,
}
impl PortRef {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(node: ProtocolNodeId, port: Port) -> Self {
        Self { node, port }
    }
    /// Control node.
    pub const fn node(self) -> ProtocolNodeId {
        self.node
    }
    /// Enter or exit port.
    pub const fn port(self) -> Port {
        self.port
    }
}

/// Origin rule of one protocol causal edge.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[allow(missing_docs)]
pub enum EdgeKind {
    Sequence,
    Branch,
    Join,
    RepeatProgress,
    RepeatBack,
    AwaitSuccess,
    AwaitTimeout,
    AwaitAnchor,
    Message,
    Effect,
}

/// One compiled protocol causal edge.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CausalEdge {
    kind: EdgeKind,
    from: PortRef,
    to: PortRef,
}
impl CausalEdge {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(kind: EdgeKind, from: PortRef, to: PortRef) -> Self {
        Self { kind, from, to }
    }
    /// Edge rule.
    pub const fn kind(self) -> EdgeKind {
        self.kind
    }
    /// Source port.
    pub const fn from(self) -> PortRef {
        self.from
    }
    /// Target port.
    pub const fn to(self) -> PortRef {
        self.to
    }
}

/// One node in the checked protocol control tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedControl {
    node: ProtocolNodeId,
    kind: ControlKind,
    name: String,
    path: Vec<String>,
    children: Vec<ProtocolNodeId>,
    observe_only: bool,
}
impl CheckedControl {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        node: ProtocolNodeId,
        kind: ControlKind,
        name: String,
        path: Vec<String>,
        children: Vec<ProtocolNodeId>,
        observe_only: bool,
    ) -> Self {
        Self {
            node,
            kind,
            name,
            path,
            children,
            observe_only,
        }
    }
    /// Node identity.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Control kind.
    pub const fn kind(&self) -> ControlKind {
        self.kind
    }
    /// Control name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Full root-to-control path.
    pub fn path(&self) -> &[String] {
        &self.path
    }
    /// Child controls in authored order.
    pub fn children(&self) -> &[ProtocolNodeId] {
        &self.children
    }
    /// Whether this starts an observe-only region.
    pub const fn observe_only(&self) -> bool {
        self.observe_only
    }
    /// Evaluator action for this control kind.
    pub const fn step(&self) -> ControlStep {
        match self.kind {
            ControlKind::Sequence => ControlStep::Sequence,
            ControlKind::Branch => ControlStep::Branch,
            ControlKind::Parallel => ControlStep::Parallel,
            ControlKind::Attempt => ControlStep::Attempt,
            ControlKind::Choice => ControlStep::Choice,
            ControlKind::Case => ControlStep::Case,
            ControlKind::Repeat => ControlStep::Repeat,
            ControlKind::Await => ControlStep::Await,
            ControlKind::Check => ControlStep::Check,
            ControlKind::Send => ControlStep::Send,
            ControlKind::Receive => ControlStep::Receive,
            ControlKind::Event => ControlStep::Event,
            ControlKind::Fence => ControlStep::Fence,
            ControlKind::Finish => ControlStep::Finish,
            ControlKind::CompensationTemplate => ControlStep::CompensationTemplate,
        }
    }
}

/// The evaluator-readable control tree in preorder.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CheckedControlTree {
    controls: Vec<CheckedControl>,
}
impl CheckedControlTree {
    #[cfg(feature = "construct")]
    pub(crate) fn new(controls: Vec<CheckedControl>) -> Self {
        Self { controls }
    }
    /// Controls in preorder, root first.
    pub fn controls(&self) -> &[CheckedControl] {
        &self.controls
    }
    /// Root control, if present.
    pub fn root(&self) -> Option<&CheckedControl> {
        self.controls.first()
    }
    /// Find a control by stable arena identity.
    pub fn control(&self, id: ProtocolNodeId) -> Option<&CheckedControl> {
        self.controls.iter().find(|control| control.node == id)
    }
}

/// A checked role and the model type it acts on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedRole {
    name: String,
    context: Option<EffectiveId>,
    model_member: Option<crate::key::DeclarationKey>,
    model_selection: Option<String>,
    replicated: bool,
    observe_only: bool,
}
impl CheckedRole {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        context: Option<EffectiveId>,
        model_member: Option<crate::key::DeclarationKey>,
        model_selection: Option<String>,
        replicated: bool,
        observe_only: bool,
    ) -> Self {
        Self {
            name,
            context,
            model_member,
            model_selection,
            replicated,
            observe_only,
        }
    }
    /// Role name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Bound object context when present.
    pub fn context(&self) -> Option<&EffectiveId> {
        self.context.as_ref()
    }
    /// Bound model declaration member when present.
    pub fn model_member(&self) -> Option<&crate::key::DeclarationKey> {
        self.model_member.as_ref()
    }
    /// Bound model selection when present.
    pub fn model_selection(&self) -> Option<&str> {
        self.model_selection.as_deref()
    }
    /// Whether this role is replicated.
    pub const fn replicated(&self) -> bool {
        self.replicated
    }
    /// Whether this role begins an observe-only boundary.
    pub const fn observe_only(&self) -> bool {
        self.observe_only
    }
}

/// The evaluator-readable source-free contents of one checked protocol.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedProtocol {
    name: String,
    resolved_anchors: Vec<ProtocolNodeId>,
    attempts: Vec<CheckedAttempt>,
    recommendations: Vec<CheckedRecommendation>,
    channels: Vec<CheckedChannel>,
    controls: CheckedControlTree,
    edges: Vec<CausalEdge>,
    roles: Vec<CheckedRole>,
    parallels: Vec<CheckedParallel>,
    awaits: Vec<CheckedAwait>,
    memory: CheckedMemory,
    terminal: CheckedTerminalMember,
    scheduling: CheckedScheduling,
}
impl CheckedProtocol {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        resolved_anchors: Vec<ProtocolNodeId>,
        attempts: Vec<CheckedAttempt>,
        recommendations: Vec<CheckedRecommendation>,
        channels: Vec<CheckedChannel>,
        controls: CheckedControlTree,
        edges: Vec<CausalEdge>,
        roles: Vec<CheckedRole>,
        parallels: Vec<CheckedParallel>,
        awaits: Vec<CheckedAwait>,
        memory: CheckedMemory,
        terminal: CheckedTerminalMember,
        scheduling: CheckedScheduling,
    ) -> Self {
        Self {
            name,
            resolved_anchors,
            attempts,
            recommendations,
            channels,
            controls,
            edges,
            roles,
            parallels,
            awaits,
            memory,
            terminal,
            scheduling,
        }
    }
    /// Protocol name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Resolved scoped anchors in declaration order.
    pub fn resolved_anchors(&self) -> &[ProtocolNodeId] {
        &self.resolved_anchors
    }
    /// Checked attempts.
    pub fn attempts(&self) -> &[CheckedAttempt] {
        &self.attempts
    }
    /// Checked recommendations.
    pub fn recommendations(&self) -> &[CheckedRecommendation] {
        &self.recommendations
    }
    /// Checked channels in declaration order.
    pub fn channels(&self) -> &[CheckedChannel] {
        &self.channels
    }
    /// Run control tree.
    pub fn controls(&self) -> &CheckedControlTree {
        &self.controls
    }
    /// Compiled causal edges.
    pub fn edges(&self) -> &[CausalEdge] {
        &self.edges
    }
    /// Checked roles in declaration order.
    pub fn roles(&self) -> &[CheckedRole] {
        &self.roles
    }
    /// Parallel joins in declaration order.
    pub fn parallels(&self) -> &[CheckedParallel] {
        &self.parallels
    }
    /// Checked awaits in declaration order.
    pub fn awaits(&self) -> &[CheckedAwait] {
        &self.awaits
    }
    /// Protocol memory premises.
    pub fn memory(&self) -> &CheckedMemory {
        &self.memory
    }
    /// Terminal-state premise.
    pub fn terminal(&self) -> &CheckedTerminalMember {
        &self.terminal
    }
    /// Scheduling premise.
    pub const fn scheduling(&self) -> CheckedScheduling {
        self.scheduling
    }
}

/// A checked join and its outstanding-branch rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedParallel {
    node: ProtocolNodeId,
    policy: CheckedJoinPolicy,
    joined: Vec<String>,
    outstanding: Option<CheckedOutstanding>,
}
impl CheckedParallel {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        node: ProtocolNodeId,
        policy: CheckedJoinPolicy,
        joined: Vec<String>,
        outstanding: Option<CheckedOutstanding>,
    ) -> Self {
        Self {
            node,
            policy,
            joined,
            outstanding,
        }
    }
    /// Parallel control identity.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Join policy.
    pub fn policy(&self) -> &CheckedJoinPolicy {
        &self.policy
    }
    /// Branch labels awaited in source order.
    pub fn joined(&self) -> &[String] {
        &self.joined
    }
    /// Outstanding-branch rule when specified.
    pub const fn outstanding(&self) -> Option<CheckedOutstanding> {
        self.outstanding
    }
}

/// Closed activation-relative await window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedDeadline {
    lower: u64,
    upper: u64,
}
impl CheckedDeadline {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(lower: u64, upper: u64) -> Self {
        Self { lower, upper }
    }
    /// Lower bound.
    pub const fn lower(self) -> u64 {
        self.lower
    }
    /// Upper bound.
    pub const fn upper(self) -> u64 {
        self.upper
    }
}

/// One checked await control.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedAwait {
    node: ProtocolNodeId,
    name: String,
    clock: String,
    within: CheckedDeadline,
    profile: Option<super::temporal::TemporalProfile>,
}
impl CheckedAwait {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        node: ProtocolNodeId,
        name: String,
        clock: String,
        within: CheckedDeadline,
        profile: Option<super::temporal::TemporalProfile>,
    ) -> Self {
        Self {
            node,
            name,
            clock,
            within,
            profile,
        }
    }
    /// Await control identity.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Await control name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Clock role name.
    pub fn clock(&self) -> &str {
        &self.clock
    }
    /// Closed time window.
    pub const fn within(&self) -> CheckedDeadline {
        self.within
    }
    /// Temporal profile used for its clock.
    pub const fn profile(&self) -> Option<super::temporal::TemporalProfile> {
        self.profile
    }
}

/// The protocol's intended terminal-state predicate.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedTerminalMember {
    #[default]
    None,
    When {
        predicate: CheckedBody,
        slot_names: Vec<String>,
    },
    Any,
}

/// Protocol scheduler premise.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedScheduling {
    #[default]
    Fair,
    Adversarial,
}

/// Access class for an attempt in a parallel region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum AccessClass {
    Load,
    Store,
    Rmw,
    Local,
}

/// Checked attempt access and memory ordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedAccess {
    node: ProtocolNodeId,
    class: Option<AccessClass>,
    ordering: Option<AccessOrdering>,
}
impl CheckedAccess {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(
        node: ProtocolNodeId,
        class: Option<AccessClass>,
        ordering: Option<AccessOrdering>,
    ) -> Self {
        Self {
            node,
            class,
            ordering,
        }
    }
    /// Attempt control identity.
    pub const fn node(self) -> ProtocolNodeId {
        self.node
    }
    /// Access class when statically known.
    pub const fn class(self) -> Option<AccessClass> {
        self.class
    }
    /// Memory ordering when specified.
    pub const fn ordering(self) -> Option<AccessOrdering> {
        self.ordering
    }
}

/// A parallel's source memory-model premise.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedParallelMemory {
    node: ProtocolNodeId,
    memory: filament_semantic_value::memory::MemoryModelName,
}
impl CheckedParallelMemory {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(
        node: ProtocolNodeId,
        memory: filament_semantic_value::memory::MemoryModelName,
    ) -> Self {
        Self { node, memory }
    }
    /// Parallel control identity.
    pub const fn node(self) -> ProtocolNodeId {
        self.node
    }
    /// Declared memory model.
    pub const fn memory(self) -> filament_semantic_value::memory::MemoryModelName {
        self.memory
    }
}

/// The memory-related premises of a checked protocol.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CheckedMemory {
    parallels: Vec<CheckedParallelMemory>,
    accesses: Vec<CheckedAccess>,
}
impl CheckedMemory {
    #[cfg(feature = "construct")]
    pub(crate) fn new(parallels: Vec<CheckedParallelMemory>, accesses: Vec<CheckedAccess>) -> Self {
        Self {
            parallels,
            accesses,
        }
    }
    /// Parallel memory premises.
    pub fn parallels(&self) -> &[CheckedParallelMemory] {
        &self.parallels
    }
    /// Attempt access premises.
    pub fn accesses(&self) -> &[CheckedAccess] {
        &self.accesses
    }
}

/// Checked protocol fairness target.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedProtocolTarget {
    Root,
    AttemptNode {
        node: ProtocolNodeId,
    },
    Branch {
        parallel: ProtocolNodeId,
        branch: String,
    },
    CompensationTemplate {
        index: usize,
    },
}

/// A checked fairness obligation attached to a protocol target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedProtocolFairness {
    target: CheckedProtocolTarget,
    protocol: String,
    kind: FairnessKind,
    granularity: FairnessGranularity,
}
impl CheckedProtocolFairness {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        protocol: String,
        target: CheckedProtocolTarget,
        kind: FairnessKind,
        granularity: FairnessGranularity,
    ) -> Self {
        Self {
            target,
            protocol,
            kind,
            granularity,
        }
    }
    /// Target of the fairness obligation.
    pub fn target(&self) -> &CheckedProtocolTarget {
        &self.target
    }
    /// Whether this is weak fairness.
    pub fn protocol(&self) -> &str {
        &self.protocol
    }
    /// Fairness strength.
    pub const fn kind(&self) -> FairnessKind {
        self.kind
    }
    /// Fairness granularity.
    pub const fn granularity(&self) -> FairnessGranularity {
        self.granularity
    }
    /// Whether fairness is weak.
    pub const fn is_weak(&self) -> bool {
        matches!(self.kind, FairnessKind::Weak)
    }
}
