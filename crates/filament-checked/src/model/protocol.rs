// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free protocol projections read by evaluators (FR-400).

use super::operation::ClauseOperation;
use crate::node::CheckedBody;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, NodeKey};
use filament_semantic_value::fairness::{FairnessGranularity, FairnessKind};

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
