// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free evaluator projection of checked timed models (FR-400).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::{EffectiveId, NodeKey, Rational, ValueType};

use crate::key::DeclarationKey;
use crate::model::operation::ClauseOperation;
use crate::node::CheckedBody;

/// Stable index of a clock in a checked timed model.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ClockId(usize);
impl ClockId {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(index: usize) -> Self {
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
    pub const fn ordered(self) -> bool {
        self.ordered
    }
    pub const fn unique(self) -> bool {
        self.unique
    }
    pub const fn min(self) -> u64 {
        self.min
    }
    pub const fn max(self) -> Option<u64> {
        self.max
    }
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
    pub fn owner(&self) -> &EffectiveId {
        &self.owner
    }
    pub fn field(&self) -> &DeclarationKey {
        &self.field
    }
    pub fn path(&self) -> &[ClockPlaceStep] {
        &self.path
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub const fn presence_bit(&self) -> bool {
        self.presence_bit
    }
    pub fn slots(&self) -> impl Iterator<Item = &ClockCollectionShape> {
        self.path.iter().filter_map(|step| match step {
            ClockPlaceStep::Slot(shape) => Some(shape),
            _ => None,
        })
    }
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
    Held(u64),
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
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn path(&self) -> &[String] {
        &self.path
    }
    pub const fn slot(&self) -> ClockSlotRef {
        self.slot
    }
}

/// Comparison applied to a clock value.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ClockComparison {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
}
impl ClockComparison {
    /// Whether a clock value satisfies the checked comparison.
    pub fn holds(self, value: &Rational, bound: &Rational) -> bool {
        let order = value.cmp(bound);
        match self {
            Self::Less => order.is_lt(),
            Self::LessOrEqual => order.is_le(),
            Self::Equal => order.is_eq(),
            Self::GreaterOrEqual => order.is_ge(),
            Self::Greater => order.is_gt(),
        }
    }
}

/// One checked clock constraint, detached from its source site.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedClockConstraint {
    clock: ClockId,
    via: Vec<ClockPlaceStep>,
    slots: Vec<ClockSlotRef>,
    binding: Option<ClockElementBinding>,
    op: ClockComparison,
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
        op: ClockComparison,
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
    pub const fn clock(&self) -> ClockId {
        self.clock
    }
    pub fn via(&self) -> &[ClockPlaceStep] {
        &self.via
    }
    pub fn slots(&self) -> &[ClockSlotRef] {
        &self.slots
    }
    pub fn binding(&self) -> Option<&ClockElementBinding> {
        self.binding.as_ref()
    }
    pub const fn op(&self) -> ClockComparison {
        self.op
    }
    pub fn bound(&self) -> &Rational {
        &self.bound
    }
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
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    pub const fn reads_self(&self) -> bool {
        self.reads_self
    }
    pub const fn slots(&self) -> usize {
        self.slots
    }
    pub fn body(&self) -> Option<&CheckedBody> {
        self.body.as_ref()
    }
    pub fn package_expression(&self) -> Option<&super::state_graph::PackagePredicate> {
        self.package.as_ref()
    }
}

/// One convex guard alternative.
#[derive(Debug)]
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
    pub fn data(&self) -> Option<&CheckedTimedPredicate> {
        self.data.as_ref()
    }
    pub fn presences(&self) -> &[(ClockId, bool)] {
        &self.presences
    }
    pub fn element_presences(&self) -> &[(ClockId, ClockElementBinding, bool)] {
        &self.element_presences
    }
    pub fn elements(&self) -> &[ClockElementBinding] {
        &self.elements
    }
    pub fn binders(&self) -> &[ClockElementBinding] {
        &self.binders
    }
    pub const fn empty_collection_branch(&self) -> bool {
        self.empty_collection_branch
    }
    pub fn clocks(&self) -> &[CheckedClockConstraint] {
        &self.clocks
    }
    pub fn families(&self) -> &[CheckedClockFamily] {
        &self.families
    }
}

/// A quantified family over all held elements of a clock collection.
#[derive(Debug)]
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
    pub fn path(&self) -> &[String] {
        &self.path
    }
    pub const fn each(&self) -> bool {
        self.each
    }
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
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    pub const fn position(&self) -> usize {
        self.position
    }
    pub fn range(&self) -> &[ClockId] {
        &self.range
    }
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
    pub fn clause(&self) -> &str {
        &self.clause
    }
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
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
    pub fn path(&self) -> &[String] {
        &self.path
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn binder(&self) -> &str {
        &self.binder
    }
    pub fn predicate(&self) -> Option<&CheckedTimedPredicate> {
        self.predicate.as_ref()
    }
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
    pub const fn clock(&self) -> ClockId {
        self.clock
    }
    pub fn value(&self) -> &Rational {
        &self.value
    }
    pub fn selection(&self) -> Option<&CheckedClockSelection> {
        self.selection.as_ref()
    }
    pub const fn parameter(&self) -> Option<usize> {
        self.parameter
    }
    pub fn slots(&self) -> &[u64] {
        &self.slots
    }
}

/// A source-free written clock collection expression.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CheckedClockWritten {
    Field {
        field: String,
        pre: bool,
    },
    Element(String),
    Fresh(Vec<(ClockId, Rational)>),
    Literal {
        kind: filament_exact::CollectionKind,
        occurrences: Vec<CheckedClockWritten>,
    },
    Filter(Box<CheckedClockWritten>),
    Flatten(Box<CheckedClockWritten>),
    Convert(Box<CheckedClockWritten>),
    Map {
        source: Box<CheckedClockWritten>,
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
    pub fn field(&self) -> &str {
        &self.field
    }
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
    pub fn clause(&self) -> &str {
        &self.clause
    }
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }
    pub fn resets(&self) -> &[CheckedClockReset] {
        &self.resets
    }
    pub fn writes(&self) -> &[CheckedClockCollectionWrite] {
        &self.writes
    }
    pub fn drops(&self) -> &[ClockId] {
        &self.drops
    }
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
    pub fn presences(&self) -> &[(ClockId, bool)] {
        &self.presences
    }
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
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn context(&self) -> &EffectiveId {
        &self.context
    }
    pub fn alternatives(&self) -> &[CheckedClockAlternative] {
        &self.alternatives
    }
    pub fn bounds(&self) -> &[CheckedClockConstraint] {
        &self.bounds
    }
    pub fn binders(&self) -> &[ClockElementBinding] {
        &self.binders
    }
    pub const fn from_bound(&self) -> bool {
        self.from_bound
    }
}

/// A checked urgent condition or operation.
#[derive(Debug)]
pub enum CheckedUrgency {
    /// Urgency while a checked predicate holds for an object.
    When {
        name: String,
        context: EffectiveId,
        alternatives: Vec<CheckedClockAlternative>,
    },
    /// Urgency while the named operation is enabled.
    Operation {
        name: String,
        operation: DeclarationKey,
        operation_name: String,
    },
}

/// A source-free model identity used by the evaluator's time-source match.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedTimeSourceRef {
    model: String,
    model_node: NodeKey,
}
impl CheckedTimeSourceRef {
    #[cfg(feature = "construct")]
    pub(crate) fn new(model: String, model_node: NodeKey) -> Self {
        Self { model, model_node }
    }
}

/// Source-free checked timed model used by the evaluator.
#[derive(Debug)]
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
impl CheckedTimedModel {
    #[cfg(feature = "construct")]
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
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn model_node(&self) -> &NodeKey {
        &self.model_node
    }
    pub fn is_timed_by(&self, source: &CheckedTimeSourceRef) -> bool {
        self.model == source.model && self.model_node == source.model_node
    }
    pub fn clocks(&self) -> &[CheckedClockField] {
        &self.clocks
    }
    pub fn clock_fields(&self) -> impl Iterator<Item = (ClockId, &CheckedClockField)> {
        self.clocks
            .iter()
            .enumerate()
            .map(|(i, field)| (ClockId::new(i), field))
    }
    pub fn dimension(&self, owner: &EffectiveId) -> Option<u64> {
        self.dimensions
            .iter()
            .find(|(candidate, _)| candidate == owner)
            .and_then(|(_, dim)| *dim)
    }
    pub fn clock(&self, id: ClockId) -> Option<&CheckedClockField> {
        self.clocks.get(id.index())
    }
    pub fn clock_parameters(&self) -> &[CheckedClockParameterRange] {
        &self.clock_parameters
    }
    pub fn guards(&self) -> &[CheckedClockGuard] {
        &self.guards
    }
    pub fn resets(&self) -> &[CheckedClockResets] {
        &self.resets
    }
    pub fn invariants(&self) -> &[CheckedTimeInvariant] {
        &self.invariants
    }
    pub fn urgency(&self) -> &[CheckedUrgency] {
        &self.urgency
    }
    pub fn place_nodes(&self) -> &[NodeKey] {
        &self.place_nodes
    }
}
