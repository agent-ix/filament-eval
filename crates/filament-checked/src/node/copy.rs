// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bounded copies of a checked body (FR-020-AC-9).
//!
//! Every byte the copy makes is reserved on one lease before it is made, so
//! the live total is the sum of the arena, the node names, the argument lists
//! and the locations copied so far. Shared handles (node keys, effective
//! identities, equality schedules) are retained, not duplicated.

use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{
    Bounds, CollectionType, DecimalType, EffectiveId, IntegerInterval, MapType, RationalDomain,
    Stop, StorageBudget,
};
use filament_semantic_value::declaration::FieldRef;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::implements;

use super::{AuthoredBound, CaseArm, CheckedBody, CheckedLiteral, Node, NodeKind, RecordField};
use crate::held::Held;
use crate::key::DeclarationKey;

impl CheckedBody {
    /// Copy this body, its nodes, names and locations, under the caller's
    /// bounds and storage budget, holding every copied byte under one lease.
    ///
    /// The copy has this body's identity, as a clone does.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied
    /// byte stays reserved.
    #[implements("FR-020-AC-9")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        let mut held = Held::new(bounds, storage)?;
        let mut nodes = held.vector::<Node>(self.nodes.len())?;
        for node in &self.nodes {
            held.poll()?;
            let kind = copy_kind(&mut held, &node.kind)?;
            let value_type = held.held_type(&node.value_type)?;
            let location = copy_location(&mut held, &node.location)?;
            nodes.push(Node {
                kind,
                value_type,
                location,
            });
        }
        Ok(Self {
            nodes,
            identity: self.identity.clone(),
        })
    }
}

fn copy_location(
    held: &mut Held<'_>,
    location: &ExpressionLocation,
) -> Result<ExpressionLocation, Stop> {
    let owner = match &location.origin {
        ExpressionOwner::Body { function, .. } | ExpressionOwner::Measure { function, .. } => {
            function.len()
        }
        ExpressionOwner::TypeDeclaration { name } => name.len(),
        ExpressionOwner::StateClause { clause, .. } => clause.len(),
        ExpressionOwner::ModelOperationClause { operation, .. } => operation.len(),
        ExpressionOwner::Expression | ExpressionOwner::ProtocolAttempt { .. } => 0,
    };
    held.grow(owner)?;
    Ok(location.clone())
}

fn decl(held: &mut Held<'_>, key: &DeclarationKey) -> Result<DeclarationKey, Stop> {
    Ok(DeclarationKey {
        package: held.text(&key.package)?,
        node: held.text(&key.node)?,
    })
}

fn field(held: &mut Held<'_>, field: &FieldRef) -> Result<FieldRef, Stop> {
    Ok(FieldRef {
        owner: field.owner.clone(),
        name: held.text(&field.name)?,
    })
}

fn bound(held: &mut Held<'_>, bound: &AuthoredBound) -> Result<AuthoredBound, Stop> {
    Ok(AuthoredBound {
        maximum: bound.maximum,
        label: held.text(&bound.label)?,
        population: decl(held, &bound.population)?,
    })
}

fn interval(held: &mut Held<'_>, value: &IntegerInterval) -> Result<IntegerInterval, Stop> {
    held.descriptor::<IntegerInterval>(&[value.lower(), value.upper()])?;
    value.checked_copy(held.bounds(), held.storage())
}

fn decimal(held: &mut Held<'_>, value: &DecimalType) -> Result<DecimalType, Stop> {
    held.descriptor::<DecimalType>(&[value.lower(), value.upper()])?;
    value.checked_copy(held.bounds(), held.storage())
}

fn domain(held: &mut Held<'_>, value: &RationalDomain) -> Result<RationalDomain, Stop> {
    held.descriptor::<RationalDomain>(&[
        value.numerator().lower(),
        value.numerator().upper(),
        value.denominator().lower(),
        value.denominator().upper(),
    ])?;
    value.checked_copy(held.bounds(), held.storage())
}

fn collection(held: &mut Held<'_>, value: &CollectionType) -> Result<CollectionType, Stop> {
    held.descriptor::<CollectionType>(&[])?;
    value.checked_copy(held.bounds(), held.storage())
}

fn map(held: &mut Held<'_>, value: &MapType) -> Result<MapType, Stop> {
    held.descriptor::<MapType>(&[])?;
    value.checked_copy(held.bounds(), held.storage())
}

fn effective_ids(held: &mut Held<'_>, ids: &[EffectiveId]) -> Result<Vec<EffectiveId>, Stop> {
    let mut copy = held.vector(ids.len())?;
    copy.extend(ids.iter().cloned());
    Ok(copy)
}

fn optional_text(held: &mut Held<'_>, text: &Option<String>) -> Result<Option<String>, Stop> {
    text.as_deref().map(|text| held.text(text)).transpose()
}

fn copy_kind(held: &mut Held<'_>, kind: &NodeKind) -> Result<NodeKind, Stop> {
    use NodeKind as K;
    Ok(match kind {
        K::Literal(literal) => K::Literal(CheckedLiteral(held.value(&literal.0)?)),
        K::ReferenceLiteral {
            object_type,
            identity,
        } => K::ReferenceLiteral {
            object_type: object_type.clone(),
            identity: held.slice(identity)?,
        },
        K::Coerce(value, to) => K::Coerce(*value, interval(held, to)?),
        K::Local(slot) => K::Local(*slot),
        K::Let {
            slot,
            name,
            value,
            body,
        } => K::Let {
            slot: *slot,
            name: held.text(name)?,
            value: *value,
            body: *body,
        },
        K::If {
            condition,
            then,
            otherwise,
        } => K::If {
            condition: *condition,
            then: *then,
            otherwise: *otherwise,
        },
        K::Arithmetic(op, left, right) => K::Arithmetic(*op, *left, *right),
        K::IntegerDivision {
            operator,
            selection,
            left,
            right,
        } => K::IntegerDivision {
            operator: *operator,
            selection: *selection,
            left: *left,
            right: *right,
        },
        K::Negate(value) => K::Negate(*value),
        K::Divide {
            left,
            right,
            domain: target,
        } => K::Divide {
            left: *left,
            right: *right,
            domain: domain(held, target)?,
        },
        K::Rational {
            operator,
            left,
            right,
            domain: target,
        } => K::Rational {
            operator: *operator,
            left: *left,
            right: *right,
            domain: domain(held, target)?,
        },
        K::RationalNegate(value, target) => K::RationalNegate(*value, domain(held, target)?),
        K::Decimal {
            operator,
            left,
            right,
            target,
        } => K::Decimal {
            operator: *operator,
            left: *left,
            right: *right,
            target: decimal(held, target)?,
        },
        K::DecimalNegate(value, target) => K::DecimalNegate(*value, decimal(held, target)?),
        K::Ieee(op, mode, left, right) => K::Ieee(*op, *mode, *left, *right),
        K::IeeeSquareRoot(mode, value) => K::IeeeSquareRoot(*mode, *value),
        K::IeeeFloat32Fma(mode, a, b, c) => K::IeeeFloat32Fma(*mode, *a, *b, *c),
        K::IeeeFloat64Fma(mode, a, b, c) => K::IeeeFloat64Fma(*mode, *a, *b, *c),
        K::Quantity(op, left, right) => K::Quantity(*op, *left, *right),
        K::QuantityScale { quantity, factor } => K::QuantityScale {
            quantity: *quantity,
            factor: *factor,
        },
        K::QuantityScaleDiv { quantity, factor } => K::QuantityScaleDiv {
            quantity: *quantity,
            factor: *factor,
        },
        K::QuantityNegate(value) => K::QuantityNegate(*value),
        K::QuantityPower(base, exponent) => K::QuantityPower(*base, *exponent),
        K::ConvertDecimal(value, target) => K::ConvertDecimal(*value, decimal(held, target)?),
        K::Order(op, kind, left, right) => K::Order(*op, *kind, *left, *right),
        K::Equality(op, checked, left, right) => K::Equality(*op, checked.clone(), *left, *right),
        K::IeeeNumericEquality(left, right) => K::IeeeNumericEquality(*left, *right),
        K::IeeeTotalOrder(kind, left, right) => K::IeeeTotalOrder(*kind, *left, *right),
        K::IeeeBitIdentical(left, right) => K::IeeeBitIdentical(*left, *right),
        K::Connective(connective, origin, left, right) => {
            K::Connective(*connective, *origin, *left, *right)
        }
        K::Not(value) => K::Not(*value),
        K::Field {
            operand,
            field: record_field,
            optional,
        } => K::Field {
            operand: *operand,
            field: RecordField::new(
                record_field.declaration.clone(),
                held.text(&record_field.name)?,
            ),
            optional: *optional,
        },
        K::TupleProject {
            operand,
            declaration,
            position,
        } => K::TupleProject {
            operand: *operand,
            declaration: declaration.clone(),
            position: *position,
        },
        K::Index {
            collection,
            index,
            kind,
        } => K::Index {
            collection: *collection,
            index: *index,
            kind: *kind,
        },
        K::Attribute {
            reference,
            field: target,
            optional,
            derefed,
        } => K::Attribute {
            reference: *reference,
            field: field(held, target)?,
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
            reference: *reference,
            relationship: decl(held, relationship)?,
            role: held.text(role)?,
            near: *near,
            unique: *unique,
        },
        K::Present(value) => K::Present(*value),
        K::PlaceReference {
            reference,
            place,
            slots,
        } => K::PlaceReference {
            reference: *reference,
            place: place.clone(),
            slots: held.slice(slots)?,
        },
        K::PlacePresence {
            reference,
            field: target,
            case,
        } => K::PlacePresence {
            reference: *reference,
            field: field(held, target)?,
            case: optional_text(held, case)?,
        },
        K::SlotPresence {
            reference,
            field: target,
            all,
        } => K::SlotPresence {
            reference: *reference,
            field: field(held, target)?,
            all: *all,
        },
        K::Value(value) => K::Value(*value),
        K::OptionSome(value) => K::OptionSome(*value),
        K::Call {
            function,
            arguments,
        } => K::Call {
            function: *function,
            arguments: held.slice(arguments)?,
        },
        K::ImportedCall {
            callee,
            function,
            arguments,
        } => K::ImportedCall {
            callee: callee.clone(),
            function: *function,
            arguments: held.slice(arguments)?,
        },
        K::Tuple {
            declaration,
            arguments,
        } => K::Tuple {
            declaration: declaration.clone(),
            arguments: held.slice(arguments)?,
        },
        K::Record { declaration, slots } => {
            let mut copied = held.vector(slots.len())?;
            copied.extend(slots.iter().cloned());
            K::Record {
                declaration: declaration.clone(),
                slots: copied,
            }
        }
        K::Collection {
            collection_type,
            elements,
        } => K::Collection {
            collection_type: collection(held, collection_type)?,
            elements: held.slice(elements)?,
        },
        K::Map { map_type, entries } => K::Map {
            map_type: map(held, map_type)?,
            entries: held.slice(entries)?,
        },
        K::ConvertCollection { target, operand } => K::ConvertCollection {
            target: collection(held, target)?,
            operand: *operand,
        },
        K::ConvertScalar(target, value) => K::ConvertScalar(target.clone(), *value),
        K::ConvertText(target, value) => K::ConvertText(held.held_type(target)?, *value),
        K::IeeeToRational(value, target) => K::IeeeToRational(*value, domain(held, target)?),
        K::Query {
            visit,
            slot,
            name,
            source,
            body,
        } => K::Query {
            visit: *visit,
            slot: *slot,
            name: held.text(name)?,
            source: *source,
            body: *body,
        },
        K::Flatten(value) => K::Flatten(*value),
        K::Fold {
            accumulator,
            binder,
            accumulator_name,
            binder_name,
            source,
            step,
            identity,
        } => K::Fold {
            accumulator: *accumulator,
            binder: *binder,
            accumulator_name: held.text(accumulator_name)?,
            binder_name: held.text(binder_name)?,
            source: *source,
            step: *step,
            identity: *identity,
        },
        K::Size(value) => K::Size(*value),
        K::Contains(left, right) => K::Contains(*left, *right),
        K::BytesLength(value) => K::BytesLength(*value),
        K::BytesConcat(left, right) => K::BytesConcat(*left, *right),
        K::DropFirst(value) => K::DropFirst(*value),
        K::RemoveOne(source, value) => K::RemoveOne(*source, *value),
        K::AllInstances { population } => K::AllInstances {
            population: *population,
        },
        K::Lookup {
            population,
            reference,
            absence,
        } => K::Lookup {
            population: *population,
            reference: *reference,
            absence: *absence,
        },
        K::Dispatch {
            receiver,
            table,
            operation,
            arguments,
        } => K::Dispatch {
            receiver: *receiver,
            table: *table,
            operation: *operation,
            arguments: held.slice(arguments)?,
        },
        K::Pre(value) => K::Pre(*value),
        K::Reaches {
            source,
            target,
            edge,
        } => K::Reaches {
            source: *source,
            target: *target,
            edge: field(held, edge)?,
        },
        K::ReachesEnd {
            source,
            target,
            relationship,
            role,
            near,
            population,
        } => K::ReachesEnd {
            source: *source,
            target: *target,
            relationship: decl(held, relationship)?,
            role: held.text(role)?,
            near: *near,
            population: population
                .as_ref()
                .map(|authored| bound(held, authored))
                .transpose()?,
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
        K::StepIdentityProject { operand, member } => K::StepIdentityProject {
            operand: *operand,
            member: *member,
        },
        K::Case {
            scrutinee,
            declaration,
            arms,
        } => {
            let mut copied = held.vector(arms.len())?;
            for arm in arms {
                held.poll()?;
                copied.push(CaseArm {
                    member: arm.member,
                    binders: held.slice(&arm.binders)?,
                    names: held.texts(&arm.names)?,
                    body: arm.body,
                });
            }
            K::Case {
                scrutinee: *scrutinee,
                declaration: declaration.clone(),
                arms: copied,
            }
        }
        K::UnionValue {
            declaration,
            member,
            arguments,
        } => K::UnionValue {
            declaration: declaration.clone(),
            member: *member,
            arguments: held.slice(arguments)?,
        },
        K::PopulationObjects { population } => K::PopulationObjects {
            population: decl(held, population)?,
        },
        K::NamedPopulation {
            population,
            members,
        } => K::NamedPopulation {
            population: decl(held, population)?,
            members: effective_ids(held, members)?,
        },
        K::History {
            reference,
            object_type,
            field,
        } => K::History {
            reference: *reference,
            object_type: object_type.clone(),
            field: held.text(field)?,
        },
        K::Seq {
            slot,
            name,
            low,
            high,
            body,
        } => K::Seq {
            slot: *slot,
            name: held.text(name)?,
            low: *low,
            high: *high,
            body: *body,
        },
        #[cfg(seam_probe)]
        K::__SeamProbe => K::__SeamProbe,
    })
}
