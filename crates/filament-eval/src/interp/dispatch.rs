// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one node dispatch both entries share: every checked node kind belongs
//! to exactly one family, and a node step is delegated to that family.
//!
//! [`family`] is an exhaustive match with no wildcard arm, so a node kind
//! added to `filament-checked` does not compile until it is placed here.

use filament_checked::NodeKind;
use filament_checked::node::CheckedNode;
use filament_semantic_value::catalog::InternalFault;

use super::machine::{Flow, Machine};
use super::{
    clause, collections, control, environment_nodes, integer, numeric, records, structured,
};
/// The node kinds of the control family.
macro_rules! control_kinds {
    () => {
        NodeKind::Literal(_)
            | NodeKind::Local(_)
            | NodeKind::Coerce(..)
            | NodeKind::If { .. }
            | NodeKind::Connective(..)
            | NodeKind::Not(_)
            | NodeKind::Call { .. }
    };
}

/// The node kinds of the integer family other than `Order`.
macro_rules! integer_kinds {
    () => {
        NodeKind::Arithmetic(..)
            | NodeKind::IntegerDivision { .. }
            | NodeKind::Negate(_)
            | NodeKind::Equality(..)
    };
}

/// The node kinds of the records family.
macro_rules! record_kinds {
    () => {
        NodeKind::Record { .. } | NodeKind::OptionSome(_)
    };
}

/// Every node kind of the families that no `control`, `integer` or `records`
/// match names: structured, numeric, collections, environment and clause.
macro_rules! later_family_kinds {
    () => {
        NodeKind::Let { .. }
            | NodeKind::Field { .. }
            | NodeKind::Tuple { .. }
            | NodeKind::TupleProject { .. }
            | NodeKind::Index { .. }
            | NodeKind::Value(_)
            | NodeKind::Present(_)
            | NodeKind::ReferenceLiteral { .. }
            | NodeKind::Case { .. }
            | NodeKind::UnionValue { .. }
            | NodeKind::Seq { .. }
            | NodeKind::Divide { .. }
            | NodeKind::Rational { .. }
            | NodeKind::RationalNegate(..)
            | NodeKind::Decimal { .. }
            | NodeKind::DecimalNegate(..)
            | NodeKind::ConvertDecimal(..)
            | NodeKind::Ieee(..)
            | NodeKind::IeeeSquareRoot(..)
            | NodeKind::IeeeFloat32Fma(..)
            | NodeKind::IeeeFloat64Fma(..)
            | NodeKind::IeeeNumericEquality(..)
            | NodeKind::IeeeTotalOrder(..)
            | NodeKind::IeeeBitIdentical(..)
            | NodeKind::IeeeToRational(..)
            | NodeKind::Quantity(..)
            | NodeKind::QuantityScale { .. }
            | NodeKind::QuantityScaleDiv { .. }
            | NodeKind::QuantityNegate(_)
            | NodeKind::QuantityPower(..)
            | NodeKind::ConvertScalar(..)
            | NodeKind::ConvertText(..)
            | NodeKind::Collection { .. }
            | NodeKind::Map { .. }
            | NodeKind::ConvertCollection { .. }
            | NodeKind::Query { .. }
            | NodeKind::Flatten(_)
            | NodeKind::Fold { .. }
            | NodeKind::Size(_)
            | NodeKind::Contains(..)
            | NodeKind::BytesLength(_)
            | NodeKind::BytesConcat(..)
            | NodeKind::DropFirst(_)
            | NodeKind::RemoveOne(..)
            | NodeKind::Attribute { .. }
            | NodeKind::Navigate { .. }
            | NodeKind::PlaceReference { .. }
            | NodeKind::PlacePresence { .. }
            | NodeKind::SlotPresence { .. }
            | NodeKind::AllInstances { .. }
            | NodeKind::Lookup { .. }
            | NodeKind::Reaches { .. }
            | NodeKind::ReachesEnd { .. }
            | NodeKind::StepRead { .. }
            | NodeKind::StepIdentityProject { .. }
            | NodeKind::Dispatch { .. }
            | NodeKind::ImportedCall { .. }
            | NodeKind::ProtocolReference { .. }
            | NodeKind::Pre(_)
            | NodeKind::NamedPopulation { .. }
            | NodeKind::PopulationObjects { .. }
            | NodeKind::History { .. }
    };
}

pub(crate) use {control_kinds, integer_kinds, later_family_kinds, record_kinds};

/// The family that evaluates a node kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Family {
    /// Literals, locals, `Coerce`, `If`, connectives and source calls.
    Control,
    /// Integer arithmetic, division, ordering and equality.
    Integer,
    /// `Record` and `OptionSome`.
    Records,
    /// `Let`, field and tuple reads, `Case`, unions and `Seq` (S2b).
    Structured,
    /// Rational, decimal, IEEE, quantity and conversion nodes (S3).
    Numeric,
    /// Collections, maps, queries and folds (S4).
    Collections,
    /// Model reads, navigation, populations, dispatch and imports (S5).
    Environment,
    /// The clause-only nodes `Pre`, `NamedPopulation`, `PopulationObjects`
    /// and `History` (S7).
    Clause,
}

/// The family of `kind`.
pub(crate) fn family(kind: &NodeKind) -> Family {
    match kind {
        control_kinds!() => Family::Control,
        integer_kinds!() | NodeKind::Order(..) => Family::Integer,
        record_kinds!() => Family::Records,
        NodeKind::Let { .. }
        | NodeKind::Field { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Value(_)
        | NodeKind::Present(_)
        | NodeKind::StepIdentityProject { .. }
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. } => Family::Structured,
        NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertScalar(..)
        | NodeKind::ConvertText(..) => Family::Numeric,
        NodeKind::Collection { .. }
        | NodeKind::Map { .. }
        | NodeKind::ConvertCollection { .. }
        | NodeKind::Query { .. }
        | NodeKind::Flatten(_)
        | NodeKind::Fold { .. }
        | NodeKind::Size(_)
        | NodeKind::Contains(..)
        | NodeKind::BytesLength(_)
        | NodeKind::BytesConcat(..)
        | NodeKind::DropFirst(_)
        | NodeKind::RemoveOne(..) => Family::Collections,
        NodeKind::Attribute { .. }
        | NodeKind::Navigate { .. }
        | NodeKind::PlaceReference { .. }
        | NodeKind::PlacePresence { .. }
        | NodeKind::SlotPresence { .. }
        | NodeKind::AllInstances { .. }
        | NodeKind::Lookup { .. }
        | NodeKind::Reaches { .. }
        | NodeKind::ReachesEnd { .. }
        | NodeKind::StepRead { .. }
        | NodeKind::Dispatch { .. }
        | NodeKind::ImportedCall { .. }
        | NodeKind::ProtocolReference { .. } => Family::Environment,
        NodeKind::Pre(_)
        | NodeKind::NamedPopulation { .. }
        | NodeKind::PopulationObjects { .. }
        | NodeKind::History { .. } => Family::Clause,
    }
}

/// Whether the family of `kind` evaluates it.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match family(kind) {
        Family::Control => control::handles(kind),
        Family::Integer => integer::handles(kind),
        Family::Records => records::handles(kind),
        Family::Structured => structured::handles(kind),
        Family::Numeric => numeric::handles(kind),
        Family::Collections => collections::handles(kind),
        Family::Environment => environment_nodes::handles(kind),
        Family::Clause => clause::handles(kind),
    }
}

/// The form name a typed `Unsupported` entry reports for `kind`: the ADR-012
/// vocabulary where it names the form, and the owning family's form name
/// otherwise.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match family(kind) {
        Family::Control => control::form_name(kind),
        Family::Integer => integer::form_name(kind),
        Family::Records => records::form_name(kind),
        Family::Structured => structured::form_name(kind),
        Family::Numeric => numeric::form_name(kind),
        Family::Collections => collections::form_name(kind),
        Family::Environment => environment_nodes::form_name(kind),
        Family::Clause => clause::form_name(kind),
    }
}

/// Run one step of `node` at `phase`: delegated to the node's family.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn step(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    if scalar_action(node.kind(), phase) {
        if let Some(flow) = machine.scalar_action(node)? {
            return Ok(flow);
        }
    }
    match family(node.kind()) {
        Family::Control => control::step(machine, node, phase),
        Family::Integer => integer::step(machine, node, phase),
        Family::Records => records::step(machine, node, phase),
        Family::Structured => structured::step(machine, node, phase),
        Family::Numeric => numeric::step(machine, node, phase),
        Family::Collections => collections::step(machine, node, phase),
        Family::Environment => environment_nodes::step(machine, node, phase),
        Family::Clause => clause::step(machine, node, phase),
    }
}

/// Whether this reached phase performs one ordinary checked scalar action.
/// Calls, branch decisions, collection traversals and composite construction
/// own their distinct boundaries in their respective families.
fn scalar_action(kind: &NodeKind, phase: u32) -> bool {
    match kind {
        NodeKind::Literal(_) | NodeKind::Local(_) => phase == 0,
        NodeKind::Coerce(..)
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(_)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::OptionSome(_)
        | NodeKind::Field { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Value(_)
        | NodeKind::Present(_)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertScalar(..)
        | NodeKind::Size(_)
        | NodeKind::BytesLength(_)
        | NodeKind::BytesConcat(..) => phase != 0,
        NodeKind::If { .. }
        | NodeKind::Connective(..)
        | NodeKind::Not(_)
        | NodeKind::Call { .. }
        | NodeKind::Record { .. }
        | NodeKind::Let { .. }
        | NodeKind::Index { .. }
        | NodeKind::Case { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Collection { .. }
        | NodeKind::Map { .. }
        | NodeKind::ConvertCollection { .. }
        | NodeKind::Query { .. }
        | NodeKind::Flatten(_)
        | NodeKind::Fold { .. }
        | NodeKind::Contains(..)
        | NodeKind::DropFirst(_)
        | NodeKind::RemoveOne(..)
        | NodeKind::Attribute { .. }
        | NodeKind::Navigate { .. }
        | NodeKind::PlaceReference { .. }
        | NodeKind::PlacePresence { .. }
        | NodeKind::SlotPresence { .. }
        | NodeKind::AllInstances { .. }
        | NodeKind::Lookup { .. }
        | NodeKind::Reaches { .. }
        | NodeKind::ReachesEnd { .. }
        | NodeKind::StepRead { .. }
        | NodeKind::StepIdentityProject { .. }
        | NodeKind::Dispatch { .. }
        | NodeKind::ImportedCall { .. }
        | NodeKind::ProtocolReference { .. }
        | NodeKind::Pre(_)
        | NodeKind::NamedPopulation { .. }
        | NodeKind::PopulationObjects { .. }
        | NodeKind::History { .. }
        | NodeKind::ConvertText(..) => false,
    }
}
