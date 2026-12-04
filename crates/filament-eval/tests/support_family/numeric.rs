// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fixtures for the S3 numeric-node tests: numeric literals, node builders and
//! readers for the sized charge log.
//!
//! Every expected value and charge list in the tests is derived by hand from
//! the FSpec accounting definition (`filament.value.accounting/v1`); none is
//! read from a product run.
#![allow(dead_code)] // Each test uses a different part of this module.

use filament_checked::node::NodeId;
use filament_checked::NodeKind;
use filament_eval::{Evaluation, FamilyOutcome};
use filament_exact::{
    ArithmeticOperator, ChargePoint, Decimal, DecimalType, Incomplete, Integer, IntegerInterval,
    Meter, Outcome, Rational, RationalDomain, RoundingMode, Undefined, Value, ValueType,
};

use super::term::{interval, Body};

/// The rational `n/d` in lowest terms.
pub fn rat(n: i64, d: i64) -> Rational {
    Rational::new(Integer::from(n), Integer::from(d)).expect("a nonzero denominator")
}

/// `Rational[-100, 100; 1, 100]`.
pub fn wide_domain() -> RationalDomain {
    domain(-100, 100, 1, 100)
}

/// `Rational[n1, n2; d1, d2]`.
pub fn domain(n1: i64, n2: i64, d1: i64, d2: i64) -> RationalDomain {
    RationalDomain::new(interval(n1, n2), interval(d1, d2)).expect("a positive denominator bound")
}

/// The decimal `coefficient x 10^-scale`.
pub fn dec(coefficient: i64, scale: u32) -> Decimal {
    Decimal::new(Integer::from(coefficient), scale)
}

/// `Decimal[lo, hi; smin, smax; mode]`.
pub fn decimal_type(lo: i64, hi: i64, smin: u64, smax: u64, mode: RoundingMode) -> DecimalType {
    DecimalType::new(Integer::from(lo), Integer::from(hi), smin, smax, mode)
        .expect("a well-formed decimal type")
}

/// A rational literal of type `domain`.
pub fn rational_literal(body: &mut Body, value: Rational, domain: RationalDomain) -> NodeId {
    body.literal(Value::Rational(value), ValueType::Rational(domain))
}

/// A decimal literal of type `target`.
pub fn decimal_literal(body: &mut Body, value: Decimal, target: DecimalType) -> NodeId {
    body.literal(Value::Decimal(value), ValueType::Decimal(target))
}

/// `left operator right` over rationals, into `domain`.
pub fn rational_op(
    body: &mut Body,
    operator: ArithmeticOperator,
    left: NodeId,
    right: NodeId,
    domain: RationalDomain,
) -> NodeId {
    body.add(
        NodeKind::Rational {
            operator,
            left,
            right,
            domain: domain.clone(),
        },
        ValueType::Rational(domain),
    )
}

/// `-operand` over rationals, into `domain`.
pub fn rational_negate(body: &mut Body, operand: NodeId, domain: RationalDomain) -> NodeId {
    body.add(
        NodeKind::RationalNegate(operand, domain.clone()),
        ValueType::Rational(domain),
    )
}

/// Integer `left / right` producing a rational in `domain`.
pub fn divide(body: &mut Body, left: NodeId, right: NodeId, domain: RationalDomain) -> NodeId {
    body.add(
        NodeKind::Divide {
            left,
            right,
            domain: domain.clone(),
        },
        ValueType::Rational(domain),
    )
}

/// The rational a completed evaluation holds.
pub fn rational_result(evaluation: &Evaluation) -> Option<Rational> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Rational(value))) => Some(value.clone()),
        _ => None,
    }
}

/// The Boolean a completed evaluation holds.
pub fn bool_result(evaluation: &Evaluation) -> Option<bool> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(value))) => Some(*value),
        _ => None,
    }
}

/// The undefined reason of an undefined evaluation.
pub fn undefined(evaluation: &Evaluation) -> Option<Undefined> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Undefined(reason)) => Some(reason.clone()),
        _ => None,
    }
}

/// The incomplete record of an incomplete evaluation.
pub fn incomplete(evaluation: &Evaluation) -> Option<&Incomplete> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Incomplete(record)) => Some(record),
        _ => None,
    }
}

/// One charge: its point and the size amounts it carried, in the order
/// `integer_bits`, `decimal_digits`, `scale_expansion`, `unit_edges`,
/// `value_occurrences`.
#[derive(Debug, Eq, PartialEq)]
pub struct Row {
    pub point: ChargePoint,
    pub sizes: [Option<u64>; 5],
}

/// A charge of `point` carrying exactly the listed amounts.
pub fn row(
    point: ChargePoint,
    integer_bits: Option<u64>,
    decimal_digits: Option<u64>,
    scale_expansion: Option<u64>,
    unit_edges: Option<u64>,
    value_occurrences: Option<u64>,
) -> Row {
    Row {
        point,
        sizes: [
            integer_bits,
            decimal_digits,
            scale_expansion,
            unit_edges,
            value_occurrences,
        ],
    }
}

/// A charge carrying `integer_bits` and `value_occurrences` only.
pub fn bits_occ(point: ChargePoint, bits: u64, occ: u64) -> Row {
    row(point, Some(bits), None, None, None, Some(occ))
}

/// A charge carrying `integer_bits` only.
pub fn bits(point: ChargePoint, bits: u64) -> Row {
    row(point, Some(bits), None, None, None, None)
}

/// A charge carrying no size amount.
pub fn bare(point: ChargePoint) -> Row {
    row(point, None, None, None, None, None)
}

/// The admitted charges of `meter` as [`Row`]s.
pub fn rows(meter: &Meter) -> Vec<Row> {
    meter
        .admitted_charges()
        .iter()
        .map(|charge| Row {
            point: charge.point,
            sizes: [
                charge.integer_bits,
                charge.decimal_digits,
                charge.scale_expansion,
                charge.unit_edges,
                charge.value_occurrences,
            ],
        })
        .collect()
}

/// An `IntegerInterval` over machine integers.
pub fn range(low: i64, high: i64) -> IntegerInterval {
    interval(low, high)
}

/// `left operator right` over decimals, into `target`.
pub fn decimal_op(
    body: &mut Body,
    operator: ArithmeticOperator,
    left: NodeId,
    right: NodeId,
    target: DecimalType,
) -> NodeId {
    body.add(
        NodeKind::Decimal {
            operator,
            left,
            right,
            target: target.clone(),
        },
        ValueType::Decimal(target),
    )
}

/// `-operand` over decimals, into `target`.
pub fn decimal_negate(body: &mut Body, operand: NodeId, target: DecimalType) -> NodeId {
    body.add(
        NodeKind::DecimalNegate(operand, target.clone()),
        ValueType::Decimal(target),
    )
}

/// `convert<target>(operand)`.
pub fn convert_decimal(body: &mut Body, operand: NodeId, target: DecimalType) -> NodeId {
    body.add(
        NodeKind::ConvertDecimal(operand, target.clone()),
        ValueType::Decimal(target),
    )
}

/// The retained `(coefficient, scale)` of a completed decimal evaluation.
pub fn decimal_result(evaluation: &Evaluation) -> Option<(Integer, u32)> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Decimal(value))) => {
            let representation = value.representation();
            Some((representation.coefficient().clone(), representation.scale()))
        }
        _ => None,
    }
}

use filament_checked::node::OrderedKind;
use filament_exact::{FloatType, IeeeValue, IeeeWidth};

/// The binary64 type with strict `exact` rounding.
pub fn f64_type() -> ValueType {
    ValueType::Float(FloatType::exact(IeeeWidth::Binary64))
}

/// The binary32 type with strict `exact` rounding.
pub fn f32_type() -> ValueType {
    ValueType::Float(FloatType::exact(IeeeWidth::Binary32))
}

/// A binary64 literal.
pub fn f64_literal(body: &mut Body, value: f64) -> NodeId {
    body.literal(
        Value::Float(IeeeValue::binary64(value.to_bits())),
        f64_type(),
    )
}

/// A binary32 literal.
pub fn f32_literal(body: &mut Body, value: f32) -> NodeId {
    body.literal(
        Value::Float(IeeeValue::binary32(value.to_bits())),
        f32_type(),
    )
}

/// `left operator right` over binary64 under `mode`.
pub fn ieee_op(
    body: &mut Body,
    operator: ArithmeticOperator,
    mode: RoundingMode,
    left: NodeId,
    right: NodeId,
) -> NodeId {
    body.add(NodeKind::Ieee(operator, mode, left, right), f64_type())
}

/// `sqrt(operand)` over binary64 under `mode`.
pub fn ieee_sqrt(body: &mut Body, mode: RoundingMode, operand: NodeId) -> NodeId {
    body.add(NodeKind::IeeeSquareRoot(mode, operand), f64_type())
}

/// `numericEqual(left, right)`.
pub fn ieee_equal(body: &mut Body, left: NodeId, right: NodeId) -> NodeId {
    body.add(
        NodeKind::IeeeNumericEquality(left, right),
        ValueType::Boolean,
    )
}

/// `totalOrder(left, right)`.
pub fn ieee_total_order(body: &mut Body, left: NodeId, right: NodeId) -> NodeId {
    body.add(
        NodeKind::IeeeTotalOrder(OrderedKind::Float, left, right),
        ValueType::Boolean,
    )
}

/// `bitIdentical(left, right)`.
pub fn ieee_bit_identical(body: &mut Body, left: NodeId, right: NodeId) -> NodeId {
    body.add(NodeKind::IeeeBitIdentical(left, right), ValueType::Boolean)
}

/// The float a completed evaluation holds.
pub fn float_result(evaluation: &Evaluation) -> Option<IeeeValue> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Float(value))) => Some(*value),
        _ => None,
    }
}

/// Convert an IEEE operand to a rational of `domain`.
pub fn ieee_to_rational(body: &mut Body, operand: NodeId, domain: RationalDomain) -> NodeId {
    body.add(
        NodeKind::IeeeToRational(operand, domain.clone()),
        ValueType::Rational(domain),
    )
}

use std::collections::BTreeMap;

use filament_exact::{Quantity, UnitId};
use filament_semantic_value::declaration::TypeEnvironment;
use filament_semantic_value::quantity::UnitTable;
use filament_semantic_value::unit::{DimensionNode, NominalDeclaration, UnitGraph, UnitNode};

use super::term::key;

/// The unit `s`, the canonical root of the base dimension `T`.
pub fn second() -> UnitId {
    UnitId::declared(key(11))
}

/// The unit `ms`, with `1 ms = 1/1000 s`.
pub fn millisecond() -> UnitId {
    UnitId::declared(key(12))
}

/// A type environment whose unit table holds `s` and `ms`.
pub fn unit_types() -> TypeEnvironment {
    let dimensions = BTreeMap::from([(
        key(10),
        DimensionNode::checked(vec![], NominalDeclaration::default()).expect("a base dimension"),
    )]);
    let units = BTreeMap::from([
        (
            key(11),
            UnitNode::checked(
                key(10),
                None,
                rat(1, 1),
                rat(0, 1),
                NominalDeclaration::default(),
            )
            .expect("the root unit"),
        ),
        (
            key(12),
            UnitNode::checked(
                key(10),
                Some(key(11)),
                rat(1, 1000),
                rat(0, 1),
                NominalDeclaration::default(),
            )
            .expect("the millisecond"),
        ),
    ]);
    let graph = UnitGraph::from_checked_nodes(&dimensions, &units).expect("an admitted graph");
    TypeEnvironment::default().with_units(UnitTable::declared(&graph))
}

/// A quantity literal `n/d` in `unit`.
pub fn quantity_literal(body: &mut Body, n: i64, d: i64, unit: UnitId) -> NodeId {
    body.literal(
        Value::Quantity(Quantity::new(rat(n, d), unit.clone())),
        ValueType::Quantity(unit),
    )
}

/// A quantity node of `kind`, typed in `unit`.
pub fn quantity_node(body: &mut Body, kind: NodeKind<NodeId>, unit: UnitId) -> NodeId {
    body.add(kind, ValueType::Quantity(unit))
}

/// The quantity a completed evaluation holds.
pub fn quantity_result(evaluation: &Evaluation) -> Option<Quantity> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Quantity(value))) => Some(value.clone()),
        _ => None,
    }
}

use filament_semantic_value::declaration::EqualityOperand;

/// `convert<target>(operand)` where `operand` has static type `source`.
pub fn convert_scalar(
    body: &mut Body,
    operand: NodeId,
    source: ValueType,
    target: ValueType,
) -> NodeId {
    body.add(
        NodeKind::ConvertScalar(EqualityOperand::converted(source, target.clone()), operand),
        target,
    )
}

/// The integer a completed evaluation holds.
pub fn int_result(evaluation: &Evaluation) -> Option<Integer> {
    match &evaluation.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(value))) => Some(value.clone()),
        _ => None,
    }
}
