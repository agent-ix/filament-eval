// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free protocol projections read by evaluators (FR-400).

use super::operation::ClauseOperation;
use super::population::PopulationDomain;
use crate::node::CheckedBody;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{EffectiveId, NodeKey, ValueType};
use filament_semantic_value::fairness::{FairnessGranularity, FairnessKind};
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::node_table::{
    standalone, DebugTable, DebugWith, NodeKeyDebug, NodeList, With,
};
use filament_semantic_value::protocol::{AccessOrdering, ProtocolNodeKind};
use ix_trace_rs::implements;

/// Identity of one control node in a checked protocol tree.
#[derive(Clone, Copy, Debug, Eq)]
#[cfg_attr(
    not(all(test, feature = "construct", feature = "std")),
    derive(Hash, Ord, PartialEq, PartialOrd)
)]
pub struct ProtocolNodeId(usize);

#[cfg(all(test, feature = "construct", feature = "std"))]
impl PartialEq for ProtocolNodeId {
    fn eq(&self, other: &Self) -> bool {
        control_lookup_tests::record_comparison();
        self.0 == other.0
    }
}

#[cfg(all(test, feature = "construct", feature = "std"))]
impl Ord for ProtocolNodeId {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        control_lookup_tests::record_comparison();
        self.0.cmp(&other.0)
    }
}

#[cfg(all(test, feature = "construct", feature = "std"))]
impl PartialOrd for ProtocolNodeId {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(all(test, feature = "construct", feature = "std"))]
impl core::hash::Hash for ProtocolNodeId {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        core::hash::Hash::hash(&self.0, state);
    }
}

/// One source-free protocol binder identity used for evaluator slot supply.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedProtocolBinderKey {
    name: String,
    level: usize,
    introducing: Option<ProtocolNodeId>,
    node: NodeKey,
    semantic_type: NodeKey,
}

impl DebugWith for CheckedProtocolBinderKey {
    #[implements("FR-400-AC-57", "FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            name,
            level,
            introducing,
            node,
            semantic_type,
        } = self;
        f.debug_struct("CheckedProtocolBinderKey")
            .field("name", name)
            .field("level", level)
            .field("introducing", introducing)
            .field("node", &NodeKeyDebug(node, table))
            .field("semantic_type", &NodeKeyDebug(semantic_type, table))
            .finish()
    }
}

impl fmt::Debug for CheckedProtocolBinderKey {
    #[implements("FR-400-AC-57", "FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedProtocolBinderKey {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        level: usize,
        introducing: Option<ProtocolNodeId>,
        node: NodeKey,
        semantic_type: NodeKey,
    ) -> Self {
        Self {
            name,
            level,
            introducing,
            node,
            semantic_type,
        }
    }

    /// Authored binder name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// FR-464 binder level.
    pub const fn level(&self) -> usize {
        self.level
    }

    /// Static protocol declaration that introduced this binder.
    pub const fn introducing(&self) -> Option<ProtocolNodeId> {
        self.introducing
    }

    /// Value or parameter node identity.
    pub fn node(&self) -> &NodeKey {
        &self.node
    }

    /// Checked semantic type node identity.
    pub fn semantic_type(&self) -> &NodeKey {
        &self.semantic_type
    }
}

/// Parameter identities of one checked protocol expression.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedProtocolExpressionBindings {
    location: ExpressionLocation,
    binders: Vec<CheckedProtocolBinderKey>,
}

impl DebugWith for CheckedProtocolExpressionBindings {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self { location, binders } = self;
        f.debug_struct("CheckedProtocolExpressionBindings")
            .field("location", location)
            .field("binders", &With(binders, table))
            .finish()
    }
}

impl fmt::Debug for CheckedProtocolExpressionBindings {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedProtocolExpressionBindings {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        location: ExpressionLocation,
        binders: Vec<CheckedProtocolBinderKey>,
    ) -> Self {
        Self { location, binders }
    }

    /// The checked body's root source location.
    pub fn location(&self) -> &ExpressionLocation {
        &self.location
    }

    /// Its parameter identities in local-slot order.
    pub fn binders(&self) -> &[CheckedProtocolBinderKey] {
        &self.binders
    }
}

/// The node identities of one emitted protocol, read to connect them to its
/// checked bodies (FR-390).
#[derive(Clone, Default, Eq, PartialEq)]
pub struct CheckedProtocolNodeKeys {
    clause: Option<NodeKey>,
    nodes: BTreeMap<ProtocolNodeId, NodeKey>,
    channels: BTreeMap<String, NodeKey>,
    roles: BTreeMap<String, NodeKey>,
    compensations: BTreeMap<usize, NodeKey>,
    terminal: Option<NodeKey>,
    binders: Vec<CheckedProtocolBinderKey>,
    expressions: Vec<CheckedProtocolExpressionBindings>,
}

impl DebugWith for CheckedProtocolNodeKeys {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            clause,
            nodes,
            channels,
            roles,
            compensations,
            terminal,
            binders,
            expressions,
        } = self;
        f.debug_struct("CheckedProtocolNodeKeys")
            .field(
                "clause",
                &clause.as_ref().map(|key| NodeKeyDebug(key, table)),
            )
            .field(
                "nodes",
                &nodes
                    .iter()
                    .map(|(at, key)| (at, NodeKeyDebug(key, table)))
                    .collect::<Vec<_>>(),
            )
            .field(
                "channels",
                &channels
                    .iter()
                    .map(|(at, key)| (at, NodeKeyDebug(key, table)))
                    .collect::<Vec<_>>(),
            )
            .field(
                "roles",
                &roles
                    .iter()
                    .map(|(at, key)| (at, NodeKeyDebug(key, table)))
                    .collect::<Vec<_>>(),
            )
            .field(
                "compensations",
                &compensations
                    .iter()
                    .map(|(at, key)| (at, NodeKeyDebug(key, table)))
                    .collect::<Vec<_>>(),
            )
            .field(
                "terminal",
                &terminal.as_ref().map(|key| NodeKeyDebug(key, table)),
            )
            .field("binders", &With(binders, table))
            .field("expressions", &With(expressions, table))
            .finish()
    }
}

impl fmt::Debug for CheckedProtocolNodeKeys {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedProtocolNodeKeys {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        clause: Option<NodeKey>,
        nodes: BTreeMap<ProtocolNodeId, NodeKey>,
        channels: BTreeMap<String, NodeKey>,
        roles: BTreeMap<String, NodeKey>,
        compensations: BTreeMap<usize, NodeKey>,
        terminal: Option<NodeKey>,
        binders: Vec<CheckedProtocolBinderKey>,
        expressions: Vec<CheckedProtocolExpressionBindings>,
    ) -> Self {
        Self {
            clause,
            nodes,
            channels,
            roles,
            compensations,
            terminal,
            binders,
            expressions,
        }
    }

    /// Emitted protocol-clause identity, when present.
    pub fn clause(&self) -> Option<&NodeKey> {
        self.clause.as_ref()
    }

    /// Run-tree and finish nodes by declaration identity.
    #[implements("FR-400-AC-32")]
    pub fn nodes(&self) -> &BTreeMap<ProtocolNodeId, NodeKey> {
        &self.nodes
    }

    /// Channel nodes by declared channel name.
    #[implements("FR-400-AC-32")]
    pub fn channels(&self) -> &BTreeMap<String, NodeKey> {
        &self.channels
    }

    /// Role nodes by declared role name.
    #[implements("FR-400-AC-32")]
    pub fn roles(&self) -> &BTreeMap<String, NodeKey> {
        &self.roles
    }

    /// Emitted compensation nodes keyed by checked template index.
    pub fn compensations(&self) -> &BTreeMap<usize, NodeKey> {
        &self.compensations
    }

    /// The terminal obligation node, when the protocol declares one.
    #[implements("FR-400-AC-32")]
    pub fn terminal(&self) -> Option<&NodeKey> {
        self.terminal.as_ref()
    }

    /// Protocol binders in checker-supplied order.
    pub fn binders(&self) -> &[CheckedProtocolBinderKey] {
        &self.binders
    }

    /// Parameter identities of each checked protocol expression.
    #[implements("FR-400-AC-32")]
    pub fn expressions(&self) -> &[CheckedProtocolExpressionBindings] {
        &self.expressions
    }
}
impl ProtocolNodeId {
    /// The node at `index`. An id names a position and admits nothing.
    pub const fn new(index: usize) -> Self {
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
#[derive(Clone, Eq, PartialEq)]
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

impl DebugWith for CheckedJoinPolicy {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        match self {
            Self::All => f.write_str("All"),
            Self::Any => f.write_str("Any"),
            Self::Quorum(count) => f.debug_tuple("Quorum").field(count).finish(),
            Self::Predicate { function } => f
                .debug_struct("Predicate")
                .field("function", &NodeKeyDebug(function, table))
                .finish(),
        }
    }
}

impl fmt::Debug for CheckedJoinPolicy {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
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

/// Evaluator-readable FIFO ordering premise for a protocol channel.
#[derive(Debug)]
#[allow(missing_docs)]
pub struct CheckedFifoOrdering {
    binder: String,
    value_type: ValueType,
    key: CheckedBody,
    slots: usize,
}
impl CheckedFifoOrdering {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        binder: String,
        value_type: ValueType,
        key: CheckedBody,
        slots: usize,
    ) -> Self {
        Self {
            binder,
            value_type,
            key,
            slots,
        }
    }
    /// FIFO binder name.
    pub fn binder(&self) -> &str {
        &self.binder
    }
    /// FIFO binder value type.
    pub const fn value_type(&self) -> &ValueType {
        &self.value_type
    }
    /// Checked key expression.
    pub const fn key(&self) -> &CheckedBody {
        &self.key
    }
    /// Checked key slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }
}

/// Evaluator-readable ordering premise for a protocol channel.
#[derive(Debug)]
#[allow(missing_docs)]
pub enum CheckedOrdering {
    /// Messages have no declared ordering guarantee.
    Unordered,
    /// FIFO ordering by a checked key expression.
    Fifo(Box<CheckedFifoOrdering>),
}

/// One source-free checked protocol channel.
#[derive(Debug)]
pub struct CheckedChannel {
    name: String,
    from: String,
    to: String,
    carries: ValueType,
    connection: Option<crate::key::DeclarationKey>,
    ordering: CheckedOrdering,
    delivery: filament_semantic_value::protocol::ChannelDelivery,
    capacity: filament_semantic_value::protocol::ChannelCapacity,
    overflow: filament_semantic_value::protocol::ChannelOverflow,
}
impl CheckedChannel {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        name: String,
        from: String,
        to: String,
        carries: ValueType,
        connection: Option<crate::key::DeclarationKey>,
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
            connection,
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
    /// Systems connection declaration when the channel traverses a `via` member.
    pub fn connection(&self) -> Option<&crate::key::DeclarationKey> {
        self.connection.as_ref()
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
#[derive(Debug)]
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

/// Checked guard body of a control node.
#[derive(Debug)]
pub struct CheckedNodeBody {
    node: ProtocolNodeId,
    body: CheckedBody,
    slot_names: Vec<String>,
}
impl CheckedNodeBody {
    #[cfg(feature = "construct")]
    pub(crate) fn new(node: ProtocolNodeId, body: CheckedBody, slot_names: Vec<String>) -> Self {
        Self {
            node,
            body,
            slot_names,
        }
    }
    /// Owning control node.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Checked Boolean body.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }
    /// Names corresponding to body slots.
    pub fn slot_names(&self) -> &[String] {
        &self.slot_names
    }
}

/// One case of a checked choice control.
#[derive(Debug)]
pub struct CheckedCase {
    name: String,
    guard: CheckedBody,
}
impl CheckedCase {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: String, guard: CheckedBody) -> Self {
        Self { name, guard }
    }
    /// Case label.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Checked case guard.
    pub fn guard(&self) -> &CheckedBody {
        &self.guard
    }
}

/// Checked `choice` owner, visibility facts, and cases.
#[derive(Debug)]
pub struct CheckedChoice {
    node: ProtocolNodeId,
    owner: usize,
    visible: Vec<CheckedBody>,
    cases: Vec<CheckedCase>,
}
impl CheckedChoice {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        node: ProtocolNodeId,
        owner: usize,
        visible: Vec<CheckedBody>,
        cases: Vec<CheckedCase>,
    ) -> Self {
        Self {
            node,
            owner,
            visible,
            cases,
        }
    }
    /// Choice control identity.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Owning role index.
    pub const fn owner(&self) -> usize {
        self.owner
    }
    /// Checked visible facts.
    pub fn visible(&self) -> &[CheckedBody] {
        &self.visible
    }
    /// Cases in source order.
    pub fn cases(&self) -> &[CheckedCase] {
        &self.cases
    }
}

/// Checked repeat control and its evaluator-readable proof/guard values.
#[derive(Debug)]
pub struct CheckedRepeat {
    node: ProtocolNodeId,
    owner: usize,
    visible: Vec<CheckedBody>,
    maximum: Option<u64>,
    post_test: bool,
    decision_readable: BTreeSet<usize>,
    decisions_read_body: bool,
    loop_proof: Option<CheckedLoopProof>,
    guard: CheckedBody,
}
impl CheckedRepeat {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        node: ProtocolNodeId,
        owner: usize,
        visible: Vec<CheckedBody>,
        maximum: Option<u64>,
        post_test: bool,
        decision_readable: BTreeSet<usize>,
        decisions_read_body: bool,
        loop_proof: Option<CheckedLoopProof>,
        guard: CheckedBody,
    ) -> Self {
        Self {
            node,
            owner,
            visible,
            maximum,
            post_test,
            decision_readable,
            decisions_read_body,
            loop_proof,
            guard,
        }
    }
    /// Repeat control identity.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Owning role index.
    pub const fn owner(&self) -> usize {
        self.owner
    }
    /// Checked visible facts.
    pub fn visible(&self) -> &[CheckedBody] {
        &self.visible
    }
    /// Iteration maximum.
    pub const fn maximum(&self) -> Option<u64> {
        self.maximum
    }
    /// Whether the guard runs after the first body iteration.
    pub const fn post_test(&self) -> bool {
        self.post_test
    }
    /// Binder slots readable by the repeat decision.
    pub fn decision_readable(&self) -> &BTreeSet<usize> {
        &self.decision_readable
    }
    /// Whether visible/proof expressions read a body binder.
    pub const fn decisions_read_body(&self) -> bool {
        self.decisions_read_body
    }
    /// Checked invariant and ranking proof.
    pub fn loop_proof(&self) -> Option<&CheckedLoopProof> {
        self.loop_proof.as_ref()
    }
    /// Checked while guard.
    pub fn guard(&self) -> &CheckedBody {
        &self.guard
    }
}

/// Evaluator-readable scope data for protocol control slots.
#[derive(Debug, Default)]
pub struct CheckedSlots {
    bodies: Vec<CheckedNodeBody>,
    choices: Vec<CheckedChoice>,
    repeats: Vec<CheckedRepeat>,
    replicated_roles: Vec<CheckedReplicatedRole>,
    related: Vec<CheckedRelated>,
    scopes: CheckedSlotScopes,
}
impl CheckedSlots {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        bodies: Vec<CheckedNodeBody>,
        choices: Vec<CheckedChoice>,
        repeats: Vec<CheckedRepeat>,
        replicated_roles: Vec<CheckedReplicatedRole>,
        related: Vec<CheckedRelated>,
        scopes: CheckedSlotScopes,
    ) -> Self {
        Self {
            bodies,
            choices,
            repeats,
            replicated_roles,
            related,
            scopes,
        }
    }
    /// Guard and event bodies in declaration order.
    pub fn bodies(&self) -> &[CheckedNodeBody] {
        &self.bodies
    }
    /// Choice controls in declaration order.
    pub fn choices(&self) -> &[CheckedChoice] {
        &self.choices
    }
    /// Repeat controls in declaration order.
    pub fn repeats(&self) -> &[CheckedRepeat] {
        &self.repeats
    }
    /// Replicated roles in declaration order.
    pub fn replicated_roles(&self) -> &[CheckedReplicatedRole] {
        &self.replicated_roles
    }
    /// Relationship uses in node and source order.
    pub fn related(&self) -> &[CheckedRelated] {
        &self.related
    }
    /// Binder scopes and readers.
    pub fn scopes(&self) -> &CheckedSlotScopes {
        &self.scopes
    }
}

/// Binder readable by checked protocol slot expressions.
#[derive(Debug, Eq, PartialEq)]
pub struct CheckedSlotBinder {
    name: String,
    value_type: ValueType,
    node: Option<ProtocolNodeId>,
    ranged: bool,
}
impl CheckedSlotBinder {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        value_type: ValueType,
        node: Option<ProtocolNodeId>,
        ranged: bool,
    ) -> Self {
        Self {
            name,
            value_type,
            node,
            ranged,
        }
    }
    /// Binder name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Binder type.
    pub fn value_type(&self) -> &ValueType {
        &self.value_type
    }
    /// Declaring protocol node, when node-local.
    pub const fn node(&self) -> Option<ProtocolNodeId> {
        self.node
    }
    /// Whether the binder ranges over record values.
    pub const fn ranged(&self) -> bool {
        self.ranged
    }
}

/// Evaluator-readable slot scope projection for a protocol.
#[derive(Debug, Default, PartialEq)]
pub struct CheckedSlotScopes {
    binders: Vec<CheckedSlotBinder>,
    readers: Vec<(String, Vec<ProtocolNodeId>)>,
    entries: BTreeMap<ProtocolNodeId, BTreeSet<usize>>,
    root_out: BTreeSet<usize>,
}

/// Lifetime for one checked replicated role.
#[derive(Debug)]
#[allow(missing_docs)]
pub enum CheckedLifetime {
    Workflow,
    Scope(Option<ProtocolNodeId>),
    Until {
        predicate: CheckedBody,
        slot_names: Vec<String>,
    },
}

/// Replicated role population and lifetime projection.
#[derive(Debug)]
pub struct CheckedReplicatedRole {
    role: usize,
    population: crate::key::DeclarationKey,
    max: u64,
    lifetime: CheckedLifetime,
}
impl CheckedReplicatedRole {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        role: usize,
        population: crate::key::DeclarationKey,
        max: u64,
        lifetime: CheckedLifetime,
    ) -> Self {
        Self {
            role,
            population,
            max,
            lifetime,
        }
    }
    /// Index of the static role declaration.
    pub const fn role(&self) -> usize {
        self.role
    }
    /// Population declaration identity.
    pub fn population(&self) -> &crate::key::DeclarationKey {
        &self.population
    }
    /// Maximum live instances.
    pub const fn max(&self) -> u64 {
        self.max
    }
    /// Instance lifetime.
    pub fn lifetime(&self) -> &CheckedLifetime {
        &self.lifetime
    }
}

/// Checked relation use by one protocol event.
#[derive(Debug)]
pub struct CheckedRelated {
    node: ProtocolNodeId,
    relationship: usize,
    ends: [CheckedBody; 2],
    canonical_index: Option<usize>,
}
impl CheckedRelated {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        node: ProtocolNodeId,
        relationship: usize,
        ends: [CheckedBody; 2],
        canonical_index: Option<usize>,
    ) -> Self {
        Self {
            node,
            relationship,
            ends,
            canonical_index,
        }
    }
    /// Event node identity.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Checked relationship member index.
    pub const fn relationship(&self) -> usize {
        self.relationship
    }
    /// Checked end expressions.
    pub const fn ends(&self) -> &[CheckedBody; 2] {
        &self.ends
    }
    /// Canonical emitted record index.
    pub const fn canonical_index(&self) -> Option<usize> {
        self.canonical_index
    }
}
impl CheckedSlotScopes {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        binders: Vec<CheckedSlotBinder>,
        readers: Vec<(String, Vec<ProtocolNodeId>)>,
        entries: BTreeMap<ProtocolNodeId, BTreeSet<usize>>,
        root_out: BTreeSet<usize>,
    ) -> Self {
        Self {
            binders,
            readers,
            entries,
            root_out,
        }
    }
    /// Protocol slot binders in local-slot order.
    pub fn binders(&self) -> &[CheckedSlotBinder] {
        &self.binders
    }
    /// Nodes reading each binder, in declaration order.
    pub fn readers(&self) -> &[(String, Vec<ProtocolNodeId>)] {
        &self.readers
    }
    /// Binder indices readable at each control's entry.
    pub fn entries(&self) -> &BTreeMap<ProtocolNodeId, BTreeSet<usize>> {
        &self.entries
    }
    /// Binder indices readable after the run root.
    pub fn root_out(&self) -> &BTreeSet<usize> {
        &self.root_out
    }
}

/// A checked relationship member, without its source span.
#[derive(Debug, PartialEq)]
pub struct CheckedRelationship {
    name: String,
    key: crate::key::DeclarationKey,
    ends: [ValueType; 2],
    connection: Option<CheckedConnection>,
}
impl CheckedRelationship {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        key: crate::key::DeclarationKey,
        ends: [ValueType; 2],
        connection: Option<CheckedConnection>,
    ) -> Self {
        Self {
            name,
            key,
            ends,
            connection,
        }
    }
    /// Protocol-local name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Resolved model declaration key.
    pub fn key(&self) -> &crate::key::DeclarationKey {
        &self.key
    }
    /// Relationship end types in source order.
    pub const fn ends(&self) -> &[ValueType; 2] {
        &self.ends
    }
    /// Admitted systems connection facts, when the relationship is a Connection.
    pub fn connection(&self) -> Option<&CheckedConnection> {
        self.connection.as_ref()
    }
}

/// Source-free systems connection facts for a checked relationship.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedConnection {
    ports: [crate::key::DeclarationKey; 2],
    direction: ConnectionDirection,
    model_selection: String,
    interfaces: [EffectiveId; 2],
}
impl CheckedConnection {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        ports: [crate::key::DeclarationKey; 2],
        direction: ConnectionDirection,
        model_selection: String,
        interfaces: [EffectiveId; 2],
    ) -> Self {
        Self {
            ports,
            direction,
            model_selection,
            interfaces,
        }
    }
    /// Source and target Port declaration identities.
    pub const fn ports(&self) -> &[crate::key::DeclarationKey; 2] {
        &self.ports
    }
    /// Declared connection direction.
    pub const fn direction(&self) -> ConnectionDirection {
        self.direction
    }
    /// Selected model alias.
    pub fn model_selection(&self) -> &str {
        &self.model_selection
    }
    /// Port interface types in source and target order.
    pub const fn interfaces(&self) -> &[EffectiveId; 2] {
        &self.interfaces
    }
}

/// Direction of an admitted systems connection relationship.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum ConnectionDirection {
    SourceToTarget,
    TargetToSource,
    Bidirectional,
    Undirected,
}

/// Checked requirement reference to a temporal clause.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedRequirement {
    temporal: usize,
}
impl CheckedRequirement {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(temporal: usize) -> Self {
        Self { temporal }
    }
    /// Index among the unit's temporal clauses.
    pub const fn temporal(&self) -> usize {
        self.temporal
    }
}

/// Node and owning role identity for a protocol control.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedOwner {
    node: ProtocolNodeId,
    role: usize,
}
impl CheckedOwner {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(node: ProtocolNodeId, role: usize) -> Self {
        Self { node, role }
    }
    /// Owned control node.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Owning role index.
    pub const fn role(&self) -> usize {
        self.role
    }
}

/// Channel selected by a checked send or receive node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedVia {
    node: ProtocolNodeId,
    channel: String,
}
impl CheckedVia {
    #[cfg(feature = "construct")]
    pub(crate) fn new(node: ProtocolNodeId, channel: String) -> Self {
        Self { node, channel }
    }
    /// Send or receive node.
    pub const fn node(&self) -> ProtocolNodeId {
        self.node
    }
    /// Channel name.
    pub fn channel(&self) -> &str {
        &self.channel
    }
}

/// Shared operation anchor and frame identities for compensation.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedOperationNodes {
    anchor: NodeKey,
    frame: NodeKey,
}

impl DebugWith for CheckedOperationNodes {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self { anchor, frame } = self;
        f.debug_struct("CheckedOperationNodes")
            .field("anchor", &NodeKeyDebug(anchor, table))
            .field("frame", &NodeKeyDebug(frame, table))
            .finish()
    }
}

impl fmt::Debug for CheckedOperationNodes {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedOperationNodes {
    #[cfg(feature = "construct")]
    pub(crate) fn new(anchor: NodeKey, frame: NodeKey) -> Self {
        Self { anchor, frame }
    }
    /// Operation anchor node.
    pub fn anchor(&self) -> &NodeKey {
        &self.anchor
    }
    /// Operation frame node.
    pub fn frame(&self) -> &NodeKey {
        &self.frame
    }
}

/// The identity and routing information of one checked attempt.
#[derive(Eq, PartialEq)]
pub struct CheckedAttempt {
    declaration: usize,
    operation: ClauseOperation,
    receiver: EffectiveId,
    anchor: NodeKey,
    frame: NodeKey,
    contracts: Vec<NodeKey>,
}

impl DebugWith for CheckedAttempt {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            declaration,
            operation,
            receiver,
            anchor,
            frame,
            contracts,
        } = self;
        f.debug_struct("CheckedAttempt")
            .field("declaration", declaration)
            .field("operation", operation)
            .field("receiver", receiver)
            .field("anchor", &NodeKeyDebug(anchor, table))
            .field("frame", &NodeKeyDebug(frame, table))
            .field("contracts", &NodeList(contracts.iter(), table))
            .finish()
    }
}

impl fmt::Debug for CheckedAttempt {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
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
#[derive(Debug, Eq, PartialEq)]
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
    kind: ProtocolNodeKind,
    name: String,
    path: Vec<String>,
    children: Vec<ProtocolNodeId>,
    observe_only: bool,
}
impl CheckedControl {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        node: ProtocolNodeId,
        kind: ProtocolNodeKind,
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
    #[implements("FR-400-AC-33")]
    pub const fn kind(&self) -> ProtocolNodeKind {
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
    #[implements("FR-400-AC-34")]
    pub const fn step(&self) -> ControlStep {
        match self.kind {
            ProtocolNodeKind::Sequence => ControlStep::Sequence,
            ProtocolNodeKind::Branch => ControlStep::Branch,
            ProtocolNodeKind::Parallel => ControlStep::Parallel,
            ProtocolNodeKind::Attempt => ControlStep::Attempt,
            ProtocolNodeKind::Choice => ControlStep::Choice,
            ProtocolNodeKind::Case => ControlStep::Case,
            ProtocolNodeKind::Repeat => ControlStep::Repeat,
            ProtocolNodeKind::Await => ControlStep::Await,
            ProtocolNodeKind::Check => ControlStep::Check,
            ProtocolNodeKind::Send => ControlStep::Send,
            ProtocolNodeKind::Receive => ControlStep::Receive,
            ProtocolNodeKind::Effect | ProtocolNodeKind::Event | ProtocolNodeKind::Commit => {
                ControlStep::Event
            }
            ProtocolNodeKind::Fence => ControlStep::Fence,
            ProtocolNodeKind::Finish => ControlStep::Finish,
            ProtocolNodeKind::CompensateTemplate => ControlStep::CompensationTemplate,
        }
    }
}

/// The evaluator-readable control tree in preorder.
#[derive(Clone, Default, Eq)]
pub struct CheckedControlTree {
    controls: Vec<CheckedControl>,
    /// Original positions sorted by stable ID, keeping the first duplicate.
    index: Vec<usize>,
}

impl PartialEq for CheckedControlTree {
    #[implements("FR-019-AC-1")]
    fn eq(&self, other: &Self) -> bool {
        self.controls == other.controls
    }
}

impl fmt::Debug for CheckedControlTree {
    #[implements("FR-019-AC-1")]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckedControlTree")
            .field("controls", &self.controls)
            .finish()
    }
}

impl CheckedControlTree {
    #[cfg(feature = "construct")]
    #[implements("FR-019-AC-1", "FR-019-AC-2")]
    pub(crate) fn new(controls: Vec<CheckedControl>) -> Self {
        let mut index: Vec<usize> = (0..controls.len()).collect();
        index.sort_unstable_by_key(|&position| (controls[position].node, position));
        index.dedup_by_key(|position| controls[*position].node);
        Self { controls, index }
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
    #[implements("FR-019-AC-1", "FR-019-AC-2")]
    pub fn control(&self, id: ProtocolNodeId) -> Option<&CheckedControl> {
        let at = self
            .index
            .binary_search_by(|&position| self.controls[position].node.cmp(&id))
            .ok()?;
        self.controls.get(self.index[at])
    }
}

#[cfg(all(test, feature = "construct"))]
mod control_lookup_tests;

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
#[derive()]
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
    obligations: CheckedObligations,
    slots: CheckedSlots,
    compensation_operations: Vec<CheckedOperationNodes>,
    requirements: Vec<CheckedRequirement>,
    relationships: Vec<CheckedRelationship>,
    finish: Option<(ProtocolNodeId, String)>,
    vias: Vec<CheckedVia>,
    owners: Vec<CheckedOwner>,
    node: Option<NodeKey>,
}

impl DebugWith for CheckedProtocol {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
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
            obligations,
            slots,
            compensation_operations,
            requirements,
            relationships,
            finish,
            vias,
            owners,
            node,
        } = self;
        f.debug_struct("CheckedProtocol")
            .field("name", name)
            .field("resolved_anchors", resolved_anchors)
            .field("attempts", &With(attempts, table))
            .field("recommendations", recommendations)
            .field("obligations", obligations)
            .field("channels", channels)
            .field("controls", controls)
            .field("edges", edges)
            .field("slots", slots)
            .field(
                "compensation_operations",
                &With(compensation_operations, table),
            )
            .field("awaits", awaits)
            .field("requirements", requirements)
            .field("relationships", relationships)
            .field("memory", memory)
            .field("roles", roles)
            .field("parallels", parallels)
            .field("node", &node.as_ref().map(|key| NodeKeyDebug(key, table)))
            .field("finish", finish)
            .field("vias", vias)
            .field("owners", owners)
            .field("terminal", terminal)
            .field("scheduling", scheduling)
            .finish()
    }
}

impl fmt::Debug for CheckedProtocol {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedProtocol {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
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
        obligations: CheckedObligations,
        slots: CheckedSlots,
        compensation_operations: Vec<CheckedOperationNodes>,
        requirements: Vec<CheckedRequirement>,
        relationships: Vec<CheckedRelationship>,
        finish: Option<(ProtocolNodeId, String)>,
        vias: Vec<CheckedVia>,
        owners: Vec<CheckedOwner>,
        node: Option<NodeKey>,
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
            obligations,
            slots,
            compensation_operations,
            requirements,
            relationships,
            finish,
            vias,
            owners,
            node,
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
    /// Protocol activation, captures and compensation templates.
    pub fn obligations(&self) -> &CheckedObligations {
        &self.obligations
    }
    /// Checked binder scopes and readers.
    pub fn slots(&self) -> &CheckedSlots {
        &self.slots
    }
    /// Compensation operation identities, aligned with compensation templates.
    pub fn compensation_operations(&self) -> &[CheckedOperationNodes] {
        &self.compensation_operations
    }
    /// Temporal clause requirements in source order.
    pub fn requirements(&self) -> &[CheckedRequirement] {
        &self.requirements
    }
    /// Relationship members in source order.
    pub fn relationships(&self) -> &[CheckedRelationship] {
        &self.relationships
    }
    /// Finish node and name.
    pub fn finish(&self) -> Option<(ProtocolNodeId, &str)> {
        self.finish
            .as_ref()
            .map(|(node, name)| (*node, name.as_str()))
    }
    /// Channel use by send and receive nodes.
    pub fn vias(&self) -> &[CheckedVia] {
        &self.vias
    }
    /// Owner role for each control node.
    pub fn owners(&self) -> &[CheckedOwner] {
        &self.owners
    }
    /// Protocol clause identity, when it emitted a node.
    pub fn node(&self) -> Option<&NodeKey> {
        self.node.as_ref()
    }
}

/// Capture execution stage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CaptureStage {
    Protocol,
    Registration,
    Activation,
}

/// Owner of a captured value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CaptureOwner {
    Protocol,
    Compensation(usize),
}

/// One source-free protocol capture initializer.
#[derive(Debug)]
pub struct CheckedCapture {
    name: String,
    declared_type: ValueType,
    stage: CaptureStage,
    initializer: CheckedBody,
    slot_names: Vec<String>,
    owner: CaptureOwner,
}
impl CheckedCapture {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        declared_type: ValueType,
        stage: CaptureStage,
        initializer: CheckedBody,
        slot_names: Vec<String>,
        owner: CaptureOwner,
    ) -> Self {
        Self {
            name,
            declared_type,
            stage,
            initializer,
            slot_names,
            owner,
        }
    }
    /// Capture name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Declared type.
    pub fn declared_type(&self) -> &ValueType {
        &self.declared_type
    }
    /// Evaluation stage.
    pub const fn stage(&self) -> CaptureStage {
        self.stage
    }
    /// Checked initializer expression.
    pub fn initializer(&self) -> &CheckedBody {
        &self.initializer
    }
    /// Slot names in index order.
    pub fn slot_names(&self) -> &[String] {
        &self.slot_names
    }
    /// Capture owner.
    pub const fn owner(&self) -> CaptureOwner {
        self.owner
    }
}

/// Checked protocol activation expression and binders.
#[derive(Debug, Default)]
#[allow(missing_docs)]
pub enum CheckedActivation {
    #[default]
    Origin,
    OnEach {
        binder: String,
        record_type: Box<ValueType>,
        guard: Option<CheckedBody>,
        guard_slot_names: Vec<String>,
    },
}

/// A binder paired with its admitted type.
#[derive(Debug, Eq, PartialEq)]
pub struct CheckedBinder {
    name: String,
    value_type: ValueType,
}
impl CheckedBinder {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: String, value_type: ValueType) -> Self {
        Self { name, value_type }
    }
    /// Binder name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Admitted value type.
    pub fn value_type(&self) -> &ValueType {
        &self.value_type
    }
}

/// Checked retry binders and relation.
#[derive(Debug)]
pub struct CheckedRetry {
    earlier: CheckedBinder,
    later: CheckedBinder,
    relation: CheckedBody,
    slot_names: Vec<String>,
}
impl CheckedRetry {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        earlier: CheckedBinder,
        later: CheckedBinder,
        relation: CheckedBody,
        slot_names: Vec<String>,
    ) -> Self {
        Self {
            earlier,
            later,
            relation,
            slot_names,
        }
    }
    /// Earlier-attempt binder.
    pub fn earlier(&self) -> &CheckedBinder {
        &self.earlier
    }
    /// Later-attempt binder.
    pub fn later(&self) -> &CheckedBinder {
        &self.later
    }
    /// Retry relation body.
    pub fn relation(&self) -> &CheckedBody {
        &self.relation
    }
    /// Relation slot names.
    pub fn slot_names(&self) -> &[String] {
        &self.slot_names
    }
}

/// Checked recovery binder and predicate.
#[derive(Debug)]
pub struct CheckedRecovery {
    binder: CheckedBinder,
    predicate: CheckedBody,
    slot_names: Vec<String>,
}
impl CheckedRecovery {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        binder: CheckedBinder,
        predicate: CheckedBody,
        slot_names: Vec<String>,
    ) -> Self {
        Self {
            binder,
            predicate,
            slot_names,
        }
    }
    /// Recovery binder.
    pub fn binder(&self) -> &CheckedBinder {
        &self.binder
    }
    /// Recovery predicate.
    pub fn predicate(&self) -> &CheckedBody {
        &self.predicate
    }
    /// Predicate slot names.
    pub fn slot_names(&self) -> &[String] {
        &self.slot_names
    }
}

/// Commit boundary of one compensation template.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum CheckedCommit {
    Never,
    Node(ProtocolNodeId),
}

/// Source-free compensation template values read by protocol evaluation.
#[derive(Debug)]
pub struct CheckedCompensation {
    name: String,
    clock: String,
    temporal_profile: Option<super::temporal::TemporalProfile>,
    effect: ProtocolNodeId,
    role: usize,
    operation: ClauseOperation,
    frame_population: Option<PopulationDomain>,
    forward: CheckedBinder,
    registration_captures: Vec<usize>,
    trigger: CheckedBinder,
    guard: CheckedBody,
    guard_slot_names: Vec<String>,
    activation_captures: Vec<usize>,
    within: CheckedDeadline,
    maximum_attempts: u64,
    attempt_type: ValueType,
    retry: CheckedRetry,
    commit: CheckedCommit,
    recover: CheckedRecovery,
}
impl CheckedCompensation {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        name: String,
        clock: String,
        temporal_profile: Option<super::temporal::TemporalProfile>,
        effect: ProtocolNodeId,
        role: usize,
        operation: ClauseOperation,
        frame_population: Option<PopulationDomain>,
        forward: CheckedBinder,
        registration_captures: Vec<usize>,
        trigger: CheckedBinder,
        guard: CheckedBody,
        guard_slot_names: Vec<String>,
        activation_captures: Vec<usize>,
        within: CheckedDeadline,
        maximum_attempts: u64,
        attempt_type: ValueType,
        retry: CheckedRetry,
        commit: CheckedCommit,
        recover: CheckedRecovery,
    ) -> Self {
        Self {
            name,
            clock,
            temporal_profile,
            effect,
            role,
            operation,
            frame_population,
            forward,
            registration_captures,
            trigger,
            guard,
            guard_slot_names,
            activation_captures,
            within,
            maximum_attempts,
            attempt_type,
            retry,
            commit,
            recover,
        }
    }
    /// Template name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Clock role.
    pub fn clock(&self) -> &str {
        &self.clock
    }
    /// Selected temporal profile.
    pub const fn temporal_profile(&self) -> Option<super::temporal::TemporalProfile> {
        self.temporal_profile
    }
    /// Registered effect node.
    pub const fn effect(&self) -> ProtocolNodeId {
        self.effect
    }
    /// Owning role index.
    pub const fn role(&self) -> usize {
        self.role
    }
    /// Resolved operation.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    /// Operation frame population.
    pub fn frame_population(&self) -> Option<&PopulationDomain> {
        self.frame_population.as_ref()
    }
    /// Forward binder.
    pub fn forward(&self) -> &CheckedBinder {
        &self.forward
    }
    /// Registration capture indices.
    pub fn registration_captures(&self) -> &[usize] {
        &self.registration_captures
    }
    /// Trigger binder.
    pub fn trigger(&self) -> &CheckedBinder {
        &self.trigger
    }
    /// Activation guard.
    pub fn guard(&self) -> &CheckedBody {
        &self.guard
    }
    /// Guard slot names.
    pub fn guard_slot_names(&self) -> &[String] {
        &self.guard_slot_names
    }
    /// Activation capture indices.
    pub fn activation_captures(&self) -> &[usize] {
        &self.activation_captures
    }
    /// Retry/compensation deadline.
    pub const fn within(&self) -> CheckedDeadline {
        self.within
    }
    /// Maximum attempt count.
    pub const fn maximum_attempts(&self) -> u64 {
        self.maximum_attempts
    }
    /// Attempt type.
    pub fn attempt_type(&self) -> &ValueType {
        &self.attempt_type
    }
    /// Retry relation.
    pub fn retry(&self) -> &CheckedRetry {
        &self.retry
    }
    /// Commit boundary.
    pub const fn commit(&self) -> CheckedCommit {
        self.commit
    }
    /// Recovery predicate.
    pub fn recover(&self) -> &CheckedRecovery {
        &self.recover
    }
}

/// Evaluator-readable obligations belonging to a checked protocol.
#[derive(Debug, Default)]
pub struct CheckedObligations {
    activation: CheckedActivation,
    captures: Vec<CheckedCapture>,
    compensations: Vec<CheckedCompensation>,
}
impl CheckedObligations {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        activation: CheckedActivation,
        captures: Vec<CheckedCapture>,
        compensations: Vec<CheckedCompensation>,
    ) -> Self {
        Self {
            activation,
            captures,
            compensations,
        }
    }
    /// Protocol activation.
    pub fn activation(&self) -> &CheckedActivation {
        &self.activation
    }
    /// Captures in stage and source order.
    pub fn captures(&self) -> &[CheckedCapture] {
        &self.captures
    }
    /// Compensation templates in declaration order.
    pub fn compensations(&self) -> &[CheckedCompensation] {
        &self.compensations
    }
}

/// A checked join and its outstanding-branch rule.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedParallel {
    node: ProtocolNodeId,
    policy: CheckedJoinPolicy,
    joined: Vec<String>,
    outstanding: Option<CheckedOutstanding>,
}

impl DebugWith for CheckedParallel {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            node,
            policy,
            joined,
            outstanding,
        } = self;
        f.debug_struct("CheckedParallel")
            .field("node", node)
            .field("policy", &With(policy, table))
            .field("joined", joined)
            .field("outstanding", outstanding)
            .finish()
    }
}

impl fmt::Debug for CheckedParallel {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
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
#[derive(Debug, Default)]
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

/// A checked fence control and its memory ordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedFence {
    node: ProtocolNodeId,
    ordering: AccessOrdering,
}
impl CheckedFence {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(node: ProtocolNodeId, ordering: AccessOrdering) -> Self {
        Self { node, ordering }
    }
    /// Fence control identity.
    pub const fn node(self) -> ProtocolNodeId {
        self.node
    }
    /// Fence ordering.
    pub const fn ordering(self) -> AccessOrdering {
        self.ordering
    }
}

/// The memory-related premises of a checked protocol.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CheckedMemory {
    parallels: Vec<CheckedParallelMemory>,
    fences: Vec<CheckedFence>,
    accesses: Vec<CheckedAccess>,
}
impl CheckedMemory {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        parallels: Vec<CheckedParallelMemory>,
        fences: Vec<CheckedFence>,
        accesses: Vec<CheckedAccess>,
    ) -> Self {
        Self {
            parallels,
            fences,
            accesses,
        }
    }
    /// Parallel memory premises.
    pub fn parallels(&self) -> &[CheckedParallelMemory] {
        &self.parallels
    }
    /// Fence ordering premises.
    pub fn fences(&self) -> &[CheckedFence] {
        &self.fences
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
    /// Copy this obligation, its protocol and branch names held on the
    /// caller's lease.
    pub(crate) fn copy_in(
        &self,
        held: &mut crate::held::Held<'_>,
    ) -> Result<Self, filament_exact::Stop> {
        let target = match &self.target {
            CheckedProtocolTarget::Branch { parallel, branch } => CheckedProtocolTarget::Branch {
                parallel: *parallel,
                branch: held.text(branch)?,
            },
            other => other.clone(),
        };
        Ok(Self {
            target,
            protocol: held.text(&self.protocol)?,
            kind: self.kind,
            granularity: self.granularity,
        })
    }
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
