// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free evaluator projection of checked timed models (FR-400).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{EffectiveId, NodeKey, Rational, ValueType};
use filament_semantic_value::node_table::{
    standalone, DebugTable, DebugWith, NodeKeyDebug, NodeList,
};

use crate::key::DeclarationKey;
use crate::model::operation::ClauseOperation;
use crate::model::task::ClockOp;
use crate::model::temporal::TimeSourceKind;
use crate::node::{CheckedBody, CheckedNode};
use ix_trace_rs::implements;

mod owned;

/// Stable index of a clock in a checked timed model.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ClockId(usize);
impl ClockId {
    /// The clock at `index`. An id names a position and admits nothing.
    pub const fn from_index(index: usize) -> Self {
        Self(index)
    }
    /// The position in the model's ordered clock table.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A checked clock collection's evaluator-visible shape.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ClockCollectionShape {
    ordered: bool,
    unique: bool,
    min: u64,
    max: Option<u64>,
    map: bool,
}
impl ClockCollectionShape {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(
        ordered: bool,
        unique: bool,
        min: u64,
        max: Option<u64>,
        map: bool,
    ) -> Self {
        Self {
            ordered,
            unique,
            min,
            max,
            map,
        }
    }
    /// Whether collection positions have stable order.
    pub const fn ordered(self) -> bool {
        self.ordered
    }
    /// Whether equal elements are deduplicated.
    pub const fn unique(self) -> bool {
        self.unique
    }
    /// Minimum admitted collection length.
    pub const fn min(self) -> u64 {
        self.min
    }
    /// Maximum admitted collection length, if bounded.
    pub const fn max(self) -> Option<u64> {
        self.max
    }
    /// Whether a slot is selected by a map key.
    pub const fn is_map(self) -> bool {
        self.map
    }
}

/// One step from an object to a clock place.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ClockPlaceStep {
    /// A record field by its checked name.
    Field(String),
    /// A union payload guarded by the named case.
    Union(String),
    /// A collection element slot.
    Slot(ClockCollectionShape),
}

/// A checked clock place, with only runtime identity and shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedClockField {
    owner: EffectiveId,
    field: DeclarationKey,
    path: Vec<ClockPlaceStep>,
    name: String,
    presence_bit: bool,
}
impl CheckedClockField {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        owner: EffectiveId,
        field: DeclarationKey,
        path: Vec<ClockPlaceStep>,
        name: String,
        presence_bit: bool,
    ) -> Self {
        Self {
            owner,
            field,
            path,
            name,
            presence_bit,
        }
    }
    /// Effective object type that owns this clock place.
    pub fn owner(&self) -> &EffectiveId {
        &self.owner
    }
    /// Declared field under which the clock place occurs.
    pub fn field(&self) -> &DeclarationKey {
        &self.field
    }
    /// Checked path from the object to the clock place.
    pub fn path(&self) -> &[ClockPlaceStep] {
        &self.path
    }
    /// Evaluator-facing clock place name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether the place's presence is represented by a state bit.
    pub const fn presence_bit(&self) -> bool {
        self.presence_bit
    }
    /// Collection shapes on the path, outermost first.
    pub fn slots(&self) -> impl Iterator<Item = &ClockCollectionShape> {
        self.path.iter().filter_map(|step| match step {
            ClockPlaceStep::Slot(shape) => Some(shape),
            _ => None,
        })
    }
    /// Static place count per object, or `None` when unbounded or overflowing.
    pub fn bound(&self) -> Option<u64> {
        self.path.iter().try_fold(1_u64, |count, step| match step {
            ClockPlaceStep::Field(_) | ClockPlaceStep::Union(_) => Some(count),
            ClockPlaceStep::Slot(shape) => count.checked_mul(shape.max?),
        })
    }
}

/// Slot referenced by a quantified clock read.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ClockSlotRef {
    /// A particular held slot index.
    Held(u64),
    /// The template slot quantified over all held elements.
    Family,
}

/// Binding from a clock collection slot to a checked predicate parameter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClockElementBinding {
    name: String,
    path: Vec<String>,
    slot: ClockSlotRef,
}
impl ClockElementBinding {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: String, path: Vec<String>, slot: ClockSlotRef) -> Self {
        Self { name, path, slot }
    }
    /// Predicate parameter bound to the collection element.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Collection path from the predicate receiver.
    pub fn path(&self) -> &[String] {
        &self.path
    }
    /// Held or quantified slot selected by this binding.
    pub const fn slot(&self) -> ClockSlotRef {
        self.slot
    }
}

/// One checked clock constraint, detached from its source site.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedClockConstraint {
    clock: ClockId,
    via: Vec<ClockPlaceStep>,
    slots: Vec<ClockSlotRef>,
    binding: Option<ClockElementBinding>,
    op: ClockOp,
    bound: Rational,
    parameter: Option<usize>,
}
impl CheckedClockConstraint {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        clock: ClockId,
        via: Vec<ClockPlaceStep>,
        slots: Vec<ClockSlotRef>,
        binding: Option<ClockElementBinding>,
        op: ClockOp,
        bound: Rational,
        parameter: Option<usize>,
    ) -> Self {
        Self {
            clock,
            via,
            slots,
            binding,
            op,
            bound,
            parameter,
        }
    }
    /// Identity of the constrained clock place.
    pub const fn clock(&self) -> ClockId {
        self.clock
    }
    /// Reference path from the receiver to the clock owner.
    pub fn via(&self) -> &[ClockPlaceStep] {
        &self.via
    }
    /// Slot selectors for collection steps on the place path.
    pub fn slots(&self) -> &[ClockSlotRef] {
        &self.slots
    }
    /// Quantified element binding, when the constraint reads one.
    pub fn binding(&self) -> Option<&ClockElementBinding> {
        self.binding.as_ref()
    }
    /// Checked comparison operator.
    #[implements("FR-400-AC-47")]
    pub const fn op(&self) -> ClockOp {
        self.op
    }
    /// Exact clock bound.
    pub fn bound(&self) -> &Rational {
        &self.bound
    }
    /// Clock parameter position read by this constraint, if any.
    pub const fn parameter(&self) -> Option<usize> {
        self.parameter
    }
}

/// Checked predicate data attached to timed guards or invariants.
#[derive(Debug)]
pub struct CheckedTimedPredicate {
    parameters: Vec<(String, ValueType)>,
    body: Option<CheckedBody>,
    package: Option<super::state_graph::PackagePredicate>,
    reads_self: bool,
    slots: usize,
}
impl CheckedTimedPredicate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        parameters: Vec<(String, ValueType)>,
        body: Option<CheckedBody>,
        package: Option<super::state_graph::PackagePredicate>,
        reads_self: bool,
        slots: usize,
    ) -> Self {
        Self {
            parameters,
            body,
            package,
            reads_self,
            slots,
        }
    }
    /// Checked predicate parameters in evaluation-slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Whether the predicate reads its receiver slot.
    pub const fn reads_self(&self) -> bool {
        self.reads_self
    }
    /// Number of checked evaluation slots.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Source-checked body, if this predicate came from source.
    pub fn body(&self) -> Option<&CheckedBody> {
        self.body.as_ref()
    }
    /// Admitted package predicate and its slot bindings, if package-backed.
    pub fn package_expression(&self) -> Option<&super::state_graph::PackagePredicate> {
        self.package.as_ref()
    }
}

impl super::state_graph::StatePredicate for CheckedTimedPredicate {
    #[implements("FR-400-AC-43")]
    fn body(&self) -> Option<CheckedNode<'_>> {
        self.body.as_ref().map(CheckedBody::root)
    }
    #[implements("FR-400-AC-43")]
    fn package_expression(&self) -> Option<&super::state_graph::PackagePredicate> {
        self.package.as_ref()
    }
    #[implements("FR-400-AC-43")]
    fn slots(&self) -> usize {
        self.slots
    }
}

/// One convex guard alternative. It nests through its families to any depth.
pub struct CheckedClockGuardPart {
    data: Option<CheckedTimedPredicate>,
    presences: Vec<(ClockId, bool)>,
    element_presences: Vec<(ClockId, ClockElementBinding, bool)>,
    elements: Vec<ClockElementBinding>,
    binders: Vec<ClockElementBinding>,
    empty_collection_branch: bool,
    clocks: Vec<CheckedClockConstraint>,
    families: Vec<CheckedClockFamily>,
}
impl CheckedClockGuardPart {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        data: Option<CheckedTimedPredicate>,
        presences: Vec<(ClockId, bool)>,
        element_presences: Vec<(ClockId, ClockElementBinding, bool)>,
        elements: Vec<ClockElementBinding>,
        binders: Vec<ClockElementBinding>,
        empty_collection_branch: bool,
        clocks: Vec<CheckedClockConstraint>,
        families: Vec<CheckedClockFamily>,
    ) -> Self {
        Self {
            data,
            presences,
            element_presences,
            elements,
            binders,
            empty_collection_branch,
            clocks,
            families,
        }
    }
    /// Data predicate for this guard part, if present.
    pub fn data(&self) -> Option<&CheckedTimedPredicate> {
        self.data.as_ref()
    }
    /// Required receiver clock-place presences and their values.
    pub fn presences(&self) -> &[(ClockId, bool)] {
        &self.presences
    }
    /// Required element presences with their collection bindings.
    pub fn element_presences(&self) -> &[(ClockId, ClockElementBinding, bool)] {
        &self.element_presences
    }
    /// Collection elements read by the predicate, in parameter order.
    pub fn elements(&self) -> &[ClockElementBinding] {
        &self.elements
    }
    /// Quantified clock-slot binders in checked order.
    pub fn binders(&self) -> &[ClockElementBinding] {
        &self.binders
    }
    /// Whether this part is enabled by an empty universal collection.
    pub const fn empty_collection_branch(&self) -> bool {
        self.empty_collection_branch
    }
    /// Clock constraints in producer order.
    pub fn clocks(&self) -> &[CheckedClockConstraint] {
        &self.clocks
    }
    /// Quantified families conjoined by this part.
    pub fn families(&self) -> &[CheckedClockFamily] {
        &self.families
    }
}

/// A quantified family over all held elements of a clock collection.
pub struct CheckedClockFamily {
    path: Vec<String>,
    each: bool,
    parts: Vec<CheckedClockGuardPart>,
}
impl CheckedClockFamily {
    #[cfg(feature = "construct")]
    pub(crate) fn new(path: Vec<String>, each: bool, parts: Vec<CheckedClockGuardPart>) -> Self {
        Self { path, each, parts }
    }
    /// Collection path ranged over by the quantifier.
    pub fn path(&self) -> &[String] {
        &self.path
    }
    /// Whether every held element must enable one body part.
    pub const fn each(&self) -> bool {
        self.each
    }
    /// Body template parts evaluated at each selected slot.
    pub fn parts(&self) -> &[CheckedClockGuardPart] {
        &self.parts
    }
}

/// Operation clock-parameter range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedClockParameterRange {
    operation: ClauseOperation,
    position: usize,
    range: Vec<ClockId>,
    receiver_only: Vec<ClockId>,
}
impl CheckedClockParameterRange {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        operation: ClauseOperation,
        position: usize,
        range: Vec<ClockId>,
        receiver_only: Vec<ClockId>,
    ) -> Self {
        Self {
            operation,
            position,
            range,
            receiver_only,
        }
    }
    /// Operation whose clock parameter this range describes.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    /// Parameter position in the operation signature.
    pub const fn position(&self) -> usize {
        self.position
    }
    /// Clock identities that may bind to the parameter.
    pub fn range(&self) -> &[ClockId] {
        &self.range
    }
    /// Range members available only through the operation receiver.
    pub fn receiver_only(&self) -> &[ClockId] {
        &self.receiver_only
    }
}

/// One checked operation guard.
#[derive(Debug)]
pub struct CheckedClockGuard {
    clause: String,
    operation: ClauseOperation,
    parts: Vec<CheckedClockGuardPart>,
}
impl CheckedClockGuard {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        clause: String,
        operation: ClauseOperation,
        parts: Vec<CheckedClockGuardPart>,
    ) -> Self {
        Self {
            clause,
            operation,
            parts,
        }
    }
    /// Checked precondition name.
    pub fn clause(&self) -> &str {
        &self.clause
    }
    /// Operation guarded by this precondition.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    /// Convex alternatives in checked order.
    pub fn parts(&self) -> &[CheckedClockGuardPart] {
        &self.parts
    }
}

/// A selected element in a checked reset.
#[derive(Debug)]
pub struct CheckedClockSelection {
    path: Vec<String>,
    name: String,
    binder: String,
    predicate: Option<CheckedTimedPredicate>,
    presence_condition: bool,
}
impl CheckedClockSelection {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        path: Vec<String>,
        name: String,
        binder: String,
        predicate: Option<CheckedTimedPredicate>,
        presence_condition: bool,
    ) -> Self {
        Self {
            path,
            name,
            binder,
            predicate,
            presence_condition,
        }
    }
    /// Collection path whose elements the reset selects.
    pub fn path(&self) -> &[String] {
        &self.path
    }
    /// Predicate parameter bound to a selected element.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Source-level binder name retained as evaluator data.
    pub fn binder(&self) -> &str {
        &self.binder
    }
    /// Checked selection predicate, if one is required.
    pub fn predicate(&self) -> Option<&CheckedTimedPredicate> {
        self.predicate.as_ref()
    }
    /// Whether selection depends only on the element's presence bit.
    pub const fn presence_condition(&self) -> bool {
        self.presence_condition
    }
}

/// One checked clock reset.
#[derive(Debug)]
pub struct CheckedClockReset {
    clock: ClockId,
    value: Rational,
    selection: Option<CheckedClockSelection>,
    parameter: Option<usize>,
    slots: Vec<u64>,
}
impl CheckedClockReset {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        clock: ClockId,
        value: Rational,
        selection: Option<CheckedClockSelection>,
        parameter: Option<usize>,
        slots: Vec<u64>,
    ) -> Self {
        Self {
            clock,
            value,
            selection,
            parameter,
            slots,
        }
    }
    /// Clock identity reset by this record.
    pub const fn clock(&self) -> ClockId {
        self.clock
    }
    /// Exact value written to the clock.
    pub fn value(&self) -> &Rational {
        &self.value
    }
    /// Element selection for a collection reset, if present.
    pub fn selection(&self) -> Option<&CheckedClockSelection> {
        self.selection.as_ref()
    }
    /// Operation clock parameter written by this reset, if any.
    pub const fn parameter(&self) -> Option<usize> {
        self.parameter
    }
    /// Literal collection slots selected by this reset.
    pub fn slots(&self) -> &[u64] {
        &self.slots
    }
}

/// A source-free written clock collection expression, nested to any depth.
#[derive(Eq)]
pub enum CheckedClockWritten {
    /// Carry a field value, with its pre-state flag.
    Field {
        /// Name of the carried collection field.
        field: String,
        /// Whether the source reads the pre-state.
        pre: bool,
    },
    /// Carry the currently bound collection element.
    Element(String),
    /// Construct fresh values with these exact clock constants.
    Fresh(Vec<(ClockId, Rational)>),
    /// Write literal occurrences in their checked order.
    Literal {
        /// Collection kind of the literal.
        kind: filament_exact::CollectionKind,
        /// Literal members in source order.
        occurrences: Vec<CheckedClockWritten>,
    },
    /// Filter the source collection while preserving occurrence origins.
    Filter(Box<CheckedClockWritten>),
    /// Flatten nested collection occurrences.
    Flatten(Box<CheckedClockWritten>),
    /// Convert source occurrences to the target collection kind.
    Convert(Box<CheckedClockWritten>),
    /// Map each source occurrence to a carried or fresh value.
    Map {
        /// Source occurrences.
        source: Box<CheckedClockWritten>,
        /// Written value for each source occurrence.
        body: Box<CheckedClockWritten>,
    },
}
/// One checked update to a clock collection field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedClockCollectionWrite {
    field: String,
    written: CheckedClockWritten,
}
impl CheckedClockCollectionWrite {
    #[cfg(feature = "construct")]
    pub(crate) fn new(field: String, written: CheckedClockWritten) -> Self {
        Self { field, written }
    }
    /// Receiver collection field being updated.
    pub fn field(&self) -> &str {
        &self.field
    }
    /// Source-free expression describing the write.
    pub fn written(&self) -> &CheckedClockWritten {
        &self.written
    }
}

/// A checked operation's reset table.
#[derive(Debug)]
pub struct CheckedClockResets {
    clause: String,
    operation: ClauseOperation,
    resets: Vec<CheckedClockReset>,
    writes: Vec<CheckedClockCollectionWrite>,
    drops: Vec<ClockId>,
    requires: Vec<(ClockId, bool)>,
}
impl CheckedClockResets {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        clause: String,
        operation: ClauseOperation,
        resets: Vec<CheckedClockReset>,
        writes: Vec<CheckedClockCollectionWrite>,
        drops: Vec<ClockId>,
        requires: Vec<(ClockId, bool)>,
    ) -> Self {
        Self {
            clause,
            operation,
            resets,
            writes,
            drops,
            requires,
        }
    }
    /// Checked postcondition name.
    pub fn clause(&self) -> &str {
        &self.clause
    }
    /// Operation whose postcondition this table describes.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    /// Clock resets in producer order.
    pub fn resets(&self) -> &[CheckedClockReset] {
        &self.resets
    }
    /// Collection writes in producer order.
    pub fn writes(&self) -> &[CheckedClockCollectionWrite] {
        &self.writes
    }
    /// Optional clock places cleared by the postcondition.
    pub fn drops(&self) -> &[ClockId] {
        &self.drops
    }
    /// Required clock-place presences in the post-state.
    pub fn requires(&self) -> &[(ClockId, bool)] {
        &self.requires
    }
}

/// A checked invariant alternative.
#[derive(Debug)]
pub struct CheckedClockAlternative {
    presences: Vec<(ClockId, bool)>,
    predicate: CheckedTimedPredicate,
}
impl CheckedClockAlternative {
    #[cfg(feature = "construct")]
    pub(crate) fn new(presences: Vec<(ClockId, bool)>, predicate: CheckedTimedPredicate) -> Self {
        Self {
            presences,
            predicate,
        }
    }
    /// Receiver clock-place presences required by this alternative.
    pub fn presences(&self) -> &[(ClockId, bool)] {
        &self.presences
    }
    /// Checked predicate evaluated for this alternative.
    pub fn predicate(&self) -> &CheckedTimedPredicate {
        &self.predicate
    }
}

/// One checked time invariant.
#[derive(Debug)]
pub struct CheckedTimeInvariant {
    name: String,
    context: EffectiveId,
    alternatives: Vec<CheckedClockAlternative>,
    bounds: Vec<CheckedClockConstraint>,
    binders: Vec<ClockElementBinding>,
    from_bound: bool,
}
impl CheckedTimeInvariant {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        context: EffectiveId,
        alternatives: Vec<CheckedClockAlternative>,
        bounds: Vec<CheckedClockConstraint>,
        binders: Vec<ClockElementBinding>,
        from_bound: bool,
    ) -> Self {
        Self {
            name,
            context,
            alternatives,
            bounds,
            binders,
            from_bound,
        }
    }
    /// Invariant name, or its checked generic package label.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Object type over which the invariant is evaluated.
    pub fn context(&self) -> &EffectiveId {
        &self.context
    }
    /// Predicate alternatives, in producer order.
    pub fn alternatives(&self) -> &[CheckedClockAlternative] {
        &self.alternatives
    }
    /// Clock upper bounds in producer order.
    pub fn bounds(&self) -> &[CheckedClockConstraint] {
        &self.bounds
    }
    /// Quantified collection bindings used by the bounds.
    pub fn binders(&self) -> &[ClockElementBinding] {
        &self.binders
    }
    /// Whether this invariant came from a type-level maximum bound.
    pub const fn from_bound(&self) -> bool {
        self.from_bound
    }
}

/// A checked urgent condition or operation.
#[derive(Debug)]
pub enum CheckedUrgency {
    /// Urgency while a checked predicate holds for an object.
    When {
        /// Declared urgency name.
        name: String,
        /// Effective object type whose instances are checked.
        context: EffectiveId,
        /// Predicate alternatives in producer order.
        alternatives: Vec<CheckedClockAlternative>,
    },
    /// Urgency while the named operation is enabled.
    Operation {
        /// Declared urgency name.
        name: String,
        /// Resolved operation declaration identity.
        operation: DeclarationKey,
        /// Declared operation name.
        operation_name: String,
    },
}

/// A source-free model identity used by the evaluator's time-source match.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedTimeSourceRef {
    model: String,
    model_node: NodeKey,
    source: TimeSourceKind,
    tick_operation_key: Option<DeclarationKey>,
    tick_operation_anchor: Option<NodeKey>,
    unit: String,
    unit_node: NodeKey,
    time_dimension: NodeKey,
}

impl DebugWith for CheckedTimeSourceRef {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            model,
            model_node,
            source,
            tick_operation_key,
            tick_operation_anchor,
            unit,
            unit_node,
            time_dimension,
        } = self;
        f.debug_struct("CheckedTimeSourceRef")
            .field("model", model)
            .field("model_node", &NodeKeyDebug(model_node, table))
            .field("tick_operation_key", tick_operation_key)
            .field("source", source)
            .field(
                "tick_operation_anchor",
                &tick_operation_anchor
                    .as_ref()
                    .map(|key| NodeKeyDebug(key, table)),
            )
            .field("unit", unit)
            .field("unit_node", &NodeKeyDebug(unit_node, table))
            .field("time_dimension", &NodeKeyDebug(time_dimension, table))
            .finish()
    }
}

impl fmt::Debug for CheckedTimeSourceRef {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedTimeSourceRef {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        model: String,
        model_node: NodeKey,
        source: TimeSourceKind,
        tick_operation_key: Option<DeclarationKey>,
        tick_operation_anchor: Option<NodeKey>,
        unit: String,
        unit_node: NodeKey,
        time_dimension: NodeKey,
    ) -> Self {
        Self {
            model,
            model_node,
            source,
            tick_operation_key,
            tick_operation_anchor,
            unit,
            unit_node,
            time_dimension,
        }
    }
    /// The model the time declaration belongs to.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// The model node of the timed state object.
    pub fn model_node(&self) -> &NodeKey {
        &self.model_node
    }
    /// The kind of the time source.
    #[implements("FR-400-AC-53")]
    pub fn source(&self) -> &TimeSourceKind {
        &self.source
    }
    /// The declaration key of a tick source's operation.
    #[implements("FR-400-AC-53")]
    pub fn tick_operation_key(&self) -> Option<&DeclarationKey> {
        self.tick_operation_key.as_ref()
    }
    /// The checked operation anchor of a tick source's operation.
    pub fn tick_operation_anchor(&self) -> Option<&NodeKey> {
        self.tick_operation_anchor.as_ref()
    }
    /// The time unit, by its declared name.
    pub fn unit(&self) -> &str {
        &self.unit
    }
    /// The resolved unit node.
    pub fn unit_node(&self) -> &NodeKey {
        &self.unit_node
    }
    /// The nominal `Time` dimension node the unit selects.
    pub fn time_dimension(&self) -> &NodeKey {
        &self.time_dimension
    }
}

/// Source-free checked timed model used by the evaluator.
pub struct CheckedTimedModel {
    model: String,
    model_node: NodeKey,
    clocks: Vec<CheckedClockField>,
    clock_parameters: Vec<CheckedClockParameterRange>,
    dimensions: Vec<(EffectiveId, Option<u64>)>,
    guards: Vec<CheckedClockGuard>,
    resets: Vec<CheckedClockResets>,
    invariants: Vec<CheckedTimeInvariant>,
    urgency: Vec<CheckedUrgency>,
    place_nodes: Vec<NodeKey>,
}

impl DebugWith for CheckedTimedModel {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            model,
            model_node,
            clocks,
            clock_parameters,
            dimensions,
            guards,
            resets,
            invariants,
            urgency,
            place_nodes,
        } = self;
        f.debug_struct("CheckedTimedModel")
            .field("model", model)
            .field("model_node", &NodeKeyDebug(model_node, table))
            .field("clocks", clocks)
            .field("clock_parameters", clock_parameters)
            .field("dimensions", dimensions)
            .field("guards", guards)
            .field("resets", resets)
            .field("invariants", invariants)
            .field("urgency", urgency)
            .field("place_nodes", &NodeList(place_nodes.iter(), table))
            .finish()
    }
}

impl fmt::Debug for CheckedTimedModel {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}
impl CheckedTimedModel {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        model: String,
        model_node: NodeKey,
        clocks: Vec<CheckedClockField>,
        clock_parameters: Vec<CheckedClockParameterRange>,
        dimensions: Vec<(EffectiveId, Option<u64>)>,
        guards: Vec<CheckedClockGuard>,
        resets: Vec<CheckedClockResets>,
        invariants: Vec<CheckedTimeInvariant>,
        urgency: Vec<CheckedUrgency>,
        place_nodes: Vec<NodeKey>,
    ) -> Self {
        Self {
            model,
            model_node,
            clocks,
            clock_parameters,
            dimensions,
            guards,
            resets,
            invariants,
            urgency,
            place_nodes,
        }
    }
    /// Model alias or package identity.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// Checked identity of the model's state object.
    pub fn model_node(&self) -> &NodeKey {
        &self.model_node
    }
    /// Whether the source selects this model identity.
    pub fn is_timed_by(&self, source: &CheckedTimeSourceRef) -> bool {
        self.model == source.model && self.model_node == source.model_node
    }
    /// Clock places in canonical declaration-key order.
    pub fn clocks(&self) -> &[CheckedClockField] {
        &self.clocks
    }
    /// Clock place table paired with stable zero-based identities.
    pub fn clock_fields(&self) -> impl Iterator<Item = (ClockId, &CheckedClockField)> {
        self.clocks
            .iter()
            .enumerate()
            .map(|(i, field)| (ClockId::from_index(i), field))
    }
    /// Static clock dimension of an object type, if it is in the model.
    pub fn dimension(&self, owner: &EffectiveId) -> Option<u64> {
        self.dimensions
            .iter()
            .find(|(candidate, _)| candidate == owner)
            .and_then(|(_, dim)| *dim)
    }
    /// Clock place named by an ID in this model.
    pub fn clock(&self, id: ClockId) -> Option<&CheckedClockField> {
        self.clocks.get(id.index())
    }
    /// Clock-parameter ranges in checked operation order.
    pub fn clock_parameters(&self) -> &[CheckedClockParameterRange] {
        &self.clock_parameters
    }
    /// Operation guards in checked clause order.
    pub fn guards(&self) -> &[CheckedClockGuard] {
        &self.guards
    }
    /// Operation reset tables in checked clause order.
    pub fn resets(&self) -> &[CheckedClockResets] {
        &self.resets
    }
    /// Time invariants in checked declaration order.
    pub fn invariants(&self) -> &[CheckedTimeInvariant] {
        &self.invariants
    }
    /// Urgency declarations in checked declaration order.
    pub fn urgency(&self) -> &[CheckedUrgency] {
        &self.urgency
    }
    /// Checked clock-place node identities paired with clocks by position.
    pub fn place_nodes(&self) -> &[NodeKey] {
        &self.place_nodes
    }
}
