// SPDX-License-Identifier: AGPL-3.0-or-later
//! The canonical operation vocabulary for checked expression nodes (FR-400).
//!
//! These are plain descriptors. Possessing one does not admit a checked term.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use filament_exact::{
    ArithmeticOperator, Bounds, CollectionType, DecimalType, EffectiveId, FieldValue,
    IntegerInterval, MapType, NodeKey, OrderingOperator, RationalDomain, RoundingMode, Stop,
    StorageBudget, Value, ValueType,
};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::declaration::{
    CheckedEquality, EqualityOperand, EqualityOperator, FieldRef,
};
use filament_semantic_value::location::ExpressionLocation;
use ix_trace_rs::implements;

use crate::integer_division::AdmittedIntegerDivision;
use crate::key::DeclarationKey;
use crate::model::protocol::ProtocolNodeId;

mod children;
mod collection_loss;
mod copy;
mod text_conversion;
pub use children::{CheckedChildren, NodeChildIds};
pub use collection_loss::{CollectionLoss, CollectionProperty};
pub use text_conversion::{admitted_text_conversion_operation, text_conversion_operation};

/// Which identity of a protocol step a [`NodeKind::StepRead`] reads (FR-828).
///
/// Mirrors the contract IR's step identity field; this crate does not depend
/// on the IR.
///
/// It must stay in the same variant order as `filament-contract-ir`'s
/// `StepIdentityField`. A consumer converts between the two with an
/// exhaustive `match`, with no wildcard arm and no `as` cast, so a new IR
/// variant fails to compile.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum StepIdentityField {
    /// The message sent or received at the step.
    Message,
    /// The delivery of a message at a receive step.
    Delivery,
    /// The effect occurrence established at an effect step.
    Effect,
}

/// The member of a delivery identity a [`NodeKind::StepIdentityProject`]
/// reads (FR-828, `filament.op.step_identity.project`).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum StepIdentityMember {
    /// The delivery index, an `Integer`.
    Index,
    /// The message the delivery is of, a message identity.
    Message,
}

/// One typed step-identity read: what is read and the protocol node it reads.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct StepIdentityRead {
    /// Which identity is read.
    pub field: StepIdentityField,
    /// The protocol declaration index.
    pub protocol: usize,
    /// The protocol control node whose step is read.
    pub node: ProtocolNodeId,
}

/// A local slot of one function frame or expression.
pub type Slot = usize;

/// An arena index naming a node in its owning checked body.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct NodeId(usize);

impl NodeId {
    #[cfg(feature = "construct")]
    pub(crate) fn from_index(index: usize) -> Self {
        Self(index)
    }

    /// The position of this node in its body.
    pub fn index(self) -> usize {
        self.0
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "#{}", self.0)
    }
}

/// A record field identified by its declaring record and name.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RecordField {
    declaration: NodeKey,
    name: String,
}

impl RecordField {
    /// Identify `name` in `declaration`.
    pub fn new(declaration: NodeKey, name: impl Into<String>) -> Self {
        Self {
            declaration,
            name: name.into(),
        }
    }

    /// The declaring record.
    pub fn declaration(&self) -> NodeKey {
        self.declaration.clone()
    }

    /// The field name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A connective with a skippable right operand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Connective {
    /// Logical conjunction.
    And,
    /// Logical disjunction.
    Or,
    /// Logical implication.
    Implies,
}

/// Whether a connective node was written in the source or introduced by the
/// checker.
///
/// A consumer that records decisions only for connectives the author wrote
/// reads this instead of inferring origin from locations. The origin is part
/// of the node's equality: an authored and a synthesized connective with the
/// same operator and operands are different nodes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectiveOrigin {
    /// The connective appears in the authored source.
    Authored,
    /// The connective was synthesized by the checker, for example to compose
    /// a derived ordering.
    Synthesized,
}

/// Integer addition, subtraction or multiplication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arithmetic {
    /// Addition.
    Add,
    /// Subtraction.
    Subtract,
    /// Multiplication.
    Multiply,
}

/// An integer division operator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegerDivisionOperator {
    /// Quotient under the admitted law.
    Div,
    /// Remainder under the admitted law.
    Rem,
    /// Euclidean remainder independent of that law.
    Mod,
}

/// The value domain of an ordering comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrderedKind {
    /// Integer values.
    Integers,
    /// Rational values.
    Rationals,
    /// Decimal values.
    Decimals,
    /// IEEE values in the distinct IEEE total-order operation.
    Float,
    /// Ordered enum members.
    Enums,
    /// Profile-ordered text.
    Texts,
    /// Equal-unit quantities.
    Quantities,
}

/// The collection shape admitted by a checked indexing operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IndexedKind {
    /// Position-based sequence indexing.
    Sequence,
    /// Position-based ordered-set indexing.
    OrderedSet,
    /// Key-based map indexing.
    Map,
}

/// The near end of a relationship.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum EndSide {
    /// Source end.
    Source,
    /// Target end.
    Target,
}

/// An authored finite maximum of a population.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AuthoredBound {
    /// Inclusive maximum object count.
    pub maximum: u64,
    /// Label of the bound declaration.
    pub label: String,
    /// Bounded population identity.
    pub population: DeclarationKey,
}

/// A literal admitted by checking. The value is borrowed by a node read.
#[derive(Debug)]
pub struct CheckedLiteral(pub Value);

impl CheckedLiteral {
    /// Whether both literals are the same value, under the caller's bounds.
    pub fn equals(
        &self,
        other: &Self,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<bool, Stop> {
        let mut pending = alloc::vec![(&self.0, &other.0)];
        while let Some((left, right)) = pending.pop() {
            match (left, right) {
                (Value::Float(a), Value::Float(b)) => {
                    if a.width() != b.width() || a.bits() != b.bits() {
                        return Ok(false);
                    }
                }
                (Value::Population(a), Value::Population(b)) => {
                    if a != b {
                        return Ok(false);
                    }
                }
                (Value::Option(a), Value::Option(b)) => {
                    if a.payload_type() != b.payload_type() {
                        return Ok(false);
                    }
                    match (a.payload(), b.payload()) {
                        (None, None) => {}
                        (Some(a), Some(b)) => pending.push((a, b)),
                        _ => return Ok(false),
                    }
                }
                (Value::Composite(a), Value::Composite(b)) => {
                    if a.declaration() != b.declaration() || a.slots().len() != b.slots().len() {
                        return Ok(false);
                    }
                    for (a, b) in a.slots().iter().zip(b.slots()) {
                        match (a, b) {
                            (FieldValue::Present(a), FieldValue::Present(b)) => {
                                pending.push((a, b))
                            }
                            (FieldValue::Absent, FieldValue::Absent)
                            | (FieldValue::Null, FieldValue::Null) => {}
                            _ => return Ok(false),
                        }
                    }
                }
                (Value::Collection(a), Value::Collection(b)) => {
                    if a.collection_type() != b.collection_type()
                        || a.elements().len() != b.elements().len()
                    {
                        return Ok(false);
                    }
                    pending.extend(a.elements().iter().zip(b.elements()));
                }
                (a, b)
                    if filament_exact::compare_keys(a, b, bounds, storage)?
                        == Some(Ordering::Equal) => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
}

/// One field slot of a record construction.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordSlot<Child = NodeId> {
    /// An omitted optional field.
    Absent,
    /// An optional field explicitly set to null.
    Null,
    /// A present field.
    Present(Child),
}

/// One checked union case arm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseArm<Child = NodeId> {
    /// Selected member's declaration-order position.
    pub member: usize,
    /// Payload binders in position order.
    pub binders: Vec<Slot>,
    /// The declared name of each payload binder, in the same position order.
    pub names: Vec<String>,
    /// The arm body.
    pub body: Child,
}

/// A one-binder collection query.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Visit {
    /// Map each occurrence.
    Map,
    /// Keep admitted occurrences.
    Filter,
    /// Test that every occurrence is admitted.
    Forall,
    /// Test that some occurrence is admitted.
    Exists,
    /// Count admitted occurrences.
    Count,
    /// Sum integer results.
    Sum,
    /// Read the sole occurrence.
    Only,
}

/// What one expression node computes; every operand is of type `Child`.
///
/// The default child is an arena index. A borrowed read substitutes an
/// owner-qualified handle and borrows the literal value.
#[derive(Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "bounded numbers are held inline; boxing them costs an allocation per node"
)]
pub enum NodeKind<Child = NodeId, Literal = CheckedLiteral> {
    /// A literal value.
    Literal(Literal),
    /// A reference literal whose object identity is pending subject binding.
    ///
    /// `object_type` is the effective model-object type identity. `identity`
    /// contains the literal key's UTF-8 bytes. This is intentionally distinct
    /// from a resolved `ObjectReference` value.
    ReferenceLiteral {
        /// The effective identity of the referenced model-object type.
        object_type: EffectiveId,
        /// The literal key's UTF-8 bytes, unresolved relative to a subject.
        identity: Vec<u8>,
    },
    /// Narrow an integer to an admitted interval.
    Coerce(Child, IntegerInterval),
    /// Read a local slot.
    Local(Slot),
    /// Bind a value and evaluate a body.
    Let {
        /// The local slot.
        slot: Slot,
        /// The declared name of the slot.
        name: String,
        /// The bound value operand.
        value: Child,
        /// The body operand.
        body: Child,
    },
    /// Choose a branch by a Boolean condition.
    If {
        /// The Boolean condition operand.
        condition: Child,
        /// The true branch.
        then: Child,
        /// The false branch.
        otherwise: Child,
    },
    /// Integer arithmetic.
    Arithmetic(Arithmetic, Child, Child),
    /// Integer division with its admitted law, absent only for modulus.
    IntegerDivision {
        /// The selected operator.
        operator: IntegerDivisionOperator,
        /// The admitted division law, when required.
        selection: Option<AdmittedIntegerDivision>,
        /// The left operand.
        left: Child,
        /// The right operand.
        right: Child,
    },
    /// Unary integer negation.
    Negate(Child),
    /// Integer division producing a rational.
    Divide {
        /// The left operand.
        left: Child,
        /// The right operand.
        right: Child,
        /// The result domain.
        domain: RationalDomain,
    },
    /// Rational arithmetic.
    Rational {
        /// The selected operator.
        operator: ArithmeticOperator,
        /// The left operand.
        left: Child,
        /// The right operand.
        right: Child,
        /// The result domain.
        domain: RationalDomain,
    },
    /// Unary rational negation.
    RationalNegate(Child, RationalDomain),
    /// Decimal arithmetic.
    Decimal {
        /// The selected operator.
        operator: ArithmeticOperator,
        /// The left operand.
        left: Child,
        /// The right operand.
        right: Child,
        /// The target type or operand.
        target: DecimalType,
    },
    /// Unary decimal negation.
    DecimalNegate(Child, DecimalType),
    /// IEEE arithmetic.
    Ieee(ArithmeticOperator, RoundingMode, Child, Child),
    /// IEEE square root.
    IeeeSquareRoot(RoundingMode, Child),
    /// `filament.op.ieee.float32.fma` with three ordered operands.
    IeeeFloat32Fma(RoundingMode, Child, Child, Child),
    /// `filament.op.ieee.float64.fma` with three ordered operands.
    IeeeFloat64Fma(RoundingMode, Child, Child, Child),
    /// Quantity arithmetic.
    Quantity(ArithmeticOperator, Child, Child),
    /// Multiply a quantity by an exact rational factor.
    QuantityScale {
        /// The quantity operand.
        quantity: Child,
        /// The exact factor operand.
        factor: Child,
    },
    /// Divide a quantity by an exact rational factor.
    QuantityScaleDiv {
        /// The quantity operand.
        quantity: Child,
        /// The exact factor operand.
        factor: Child,
    },
    /// Unary quantity negation in the operand's own unit.
    QuantityNegate(Child),
    /// Exact quantity raised to an integer exponent, in base/exponent order.
    QuantityPower(Child, Child),
    /// Rational or decimal conversion.
    ConvertDecimal(Child, DecimalType),
    /// Ordering comparison.
    Order(OrderingOperator, OrderedKind, Child, Child),
    /// Checked equality schedule.
    Equality(
        EqualityOperator,
        alloc::sync::Arc<CheckedEquality>,
        Child,
        Child,
    ),
    /// IEEE numeric equality.
    IeeeNumericEquality(Child, Child),
    /// `filament.op.ieee.total_order`, whose admitted domain is `OrderedKind::Float`.
    IeeeTotalOrder(OrderedKind, Child, Child),
    /// `filament.op.ieee.bit_identical` comparison.
    IeeeBitIdentical(Child, Child),
    /// Boolean connective with the origin of the node, its left operand and
    /// its skippable right operand.
    Connective(Connective, ConnectiveOrigin, Child, Child),
    /// Boolean negation.
    Not(Child),
    /// Read a record field.
    Field {
        /// The operand.
        operand: Child,
        /// The field identity or name.
        field: RecordField,
        /// Whether the field is optional.
        optional: bool,
    },
    /// Project a declaration-order position from a tuple.
    TupleProject {
        /// The tuple operand.
        operand: Child,
        /// The tuple declaration.
        declaration: NodeKey,
        /// The declaration-order position.
        position: usize,
    },
    /// Index a collection by a checked index expression.
    Index {
        /// The collection operand.
        collection: Child,
        /// The index operand.
        index: Child,
        /// The admitted collection shape.
        kind: IndexedKind,
    },
    /// Read a model attribute; `derefed` preserves its explicit-dereference charge.
    Attribute {
        /// The reference operand.
        reference: Child,
        /// The field identity or name.
        field: FieldRef,
        /// Whether the field is optional.
        optional: bool,
        /// Whether an explicit dereference is charged.
        derefed: bool,
    },
    /// Navigate a relationship end.
    Navigate {
        /// The reference operand.
        reference: Child,
        /// The relationship identity.
        relationship: DeclarationKey,
        /// The named relationship role.
        role: String,
        /// The end nearest the source reference.
        near: EndSide,
        /// Whether the destination end is unique.
        unique: bool,
    },
    /// Test optional presence.
    Present(Child),
    /// Refer to a checker-selected clock place without reading its clock value.
    /// This descriptor grants no admission or evaluation authority.
    PlaceReference {
        /// The owner-object reference operand.
        reference: Child,
        /// The producer-assigned key of the clock-place template.
        place: NodeKey,
        /// Integer selectors in the template's slot-step order.
        slots: Vec<Child>,
    },
    /// Test presence of a guarded clock place.
    PlacePresence {
        /// The reference operand.
        reference: Child,
        /// The field identity or name.
        field: FieldRef,
        /// The selected union case, if any.
        case: Option<String>,
    },
    /// Test presence of clock collection slots.
    SlotPresence {
        /// The reference operand.
        reference: Child,
        /// The field identity or name.
        field: FieldRef,
        /// Whether every element must be present.
        all: bool,
    },
    /// Extract an optional payload.
    Value(Child),
    /// Construct a present option.
    OptionSome(Child),
    /// Call a local function.
    Call {
        /// The checked function index.
        function: usize,
        /// The argument operands in order.
        arguments: Vec<Child>,
    },
    /// Call an admitted dependency function.
    ImportedCall {
        /// The admitted dependency callee identity.
        callee: NodeKey,
        /// The checked function index.
        function: usize,
        /// The argument operands in order.
        arguments: Vec<Child>,
    },
    /// Construct a tuple.
    Tuple {
        /// The declared type identity.
        declaration: NodeKey,
        /// The argument operands in order.
        arguments: Vec<Child>,
    },
    /// Construct a record.
    Record {
        /// The declared type identity.
        declaration: NodeKey,
        /// The record fields in declaration order.
        slots: Vec<RecordSlot<Child>>,
    },
    /// Construct a collection.
    Collection {
        /// The collection type.
        collection_type: CollectionType,
        /// The element operands in source order.
        elements: Vec<Child>,
    },
    /// Construct a map from checked key/value expressions in source order.
    Map {
        /// The declared key, value and cardinality types.
        map_type: MapType,
        /// Map entries in source order, each key before its value.
        entries: Vec<(Child, Child)>,
    },
    /// Convert a collection kind.
    ConvertCollection {
        /// The target type or operand.
        target: CollectionType,
        /// The operand.
        operand: Child,
    },
    /// Convert an equality operand's scalar.
    ConvertScalar(filament_exact::StorageBox<EqualityOperand>, Child),
    /// Convert a Text or String operand to a numeric value.
    ConvertText(ValueType, Child),
    /// Convert an IEEE value to an exact rational.
    IeeeToRational(Child, RationalDomain),
    /// Run a one-binder query.
    Query {
        /// The query operation.
        visit: Visit,
        /// The local slot.
        slot: Slot,
        /// The declared name of the slot.
        name: String,
        /// The source operand.
        source: Child,
        /// The body operand.
        body: Child,
    },
    /// Flatten a collection.
    Flatten(Child),
    /// Fold or reduce a collection.
    Fold {
        /// The accumulator slot.
        accumulator: Slot,
        /// The occurrence binder slot.
        binder: Slot,
        /// The declared name of the accumulator slot.
        accumulator_name: String,
        /// The declared name of the occurrence binder slot.
        binder_name: String,
        /// The source operand.
        source: Child,
        /// The fold step operand.
        step: Child,
        /// The fold identity, absent for reduce.
        identity: Option<Child>,
    },
    /// Read collection size.
    Size(Child),
    /// Test collection membership.
    Contains(Child, Child),
    /// Read the number of octets in a `Bytes` value.
    BytesLength(Child),
    /// Concatenate two `Bytes` values, left operand first.
    BytesConcat(Child, Child),
    /// Remove the first occurrence of a sequence or ordered set.
    DropFirst(Child),
    /// Remove the first matching occurrence, scanning as collection membership.
    RemoveOne(Child, Child),
    /// Read all instances of a population.
    AllInstances {
        /// The population operand, bound, or identity.
        population: Child,
    },
    /// Look up a reference in a population.
    Lookup {
        /// The population operand, bound, or identity.
        population: Child,
        /// The reference operand.
        reference: Child,
        /// The authored absence mode.
        absence: AbsenceMode,
    },
    /// Dispatch an operation by receiver type.
    Dispatch {
        /// The receiver operand.
        receiver: Child,
        /// The dispatch table index.
        table: usize,
        /// The dispatch operation index.
        operation: usize,
        /// The argument operands in order.
        arguments: Vec<Child>,
    },
    /// Evaluate against the invocation pre population.
    Pre(Child),
    /// Test reachability through an object field.
    Reaches {
        /// The source operand.
        source: Child,
        /// The target type or operand.
        target: Child,
        /// The traversed edge field.
        edge: FieldRef,
    },
    /// Test reachability through a relationship end.
    ReachesEnd {
        /// The source operand.
        source: Child,
        /// The target type or operand.
        target: Child,
        /// The relationship identity.
        relationship: DeclarationKey,
        /// The named relationship role.
        role: String,
        /// The end nearest the source reference.
        near: EndSide,
        /// The population operand, bound, or identity.
        population: Option<AuthoredBound>,
    },
    /// Read a protocol declaration.
    ProtocolReference {
        /// The protocol declaration index.
        protocol: usize,
    },
    /// Read one identity of a protocol step: an `Option` of the step's
    /// message, delivery or effect identity (FR-828). Present only at a
    /// protocol position whose step is a step of `node`.
    StepRead {
        /// Which identity is read.
        field: StepIdentityField,
        /// The protocol declaration index.
        protocol: usize,
        /// The protocol control node whose step is read.
        node: ProtocolNodeId,
    },
    /// Project a member of a delivery identity (FR-828 `d.index`,
    /// `d.message`): the operand is a delivery identity, `Index` yields an
    /// `Integer` and `Message` the message identity.
    StepIdentityProject {
        /// The delivery identity operand.
        operand: Child,
        /// Which member is read.
        member: StepIdentityMember,
    },
    /// Select a union case arm.
    Case {
        /// The union value being selected.
        scrutinee: Child,
        /// The declared type identity.
        declaration: NodeKey,
        /// The case arms in member order.
        arms: Vec<CaseArm<Child>>,
    },
    /// Construct a union member.
    UnionValue {
        /// The declared type identity.
        declaration: NodeKey,
        /// The selected union member index.
        member: usize,
        /// The argument operands in order.
        arguments: Vec<Child>,
    },
    /// Read concrete population objects.
    PopulationObjects {
        /// The population operand, bound, or identity.
        population: DeclarationKey,
    },
    /// Name a domain-package population.
    NamedPopulation {
        /// The population operand, bound, or identity.
        population: DeclarationKey,
        /// The declared member types.
        members: Vec<EffectiveId>,
    },
    /// Read a refinement history field.
    History {
        /// The reference operand.
        reference: Child,
        /// The concrete object type.
        object_type: EffectiveId,
        /// The field identity or name.
        field: String,
    },
    /// Build an integer sequence.
    Seq {
        /// The local slot.
        slot: Slot,
        /// The declared name of the index slot.
        name: String,
        /// The first bound operand.
        low: Child,
        /// The last bound operand.
        high: Child,
        /// The body operand.
        body: Child,
    },
    /// Probe-only variant that forces consumers to handle new operations.
    #[cfg(seam_probe)]
    __SeamProbe,
}

/// One checked expression node with its admitted operation, type and source
/// location. Checker-only producer facts and source forms remain in the
/// checker, keyed by this node's identity.
///
/// Its fields are private so downstream code can read checked nodes but only
/// the checker can construct them through the `construct` feature.
#[derive(Debug)]
pub struct Node {
    kind: NodeKind<NodeId>,
    value_type: ValueType,
    location: ExpressionLocation,
}

impl Node {
    #[cfg(any(test, feature = "construct", feature = "test-support"))]
    pub(crate) fn new(
        kind: NodeKind<NodeId>,
        value_type: ValueType,
        location: ExpressionLocation,
    ) -> Self {
        Self {
            kind,
            value_type,
            location,
        }
    }

    /// The checked operation and its child node identities.
    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }

    /// The static value type admitted for this node.
    pub fn value_type(&self) -> &ValueType {
        &self.value_type
    }

    /// The authored expression location retained for this node.
    pub fn location(&self) -> &ExpressionLocation {
        &self.location
    }
}

/// Process-local ownership of one checked body.
///
/// The checker mints one token for a body it is building and hands it to the
/// body constructor, so facts it keeps beside the body can be keyed before the
/// body exists. A clone of the body keeps the token. The token is not part of
/// the body's structural equality or debug text, and it never participates in
/// a semantic identity. Bodies that differ only in node locations may share
/// one token, so a fact keyed by it must not depend on a location.
///
/// The token has no ordering or hash of its own.
///
/// Reading the identity of a body compiles:
///
/// ```no_run
/// use filament_checked::{BodyIdentity, CheckedBody};
/// fn read(body: &CheckedBody) -> &BodyIdentity {
///     body.identity()
/// }
/// ```
#[cfg_attr(
    not(feature = "construct"),
    doc = "\nWithout the `construct` feature there is no way to mint one. (This block is\ncompiled only in that configuration: with `construct` on it would compile.)\n\n```compile_fail,E0433\nlet _ = filament_checked::construct::body_identity();\n```"
)]
#[derive(Clone)]
pub struct BodyIdentity(Arc<()>);

impl BodyIdentity {
    #[cfg(any(test, feature = "construct", feature = "test-support"))]
    pub(crate) fn mint() -> Self {
        Self(Arc::new(()))
    }

    /// Whether both are the same token.
    #[implements("FR-400-AC-58")]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The key a sidecar table finds this token's facts by.
    ///
    /// A key is meaningful only while a clone of its token is alive: a table
    /// keeps that clone in the entry and confirms a hit with [`Self::ptr_eq`].
    #[implements("FR-400-AC-58")]
    pub fn lookup_key(&self) -> BodyLookupKey {
        BodyLookupKey(Arc::as_ptr(&self.0) as usize)
    }
}

impl fmt::Debug for BodyIdentity {
    #[implements("FR-400-AC-58")]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BodyIdentity")
    }
}

/// An opaque map key for one live [`BodyIdentity`].
///
/// It is ordered only so that an ordered map can find an entry. The order
/// differs between runs, so no output may follow it.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct BodyLookupKey(usize);

impl fmt::Debug for BodyLookupKey {
    #[implements("FR-400-AC-59")]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BodyLookupKey")
    }
}

/// A checked expression arena whose root is the final node.
///
/// Nodes refer to children by arena index, so reading or cloning a deep body
/// does not recurse through the expression tree. Only the checker constructs
/// a body; callers can read it through [`CheckedNode`].
pub struct CheckedBody {
    nodes: Vec<Node>,
    identity: BodyIdentity,
}

impl fmt::Debug for CheckedBody {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CheckedBody")
            .field("nodes", &self.nodes)
            .finish()
    }
}

impl CheckedBody {
    #[cfg(feature = "construct")]
    pub(crate) fn try_new(identity: BodyIdentity, nodes: Vec<Node>) -> Option<Self> {
        if nodes.is_empty() {
            return None;
        }
        Some(Self { nodes, identity })
    }

    /// This body's process-local identity, shared by its clones.
    #[implements("FR-226-AC-13")]
    pub fn identity(&self) -> &BodyIdentity {
        &self.identity
    }

    /// Visit the location of every node in arena order, including nodes no
    /// path from the root reaches. Work is admitted before the iterator is
    /// acquired and before each next node, `len + 2` units in all.
    ///
    /// # Errors
    ///
    /// The caller's first refusal, before the next node is read.
    #[implements("FR-226-AC-13", "FR-226-AC-16")]
    pub fn try_for_each_location_with_work<'a, E>(
        &'a self,
        work: &mut impl FnMut(u64) -> Result<(), E>,
        visit: &mut impl FnMut(&'a ExpressionLocation) -> Result<(), E>,
    ) -> Result<(), E> {
        self.try_for_each_node_with_work(work, &mut |node| visit(node.location()))
    }

    /// Visit every node in arena order, with the admissions of
    /// [`Self::try_for_each_location_with_work`]. Nothing is copied.
    ///
    /// # Errors
    ///
    /// The caller's first refusal, before the next node is read.
    #[implements("FR-226-AC-13")]
    pub fn try_for_each_node_with_work<'a, E>(
        &'a self,
        work: &mut impl FnMut(u64) -> Result<(), E>,
        visit: &mut impl FnMut(CheckedNode<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        work(1)?;
        let mut indices = 0..self.nodes.len();
        loop {
            work(1)?;
            let Some(index) = indices.next() else {
                return Ok(());
            };
            visit(CheckedNode {
                body: self,
                id: NodeId(index),
            })?;
        }
    }

    /// A body whose operands are placeholder literals of `operands` and whose
    /// root is the operation `kind` builds over their ids, for evaluator
    /// tests. Never shipped.
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(
        operands: Vec<ValueType>,
        kind: impl FnOnce(&[NodeId]) -> NodeKind<NodeId>,
        result: ValueType,
    ) -> Self {
        let ids: Vec<_> = (0..operands.len()).map(NodeId).collect();
        let mut nodes: Vec<_> = operands
            .into_iter()
            .map(|value_type| {
                (
                    NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
                    value_type,
                )
            })
            .collect();
        nodes.push((kind(&ids), result));
        Self::from_nodes(nodes)
    }

    /// A body of `nodes`, each stored after the nodes it names, the last the
    /// root, for evaluator tests of node kinds no checked package can hold
    /// yet. A node names an operand by [`Self::id_at`] of its position in
    /// `nodes`. Never shipped.
    ///
    /// # Panics
    ///
    /// When `nodes` is empty.
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_nodes(nodes: Vec<(NodeKind<NodeId>, ValueType)>) -> Self {
        assert!(!nodes.is_empty(), "a body holds its root");
        let nodes = nodes
            .into_iter()
            .map(|(kind, value_type)| {
                Node::new(
                    kind,
                    value_type,
                    ExpressionLocation::root(
                        filament_semantic_value::location::ExpressionOwner::Expression,
                    ),
                )
            })
            .collect();
        Self {
            nodes,
            identity: BodyIdentity::mint(),
        }
    }

    /// The number of nodes stored in this body.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether this body has no nodes. Checked bodies always have a root.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The id of the body root, which is stored last.
    pub fn root(&self) -> CheckedNode<'_> {
        CheckedNode {
            body: self,
            id: NodeId(self.nodes.len() - 1),
        }
    }

    /// The node named by `id`.
    ///
    /// # Panics
    ///
    /// Panics when `id` does not name a node in this body. Checked terms can
    /// only be constructed by the checker, which validates child identities.
    pub fn node(&self, id: NodeId) -> CheckedNode<'_> {
        assert!(id.0 < self.nodes.len(), "{id:?} names no node of this body");
        CheckedNode { body: self, id }
    }

    /// Create the node id assigned to one position in a fixture body.
    #[cfg(any(test, feature = "test-support"))]
    pub fn id_at(index: usize) -> NodeId {
        NodeId(index)
    }

    /// Whether any node reads the local `slot`.
    pub fn reads_local(&self, slot: Slot) -> bool {
        self.nodes
            .iter()
            .any(|node| matches!(&node.kind, NodeKind::Local(read) if *read == slot))
    }

    /// The step-identity reads held by the nodes of this body.
    ///
    /// A read is held inline by the node that carries it. This does not
    /// follow `Call`, `ImportedCall` or `Dispatch` into callee bodies; that is
    /// sound only because FR-828 refuses a step read in a predicate or an
    /// operation body, a rule the FSL checker enforces and
    /// `construct::step_read` does not.
    pub fn step_reads(&self) -> alloc::collections::BTreeSet<StepIdentityRead> {
        self.nodes
            .iter()
            .filter_map(|node| match &node.kind {
                NodeKind::StepRead {
                    field,
                    protocol,
                    node,
                } => Some(StepIdentityRead {
                    field: *field,
                    protocol: *protocol,
                    node: *node,
                }),
                _ => None,
            })
            .collect()
    }

    /// The number of slots needed when the first `bound` slots are parameters.
    pub fn frame_slots(&self, bound: usize) -> usize {
        let mut required = bound;
        for node in &self.nodes {
            match &node.kind {
                NodeKind::Local(slot)
                | NodeKind::Let { slot, .. }
                | NodeKind::Query { slot, .. }
                | NodeKind::Seq { slot, .. } => {
                    required = required.max(slot.saturating_add(1));
                }
                NodeKind::Fold {
                    accumulator,
                    binder,
                    ..
                } => {
                    required = required
                        .max(accumulator.saturating_add(1))
                        .max(binder.saturating_add(1));
                }
                _ => {}
            }
        }
        required
    }
}

/// A borrowed node qualified by the checked body that owns its id.
#[derive(Clone, Copy, Debug)]
pub struct CheckedNode<'a> {
    body: &'a CheckedBody,
    id: NodeId,
}

impl<'a> CheckedNode<'a> {
    fn stored(self) -> &'a Node {
        &self.body.nodes[self.id.0]
    }

    /// The body's id of this node.
    pub fn id(self) -> NodeId {
        self.id
    }

    /// The checked body that owns this node.
    pub fn body(self) -> &'a CheckedBody {
        self.body
    }

    /// The operation stored at this node.
    pub fn kind(self) -> &'a NodeKind {
        self.stored().kind()
    }

    /// The node's admitted static value type.
    pub fn value_type(self) -> &'a ValueType {
        self.stored().value_type()
    }

    /// The source location of this node.
    pub fn location(self) -> &'a ExpressionLocation {
        self.stored().location()
    }

    /// The node named by `id`, when `id` belongs to this body's arena.
    pub fn at(self, id: NodeId) -> CheckedNode<'a> {
        self.body.node(id)
    }

    /// Read this node with each child qualified by the same owning body.
    pub fn read(
        self,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<NodeRead<'a, CheckedNode<'a>>, Stop> {
        let node = self.stored();
        NodeRead::from_stored(
            &node.kind,
            &node.value_type,
            &node.location,
            |id| CheckedNode {
                body: self.body,
                id: *id,
            },
            bounds,
            storage,
        )
    }

    /// The direct operands in evaluation order.
    pub fn children(self) -> Vec<CheckedNode<'a>> {
        self.children_iter().collect()
    }

    /// The direct operands in evaluation order, from either end, without
    /// allocating a list.
    #[implements("NFR-141-AC-6")]
    pub fn children_iter(self) -> CheckedChildren<'a> {
        CheckedChildren::new(self)
    }

    /// Visit direct operands in evaluation order without allocating a list.
    ///
    /// # Errors
    ///
    /// The visitor's first refusal, before any later operand is visited.
    pub fn try_for_each_child<E>(
        self,
        child: &mut impl FnMut(CheckedNode<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.children_iter().try_for_each(child)
    }
}

/// A borrowed node read from an admitted, owner-qualified source.
///
/// This descriptor alone carries no admission authority.
/// Constructing one from plain values is allowed:
///
/// ```no_run
/// use filament_checked::{NodeKind, NodeRead};
/// use filament_exact::{Value, ValueType};
/// use filament_semantic_value::location::ExpressionLocation;
/// fn describe<'a>(value: &'a Value, value_type: &'a ValueType, location: &'a ExpressionLocation)
///     -> NodeRead<'a, usize>
/// {
///     NodeRead { operation: NodeKind::Literal(value), value_type, location }
/// }
/// ```
///
/// FR-400-AC-12: the descriptor cannot be used as a checked term:
///
/// ```compile_fail,E0308
/// use filament_checked::{NodeKind, NodeRead};
/// use filament_checked::integer_division::AdmittedIntegerDivision;
/// use filament_exact::{Value, ValueType};
/// use filament_semantic_value::location::ExpressionLocation;
/// fn admitted_only(_: &AdmittedIntegerDivision) {}
/// fn attempt(value: &Value, value_type: &ValueType, location: &ExpressionLocation) {
///     let read: NodeRead<'_, usize> = NodeRead {
///         operation: NodeKind::Literal(value), value_type, location,
///     };
///     admitted_only(&read);
/// }
/// ```
#[derive(Debug)]
pub struct NodeRead<'a, Child> {
    /// The canonical operation, with owner-qualified child handles.
    pub operation: NodeKind<Child, &'a Value>,
    /// The checked static type.
    pub value_type: &'a ValueType,
    /// The checked source location.
    pub location: &'a ExpressionLocation,
}

impl<'a, Child> NodeRead<'a, Child> {
    /// Project a stored operation and its checked metadata into a borrowed
    /// descriptor. `child` supplies handles from the same owning view; the
    /// caller remains responsible for that ownership guarantee. The result
    /// is plain data and grants no evaluation authority.
    #[implements(
        "FR-001-AC-1",
        "FR-001-AC-2",
        "FR-001-AC-3",
        "FR-001-AC-4",
        "FR-001-AC-5",
        "FR-001-AC-6",
        "FR-002-AC-1",
        "FR-002-AC-2",
        "FR-002-AC-3",
        "FR-002-AC-4",
        "FR-002-AC-5",
        "FR-002-AC-6"
    )]
    pub fn from_stored(
        operation: &'a NodeKind,
        value_type: &'a ValueType,
        location: &'a ExpressionLocation,
        child: impl FnMut(&'a NodeId) -> Child,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Self, Stop> {
        Ok(Self {
            operation: operation.map_ref(child, |literal| &literal.0, bounds, storage)?,
            value_type,
            location,
        })
    }
}

impl<Child, Literal> NodeKind<Child, Literal> {
    /// Borrow this operation into the same vocabulary with another child
    /// source and literal representation. Metadata and admitted evidence are
    /// retained; every child, including nested slots and arms, is mapped.
    pub fn map_ref<'a, MappedChild, MappedLiteral>(
        &'a self,
        mut child: impl FnMut(&'a Child) -> MappedChild,
        literal: impl FnOnce(&'a Literal) -> MappedLiteral,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<NodeKind<MappedChild, MappedLiteral>, Stop> {
        use NodeKind as K;
        Ok(match self {
            K::Literal(value) => K::Literal(literal(value)),
            K::ReferenceLiteral {
                object_type,
                identity,
            } => K::ReferenceLiteral {
                object_type: object_type.clone(),
                identity: identity.clone(),
            },
            K::Coerce(value, domain) => {
                K::Coerce(child(value), domain.checked_copy(bounds, storage)?)
            }
            K::Local(slot) => K::Local(*slot),
            K::Let {
                slot,
                name,
                value,
                body,
            } => K::Let {
                slot: *slot,
                name: name.clone(),
                value: child(value),
                body: child(body),
            },
            K::If {
                condition,
                then,
                otherwise,
            } => K::If {
                condition: child(condition),
                then: child(then),
                otherwise: child(otherwise),
            },
            K::Arithmetic(op, left, right) => K::Arithmetic(*op, child(left), child(right)),
            K::IntegerDivision {
                operator,
                selection,
                left,
                right,
            } => K::IntegerDivision {
                operator: *operator,
                selection: *selection,
                left: child(left),
                right: child(right),
            },
            K::Negate(value) => K::Negate(child(value)),
            K::Divide {
                left,
                right,
                domain,
            } => K::Divide {
                left: child(left),
                right: child(right),
                domain: domain.checked_copy(bounds, storage)?,
            },
            K::Rational {
                operator,
                left,
                right,
                domain,
            } => K::Rational {
                operator: *operator,
                left: child(left),
                right: child(right),
                domain: domain.checked_copy(bounds, storage)?,
            },
            K::RationalNegate(value, domain) => {
                K::RationalNegate(child(value), domain.checked_copy(bounds, storage)?)
            }
            K::Decimal {
                operator,
                left,
                right,
                target,
            } => K::Decimal {
                operator: *operator,
                left: child(left),
                right: child(right),
                target: target.checked_copy(bounds, storage)?,
            },
            K::DecimalNegate(value, target) => {
                K::DecimalNegate(child(value), target.checked_copy(bounds, storage)?)
            }
            K::Ieee(op, rounding, left, right) => {
                K::Ieee(*op, *rounding, child(left), child(right))
            }
            K::IeeeSquareRoot(rounding, value) => K::IeeeSquareRoot(*rounding, child(value)),
            K::IeeeFloat32Fma(rounding, first, second, third) => {
                K::IeeeFloat32Fma(*rounding, child(first), child(second), child(third))
            }
            K::IeeeFloat64Fma(rounding, first, second, third) => {
                K::IeeeFloat64Fma(*rounding, child(first), child(second), child(third))
            }
            K::Quantity(op, left, right) => K::Quantity(*op, child(left), child(right)),
            K::QuantityScale { quantity, factor } => K::QuantityScale {
                quantity: child(quantity),
                factor: child(factor),
            },
            K::QuantityScaleDiv { quantity, factor } => K::QuantityScaleDiv {
                quantity: child(quantity),
                factor: child(factor),
            },
            K::QuantityNegate(value) => K::QuantityNegate(child(value)),
            K::QuantityPower(base, exponent) => K::QuantityPower(child(base), child(exponent)),
            K::ConvertDecimal(value, target) => {
                K::ConvertDecimal(child(value), target.checked_copy(bounds, storage)?)
            }
            K::Order(op, kind, left, right) => K::Order(*op, *kind, child(left), child(right)),
            K::Equality(op, checked, left, right) => {
                K::Equality(*op, checked.clone(), child(left), child(right))
            }
            K::IeeeNumericEquality(left, right) => {
                K::IeeeNumericEquality(child(left), child(right))
            }
            K::IeeeTotalOrder(kind, left, right) => {
                K::IeeeTotalOrder(*kind, child(left), child(right))
            }
            K::IeeeBitIdentical(left, right) => K::IeeeBitIdentical(child(left), child(right)),
            K::Connective(op, origin, left, right) => {
                K::Connective(*op, *origin, child(left), child(right))
            }
            K::Not(value) => K::Not(child(value)),
            K::StepIdentityProject { operand, member } => K::StepIdentityProject {
                operand: child(operand),
                member: *member,
            },
            K::Field {
                operand,
                field,
                optional,
            } => K::Field {
                operand: child(operand),
                field: field.clone(),
                optional: *optional,
            },
            K::TupleProject {
                operand,
                declaration,
                position,
            } => K::TupleProject {
                operand: child(operand),
                declaration: declaration.clone(),
                position: *position,
            },
            K::Index {
                collection,
                index,
                kind,
            } => K::Index {
                collection: child(collection),
                index: child(index),
                kind: *kind,
            },
            K::Attribute {
                reference,
                field,
                optional,
                derefed,
            } => K::Attribute {
                reference: child(reference),
                field: field.clone(),
                optional: *optional,
                derefed: *derefed,
            },
            K::Navigate {
                reference,
                relationship,
                role,
                near,
                unique,
            } => K::Navigate {
                reference: child(reference),
                relationship: relationship.clone(),
                role: role.clone(),
                near: *near,
                unique: *unique,
            },
            K::Present(value) => K::Present(child(value)),
            K::PlaceReference {
                reference,
                place,
                slots,
            } => K::PlaceReference {
                reference: child(reference),
                place: place.clone(),
                slots: slots.iter().map(&mut child).collect(),
            },
            K::PlacePresence {
                reference,
                field,
                case,
            } => K::PlacePresence {
                reference: child(reference),
                field: field.clone(),
                case: case.clone(),
            },
            K::SlotPresence {
                reference,
                field,
                all,
            } => K::SlotPresence {
                reference: child(reference),
                field: field.clone(),
                all: *all,
            },
            K::Value(value) => K::Value(child(value)),
            K::OptionSome(value) => K::OptionSome(child(value)),
            K::Call {
                function,
                arguments,
            } => K::Call {
                function: *function,
                arguments: arguments.iter().map(&mut child).collect(),
            },
            K::ImportedCall {
                callee,
                function,
                arguments,
            } => K::ImportedCall {
                callee: callee.clone(),
                function: *function,
                arguments: arguments.iter().map(&mut child).collect(),
            },
            K::Tuple {
                declaration,
                arguments,
            } => K::Tuple {
                declaration: declaration.clone(),
                arguments: arguments.iter().map(&mut child).collect(),
            },
            K::Record { declaration, slots } => K::Record {
                declaration: declaration.clone(),
                slots: slots
                    .iter()
                    .map(|slot| match slot {
                        RecordSlot::Absent => RecordSlot::Absent,
                        RecordSlot::Null => RecordSlot::Null,
                        RecordSlot::Present(value) => RecordSlot::Present(child(value)),
                    })
                    .collect(),
            },
            K::Collection {
                collection_type,
                elements,
            } => K::Collection {
                collection_type: collection_type.checked_copy(bounds, storage)?,
                elements: elements.iter().map(&mut child).collect(),
            },
            K::Map { map_type, entries } => K::Map {
                map_type: map_type.checked_copy(bounds, storage)?,
                entries: entries
                    .iter()
                    .map(|(key, value)| (child(key), child(value)))
                    .collect(),
            },
            K::ConvertCollection { target, operand } => K::ConvertCollection {
                target: target.checked_copy(bounds, storage)?,
                operand: child(operand),
            },
            K::ConvertScalar(target, value) => K::ConvertScalar(target.clone(), child(value)),
            K::ConvertText(target, value) => {
                K::ConvertText(target.checked_copy(bounds, storage)?, child(value))
            }
            K::IeeeToRational(value, domain) => {
                K::IeeeToRational(child(value), domain.checked_copy(bounds, storage)?)
            }
            K::Query {
                visit,
                slot,
                name,
                source,
                body,
            } => K::Query {
                visit: *visit,
                slot: *slot,
                name: name.clone(),
                source: child(source),
                body: child(body),
            },
            K::Flatten(value) => K::Flatten(child(value)),
            K::Fold {
                accumulator,
                binder,
                accumulator_name,
                binder_name,
                source,
                step,
                identity,
            } => {
                let source = child(source);
                let identity = identity.as_ref().map(&mut child);
                let step = child(step);
                K::Fold {
                    accumulator: *accumulator,
                    binder: *binder,
                    accumulator_name: accumulator_name.clone(),
                    binder_name: binder_name.clone(),
                    source,
                    step,
                    identity,
                }
            }
            K::Size(value) => K::Size(child(value)),
            K::Contains(left, right) => K::Contains(child(left), child(right)),
            K::BytesLength(value) => K::BytesLength(child(value)),
            K::BytesConcat(left, right) => K::BytesConcat(child(left), child(right)),
            K::DropFirst(source) => K::DropFirst(child(source)),
            K::RemoveOne(source, value) => K::RemoveOne(child(source), child(value)),
            K::AllInstances { population } => K::AllInstances {
                population: child(population),
            },
            K::Lookup {
                population,
                reference,
                absence,
            } => K::Lookup {
                population: child(population),
                reference: child(reference),
                absence: *absence,
            },
            K::Dispatch {
                receiver,
                table,
                operation,
                arguments,
            } => K::Dispatch {
                receiver: child(receiver),
                table: *table,
                operation: *operation,
                arguments: arguments.iter().map(&mut child).collect(),
            },
            K::Pre(value) => K::Pre(child(value)),
            K::Reaches {
                source,
                target,
                edge,
            } => K::Reaches {
                source: child(source),
                target: child(target),
                edge: edge.clone(),
            },
            K::ReachesEnd {
                source,
                target,
                relationship,
                role,
                near,
                population,
            } => K::ReachesEnd {
                source: child(source),
                target: child(target),
                relationship: relationship.clone(),
                role: role.clone(),
                near: *near,
                population: population.clone(),
            },
            K::ProtocolReference { protocol } => K::ProtocolReference {
                protocol: *protocol,
            },
            K::StepRead {
                field,
                protocol,
                node,
            } => K::StepRead {
                field: *field,
                protocol: *protocol,
                node: *node,
            },
            K::Case {
                scrutinee,
                declaration,
                arms,
            } => K::Case {
                scrutinee: child(scrutinee),
                declaration: declaration.clone(),
                arms: arms
                    .iter()
                    .map(|arm| CaseArm {
                        member: arm.member,
                        binders: arm.binders.clone(),
                        names: arm.names.clone(),
                        body: child(&arm.body),
                    })
                    .collect(),
            },
            K::UnionValue {
                declaration,
                member,
                arguments,
            } => K::UnionValue {
                declaration: declaration.clone(),
                member: *member,
                arguments: arguments.iter().map(&mut child).collect(),
            },
            K::PopulationObjects { population } => K::PopulationObjects {
                population: population.clone(),
            },
            K::NamedPopulation {
                population,
                members,
            } => K::NamedPopulation {
                population: population.clone(),
                members: members.clone(),
            },
            K::History {
                reference,
                object_type,
                field,
            } => K::History {
                reference: child(reference),
                object_type: object_type.clone(),
                field: field.clone(),
            },
            K::Seq {
                slot,
                name,
                low,
                high,
                body,
            } => K::Seq {
                slot: *slot,
                name: name.clone(),
                low: child(low),
                high: child(high),
                body: child(body),
            },
            #[cfg(seam_probe)]
            K::__SeamProbe => K::__SeamProbe,
        })
    }
}

#[cfg(test)]
#[cfg(test)]
mod tests {
    use super::{Connective, ConnectiveOrigin, NodeId, NodeKind, NodeRead, OrderedKind};
    use filament_exact::{
        Bounds, Cancel, FloatType, IeeeWidth, RoundingMode, StorageBudget, StorageClass,
        ValueLimits, ValueType,
    };
    use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
    use ix_trace_rs::trace;

    /// Generous bounds that no fixture reaches.
    pub(super) fn bounds() -> Bounds {
        let limit = u64::MAX / 2;
        Bounds::new(
            ValueLimits {
                integer_bits: limit,
                decimal_digits: limit,
                scale_expansion: limit,
                text_input_bytes: limit,
                text_scalars: limit,
                normalized_scalars: limit,
                unit_edges: limit,
                value_occurrences: limit,
            },
            Cancel::new(),
        )
    }

    /// A generous workspace owner for fixture construction.
    pub(super) fn storage() -> StorageBudget {
        StorageBudget::new(StorageClass::Workspace, u64::MAX / 2)
    }

    /// Read `operation` with generous bounds, mapping each child to `index + 10`.
    fn read_plus_ten<'a>(
        operation: &'a NodeKind,
        value_type: &'a ValueType,
        location: &'a ExpressionLocation,
    ) -> NodeRead<'a, usize> {
        NodeRead::from_stored(
            operation,
            value_type,
            location,
            |id| id.index() + 10,
            &bounds(),
            &storage(),
        )
        .expect("a read within generous bounds")
    }

    #[trace("FR-001-AC-1", "FR-001-AC-6")]
    #[test]
    fn float32_fma_read_retains_rounding_and_three_operand_order() {
        let operation = NodeKind::IeeeFloat32Fma(
            RoundingMode::TowardPositive,
            NodeId(1),
            NodeId(2),
            NodeId(3),
        );
        let value_type = ValueType::Float(FloatType::new(
            IeeeWidth::Binary32,
            RoundingMode::TowardPositive,
        ));
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let read = read_plus_ten(&operation, &value_type, &location);
        let NodeKind::IeeeFloat32Fma(rounding, first, second, third) = read.operation else {
            panic!("float32 fma changed operation identity");
        };
        assert_eq!(rounding, RoundingMode::TowardPositive);
        assert_eq!((first, second, third), (11, 12, 13));
    }

    #[trace("FR-001-AC-2", "FR-001-AC-6")]
    #[test]
    fn float64_fma_read_has_distinct_identity_and_operand_order() {
        let operation = NodeKind::IeeeFloat64Fma(
            RoundingMode::TowardNegative,
            NodeId(4),
            NodeId(5),
            NodeId(6),
        );
        let value_type = ValueType::Float(FloatType::new(
            IeeeWidth::Binary64,
            RoundingMode::TowardNegative,
        ));
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let read = read_plus_ten(&operation, &value_type, &location);
        let NodeKind::IeeeFloat64Fma(rounding, first, second, third) = read.operation else {
            panic!("float64 fma changed operation identity");
        };
        assert_eq!(rounding, RoundingMode::TowardNegative);
        assert_eq!((first, second, third), (14, 15, 16));
    }

    #[trace("FR-001-AC-3", "FR-001-AC-5", "FR-001-AC-6")]
    #[test]
    fn total_order_read_retains_float_domain_without_ordinary_order() {
        let operation = NodeKind::IeeeTotalOrder(OrderedKind::Float, NodeId(7), NodeId(8));
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let read = read_plus_ten(&operation, &value_type, &location);
        let NodeKind::IeeeTotalOrder(kind, left, right) = read.operation else {
            panic!("IEEE total order changed operation identity");
        };
        assert_eq!(kind, OrderedKind::Float);
        assert_eq!((left, right), (17, 18));
    }

    #[trace("FR-001-AC-4", "FR-001-AC-6")]
    #[test]
    fn bit_identity_read_retains_distinct_identity_and_operand_order() {
        let operation = NodeKind::IeeeBitIdentical(NodeId(9), NodeId(10));
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let read = read_plus_ten(&operation, &value_type, &location);
        let NodeKind::IeeeBitIdentical(left, right) = read.operation else {
            panic!("IEEE bit identity changed operation identity");
        };
        assert_eq!((left, right), (19, 20));
    }

    #[trace("FR-002-AC-1", "FR-002-AC-2")]
    #[test]
    fn connective_read_retains_operator_and_operand_order() {
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        for (op, left, right) in [
            (Connective::And, 1, 2),
            (Connective::Or, 3, 4),
            (Connective::Implies, 5, 6),
        ] {
            let operation =
                NodeKind::Connective(op, ConnectiveOrigin::Authored, NodeId(left), NodeId(right));
            let read = read_plus_ten(&operation, &value_type, &location);
            let NodeKind::Connective(read_op, _, read_left, read_right) = read.operation else {
                panic!("connective changed operation identity");
            };
            assert_eq!(read_op, op);
            assert_eq!((read_left, read_right), (left + 10, right + 10));
        }
    }

    fn read_origin(origin: ConnectiveOrigin, location: &ExpressionLocation) -> ConnectiveOrigin {
        let operation = NodeKind::Connective(Connective::Or, origin, NodeId(1), NodeId(2));
        let value_type = ValueType::Boolean;
        let read = read_plus_ten(&operation, &value_type, location);
        let NodeKind::Connective(_, read_origin, _, _) = read.operation else {
            panic!("connective changed operation identity");
        };
        read_origin
    }

    #[trace("FR-002-AC-3")]
    #[test]
    fn authored_connective_reads_authored() {
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        assert_eq!(
            read_origin(ConnectiveOrigin::Authored, &location),
            ConnectiveOrigin::Authored
        );
    }

    #[trace("FR-002-AC-4")]
    #[test]
    fn synthesized_connective_reads_synthesized() {
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        assert_eq!(
            read_origin(ConnectiveOrigin::Synthesized, &location),
            ConnectiveOrigin::Synthesized
        );
    }

    #[trace("FR-002-AC-5")]
    #[test]
    fn connective_origin_does_not_depend_on_read_location() {
        let root = ExpressionLocation::root(ExpressionOwner::Expression);
        let child = root.child(0);
        let other = ExpressionLocation::at(ExpressionOwner::Expression, &[3, 1]);
        for origin in [ConnectiveOrigin::Authored, ConnectiveOrigin::Synthesized] {
            for location in [&root, &child, &other] {
                assert_eq!(read_origin(origin, location), origin);
            }
        }
    }

    #[trace("FR-002-AC-6")]
    #[test]
    fn authored_and_synthesized_connectives_are_distinct_nodes() {
        let authored: NodeKind = NodeKind::Connective(
            Connective::And,
            ConnectiveOrigin::Authored,
            NodeId(1),
            NodeId(2),
        );
        let synthesized: NodeKind = NodeKind::Connective(
            Connective::And,
            ConnectiveOrigin::Synthesized,
            NodeId(1),
            NodeId(2),
        );
        let (
            NodeKind::Connective(authored_op, authored_origin, authored_left, authored_right),
            NodeKind::Connective(synth_op, synth_origin, synth_left, synth_right),
        ) = (&authored, &synthesized)
        else {
            panic!("connectives changed operation identity");
        };
        assert_eq!(authored_op, synth_op);
        assert_eq!((authored_left, authored_right), (synth_left, synth_right));
        assert_eq!(*authored_origin, ConnectiveOrigin::Authored);
        assert_eq!(*synth_origin, ConnectiveOrigin::Synthesized);
        assert_ne!(authored_origin, synth_origin);
    }
}

#[cfg(test)]
mod collection_retirement_tests {
    use super::tests::{bounds, storage};
    use super::{NodeId, NodeKind, NodeRead};
    use filament_exact::ValueType;
    use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
    use ix_trace_rs::trace;

    #[trace("FR-003-AC-1")]
    #[test]
    fn removal_reads_preserve_operation_operands_and_metadata() {
        let (bounds, storage) = (bounds(), storage());
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let value_type = ValueType::collection(
            filament_exact::CollectionType::new(
                filament_exact::CollectionKind::Sequence,
                ValueType::Boolean,
                None,
            ),
            &bounds,
            &storage,
        )
        .expect("a collection type");
        let drop = NodeKind::DropFirst(NodeId(7));
        let read = NodeRead::from_stored(
            &drop,
            &value_type,
            &location,
            |id| id.index() + 10,
            &bounds,
            &storage,
        )
        .expect("a read");
        assert!(matches!(read.operation, NodeKind::DropFirst(17)));
        assert!(core::ptr::eq(read.value_type, &value_type));
        assert!(core::ptr::eq(read.location, &location));
        let remove = NodeKind::RemoveOne(NodeId(7), NodeId(3));
        let mut visited = alloc::vec::Vec::new();
        let read = NodeRead::from_stored(
            &remove,
            &value_type,
            &location,
            |id| {
                visited.push(id.index());
                id.index() + 10
            },
            &bounds,
            &storage,
        )
        .expect("a read");
        assert!(matches!(read.operation, NodeKind::RemoveOne(17, 13)));
        assert_eq!(visited, [7, 3]);
        assert!(core::ptr::eq(read.value_type, &value_type));
        assert!(core::ptr::eq(read.location, &location));
        assert!(matches!(drop, NodeKind::DropFirst(NodeId(7))));
        assert!(matches!(remove, NodeKind::RemoveOne(NodeId(7), NodeId(3))));
    }
}

#[cfg(test)]
mod quantity_negate_tests {
    use super::tests::{bounds, storage};
    use super::{NodeId, NodeKind, NodeRead};
    use filament_exact::ValueType;
    use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
    use ix_trace_rs::trace;

    #[trace("FR-006-AC-1", "FR-006-AC-2")]
    #[test]
    fn negate_read_maps_only_its_operand_and_borrows_metadata() {
        let operation = NodeKind::QuantityNegate(NodeId(9));
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let mut visited = alloc::vec::Vec::new();
        let read = NodeRead::from_stored(
            &operation,
            &value_type,
            &location,
            |id| {
                visited.push(id.index());
                id.index() + 20
            },
            &bounds(),
            &storage(),
        )
        .expect("a read");
        assert!(matches!(read.operation, NodeKind::QuantityNegate(29)));
        assert_eq!(visited, [9]);
        assert!(core::ptr::eq(read.value_type, &value_type));
        assert!(core::ptr::eq(read.location, &location));
        assert!(matches!(operation, NodeKind::QuantityNegate(NodeId(9))));
        assert!(!matches!(operation, NodeKind::Negate(_)));
    }
}

#[cfg(test)]
mod quantity_power_tests {
    use super::tests::{bounds, storage};
    use super::{NodeId, NodeKind, NodeRead};
    use filament_exact::ValueType;
    use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
    use ix_trace_rs::trace;

    #[trace("FR-004-AC-1", "FR-004-AC-2")]
    #[test]
    fn power_read_preserves_order_and_borrowed_metadata() {
        let operation = NodeKind::QuantityPower(NodeId(9), NodeId(4));
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let mut visited = alloc::vec::Vec::new();
        let read = NodeRead::from_stored(
            &operation,
            &value_type,
            &location,
            |id| {
                visited.push(id.index());
                id.index() + 20
            },
            &bounds(),
            &storage(),
        )
        .expect("a read");
        assert!(matches!(read.operation, NodeKind::QuantityPower(29, 24)));
        assert_eq!(visited, [9, 4]);
        assert!(core::ptr::eq(read.value_type, &value_type));
        assert!(core::ptr::eq(read.location, &location));
        // Operand order is part of the operation: swapping reads differently.
        let NodeKind::QuantityPower(base, exponent) = &operation else {
            panic!("power changed operation identity");
        };
        assert_eq!((base.index(), exponent.index()), (9, 4));
    }
}

#[cfg(test)]
mod place_reference_tests {
    use super::tests::{bounds, storage};
    use super::{NodeId, NodeKind, NodeRead};
    use alloc::vec;
    use alloc::vec::Vec;
    use filament_exact::{EffectiveId, NodeKey, OriginalDeclarationKey, PathSegment, ValueType};
    use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
    use ix_trace_rs::trace;

    fn template() -> NodeKey {
        NodeKey::construct(
            "fixture".into(),
            vec![PathSegment::Text("clock_place".into())],
            3,
            &bounds(),
            &storage(),
        )
        .expect("structural template key")
    }

    #[trace("FR-008-AC-1", "FR-008-AC-4")]
    #[test]
    fn scalar_place_reference_preserves_template_and_borrows_checked_metadata() {
        let (bounds, storage) = (bounds(), storage());
        let place = template();
        let stored = NodeKind::PlaceReference {
            reference: NodeId(9),
            place: place.clone(),
            slots: vec![],
        };
        let value_type = ValueType::Reference(
            EffectiveId::construct(
                None,
                OriginalDeclarationKey::construct(
                    "fixture".into(),
                    "clock".into(),
                    &bounds,
                    &storage,
                )
                .expect("an original declaration key"),
                &bounds,
                &storage,
            )
            .expect("an effective id"),
        );
        let location = ExpressionLocation::root(ExpressionOwner::Expression).child(2);
        let mut seen = Vec::new();
        let read = NodeRead::from_stored(
            &stored,
            &value_type,
            &location,
            |id| {
                seen.push(id.index());
                id.index() + 20
            },
            &bounds,
            &storage,
        )
        .expect("a read");
        let NodeKind::PlaceReference {
            reference,
            place: projected,
            slots,
        } = read.operation
        else {
            panic!("clock reference changed operation");
        };
        assert_eq!(seen, [9]);
        assert_eq!(reference, 29);
        assert_eq!(projected, place);
        assert!(slots.is_empty());
        assert!(core::ptr::eq(read.value_type, &value_type));
        assert!(core::ptr::eq(read.location, &location));
    }

    #[trace("FR-008-AC-2")]
    #[test]
    fn place_reference_maps_owner_then_slots_in_path_order() {
        let stored = NodeKind::PlaceReference {
            reference: NodeId(9),
            place: template(),
            slots: vec![NodeId(7), NodeId(2)],
        };
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let mut seen = Vec::new();
        let read = NodeRead::from_stored(
            &stored,
            &value_type,
            &location,
            |id| {
                seen.push(id.index());
                seen.len()
            },
            &bounds(),
            &storage(),
        )
        .expect("a read");
        let NodeKind::PlaceReference {
            reference, slots, ..
        } = read.operation
        else {
            panic!("clock reference changed operation");
        };
        assert_eq!(seen, [9, 7, 2]);
        assert_eq!(reference, 1);
        assert_eq!(slots, [2, 3]);
    }

    #[trace("FR-008-AC-3")]
    #[test]
    fn place_reference_maps_every_repeated_selector_occurrence() {
        let place = template();
        let stored = NodeKind::PlaceReference {
            reference: NodeId(8),
            place: place.clone(),
            slots: vec![NodeId(3), NodeId(3)],
        };
        let value_type = ValueType::Boolean;
        let location = ExpressionLocation::root(ExpressionOwner::Expression);
        let mut seen = Vec::new();
        let read = NodeRead::from_stored(
            &stored,
            &value_type,
            &location,
            |id| {
                seen.push(id.index());
                id.index() + 20
            },
            &bounds(),
            &storage(),
        )
        .expect("a read");
        let NodeKind::PlaceReference {
            reference,
            place: projected,
            slots,
        } = read.operation
        else {
            panic!("clock reference changed operation");
        };
        assert_eq!(seen, [8, 3, 3]);
        assert_eq!(reference, 28);
        assert_eq!(slots, [23, 23]);
        assert_eq!(projected, place);
    }
}
