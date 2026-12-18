// SPDX-License-Identifier: AGPL-3.0-or-later
//! Numeric nodes (S3): rational, decimal, IEEE, quantity and conversions.
//!
//! Every node evaluates its operands left to right, then makes one kernel
//! call that charges at its own points (`rational-arithmetic.*`, `decimal.*`,
//! `ieee.*`, `unit.*`): the interpreter adds no charge of its own except where
//! the kernel has no operation (quantity scaling, scalar conversion), which
//! follow the unit and decimal schedules of `filament.value.accounting/v1`.
//!
//! `ConvertText` (FR-478) is not handled here: no kernel reads text as a
//! number, so the coverage scan reports it as typed `Unsupported`.

use alloc::boxed::Box;
use alloc::vec::Vec;

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_exact::{
    compare_ieee, compare_ieee_v2, evaluate_decimal, evaluate_decimal_v2, evaluate_ieee,
    evaluate_ieee_v2, evaluate_rational_arithmetic, ieee_to_exact,
    power_of_ten_bits, rational_arithmetic_bits, sbits, sdigits, ArithmeticOperator, Charge,
    ChargePoint, Decimal, DecimalOperation, DecimalResult, DecimalType, DecimalV2Error,
    IeeeComparison, IeeeV2Error,
    IeeeOperation, IeeeResult, IeeeValue, Integer, LimitKind, Outcome, Quantity, Rational,
    RationalArithmetic, Refusal, RoundingMode, Undefined, Value, ValueType,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use filament_semantic_value::quantity::{
    convert_quantity, evaluate_quantity, ConvertedValue, QuantityOperation, QuantityTarget,
    UnitQuantity, UnitTable,
};

use super::machine::{fault, map_outcome, stop, Flow, Machine};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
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
        | NodeKind::ConvertScalar(..) => true,
        NodeKind::ConvertText(..)
        | NodeKind::Literal(..)
        | NodeKind::Local(..)
        | NodeKind::Coerce(..)
        | NodeKind::If { .. }
        | NodeKind::Connective(..)
        | NodeKind::Not(..)
        | NodeKind::Call { .. }
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(..)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::Record { .. }
        | NodeKind::OptionSome(..)
        | NodeKind::Let { .. }
        | NodeKind::Field { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Value(..)
        | NodeKind::Present(..)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Collection { .. }
        | NodeKind::Map { .. }
        | NodeKind::ConvertCollection { .. }
        | NodeKind::Query { .. }
        | NodeKind::Flatten(..)
        | NodeKind::Fold { .. }
        | NodeKind::Size(..)
        | NodeKind::Contains(..)
        | NodeKind::BytesLength(..)
        | NodeKind::BytesConcat(..)
        | NodeKind::DropFirst(..)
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
        | NodeKind::Pre(..)
        | NodeKind::NamedPopulation { .. }
        | NodeKind::PopulationObjects { .. }
        | NodeKind::History { .. } => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Divide { .. } => "divide",
        NodeKind::Rational { .. } => "rational",
        NodeKind::RationalNegate(..) => "rational_negate",
        NodeKind::Decimal { .. } => "decimal",
        NodeKind::DecimalNegate(..) => "decimal_negate",
        NodeKind::ConvertDecimal(..) => "convert_decimal",
        NodeKind::Ieee(..) => "ieee",
        NodeKind::IeeeSquareRoot(..) => "ieee_square_root",
        NodeKind::IeeeFloat32Fma(..) | NodeKind::IeeeFloat64Fma(..) => "ieee_fma",
        NodeKind::IeeeNumericEquality(..) => "ieee_numeric_equality",
        NodeKind::IeeeTotalOrder(..) => "ieee_total_order",
        NodeKind::IeeeBitIdentical(..) => "ieee_bit_identical",
        NodeKind::IeeeToRational(..) => "ieee_to_rational",
        NodeKind::Quantity(..) => "quantity",
        NodeKind::QuantityScale { .. } => "quantity_scale",
        NodeKind::QuantityScaleDiv { .. } => "quantity_scale_div",
        NodeKind::QuantityNegate(_) => "quantity_negate",
        NodeKind::QuantityPower(..) => "quantity_power",
        NodeKind::ConvertScalar(..) => "convert_scalar",
        NodeKind::ConvertText(..) => "convert_text",
        NodeKind::Literal(..)
        | NodeKind::Local(..)
        | NodeKind::Coerce(..)
        | NodeKind::If { .. }
        | NodeKind::Connective(..)
        | NodeKind::Not(..)
        | NodeKind::Call { .. }
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(..)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::Record { .. }
        | NodeKind::OptionSome(..)
        | NodeKind::Let { .. }
        | NodeKind::Field { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Value(..)
        | NodeKind::Present(..)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Collection { .. }
        | NodeKind::Map { .. }
        | NodeKind::ConvertCollection { .. }
        | NodeKind::Query { .. }
        | NodeKind::Flatten(..)
        | NodeKind::Fold { .. }
        | NodeKind::Size(..)
        | NodeKind::Contains(..)
        | NodeKind::BytesLength(..)
        | NodeKind::BytesConcat(..)
        | NodeKind::DropFirst(..)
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
        | NodeKind::Pre(..)
        | NodeKind::NamedPopulation { .. }
        | NodeKind::PopulationObjects { .. }
        | NodeKind::History { .. } => "not-numeric",
    }
}

fn rational(value: &Value) -> Result<&Rational, InternalFault> {
    match value {
        Value::Rational(rational) => Ok(rational),
        _ => Err(fault("operand-not-rational")),
    }
}

/// The rational operation `operator` over `left` and `right`.
fn rational_operation<'a>(
    operator: ArithmeticOperator,
    left: &'a Rational,
    right: &'a Rational,
) -> RationalArithmetic<'a> {
    match operator {
        ArithmeticOperator::Add => RationalArithmetic::Add(left, right),
        ArithmeticOperator::Subtract => RationalArithmetic::Subtract(left, right),
        ArithmeticOperator::Multiply => RationalArithmetic::Multiply(left, right),
        ArithmeticOperator::Divide => RationalArithmetic::Divide(left, right),
    }
}

/// The decimal operation `operator` over `left` and `right`.
fn decimal_operation<'a>(
    operator: ArithmeticOperator,
    left: &'a Decimal,
    right: &'a Decimal,
) -> DecimalOperation<'a> {
    match operator {
        ArithmeticOperator::Add => DecimalOperation::Add(left, right),
        ArithmeticOperator::Subtract => DecimalOperation::Subtract(left, right),
        ArithmeticOperator::Multiply => DecimalOperation::Multiply(left, right),
        ArithmeticOperator::Divide => DecimalOperation::Divide(left, right),
    }
}

fn decimal(value: &Value) -> Result<&Decimal, InternalFault> {
    match value {
        Value::Decimal(decimal) => Ok(decimal),
        _ => Err(fault("operand-not-decimal")),
    }
}

/// Finish `node` with a decimal kernel outcome: a completed value is pushed
/// and its loss, when the operation rounded, is recorded at `node`.
fn finish_decimal(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    outcome: Outcome<DecimalResult>,
) -> Flow {
    let outcome = match outcome {
        Outcome::Completed(result) => {
            if let Some(loss) = result.loss() {
                machine.state.losses.push(LocatedLoss {
                    location: node.location().clone(),
                    loss: ValueLoss::Decimal(loss.clone()),
                });
            }
            Outcome::Completed(Value::Decimal(result.value().clone()))
        }
        Outcome::Undefined(reason) => Outcome::Undefined(reason),
        Outcome::Refused(reason) => Outcome::Refused(reason),
        Outcome::Incomplete(record) => Outcome::Incomplete(record),
    };
    machine.finish(node, outcome)
}

fn decimal_v2(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    operation: DecimalOperation<'_>,
    target: &DecimalType,
) -> Result<Flow, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let next = machine.next_pending(ordinal)?;
    match evaluate_decimal_v2(operation, target, machine.cursor, next) {
        Ok(outcome) => Ok(finish_decimal(machine, node, outcome)),
        Err(DecimalV2Error::Preflight(stop)) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        Err(DecimalV2Error::Admission(result)) => {
            match super::machine::stop_from_admission(result, machine.cursor) {
                Ok(()) => Err(fault("decimal-admission-unexpectedly-granted")),
                Err(stop) => Ok(Flow::AccountingStop(Box::new(stop))),
            }
        }
        Err(DecimalV2Error::ScheduleOpen) => Err(fault("decimal-v2-schedule-open")),
        Err(DecimalV2Error::SizeOverflow) => Err(fault("decimal-v2-size-overflow")),
    }
}

/// An integer `n` converted into `target` at its minimum scale `s1`, retained
/// as `(n x 10^s1, s1)`: `decimal.operands` on `n`, then
/// `decimal.scale-expansion` and `decimal.arithmetic` both at `sbits(n, s1)`
/// and `sdigits(n, s1)`, target membership, and `decimal.result-retain` at
/// the same sizes. There is no rounding step.
fn integer_to_decimal(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    n: &Integer,
    target: &DecimalType,
) -> Flow {
    let scale = u64::from(target.min_scale());
    let operands = Charge::new(ChargePoint::DecimalOperands)
        .size(LimitKind::IntegerBits, n.magnitude_bits())
        .exact_size(LimitKind::DecimalDigits, sdigits(n, 0))
        .size(LimitKind::ValueOccurrences, 1);
    let (bits, digits) = (sbits(n, scale), sdigits(n, scale));
    let expansion = Charge::new(ChargePoint::DecimalScaleExpansion)
        .size(LimitKind::ScaleExpansion, scale)
        .exact_size(LimitKind::IntegerBits, bits.clone())
        .exact_size(LimitKind::DecimalDigits, digits.clone());
    let arithmetic = Charge::new(ChargePoint::DecimalArithmetic)
        .exact_size(LimitKind::IntegerBits, bits.clone())
        .exact_size(LimitKind::DecimalDigits, digits.clone());
    for charge in [operands, expansion, arithmetic] {
        if let Err(denied) = machine.meter.charge(charge) {
            return stop(node, Outcome::Incomplete(denied));
        }
    }
    let value = Decimal::new(n.mul(&Integer::power_of_ten(scale)), target.min_scale());
    if !target.contains(&value) {
        return stop(
            node,
            Outcome::Refused(Refusal::DecimalOutOfDomain {
                target: Box::new(target.clone()),
            }),
        );
    }
    let retain = Charge::new(ChargePoint::DecimalResultRetain)
        .size(LimitKind::ScaleExpansion, scale)
        .exact_size(LimitKind::IntegerBits, bits)
        .exact_size(LimitKind::DecimalDigits, digits)
        .size(LimitKind::ValueOccurrences, 1)
        .results(1);
    if let Err(denied) = machine.meter.charge(retain) {
        return stop(node, Outcome::Incomplete(denied));
    }
    machine.push(Value::Decimal(value));
    Flow::Continue
}

fn float(value: &Value) -> Result<IeeeValue, InternalFault> {
    match value {
        Value::Float(float) => Ok(*float),
        _ => Err(fault("operand-not-float")),
    }
}

/// The IEEE operation `operator` over `left` and `right`.
fn ieee_operation(
    operator: ArithmeticOperator,
    left: IeeeValue,
    right: IeeeValue,
) -> IeeeOperation {
    match operator {
        ArithmeticOperator::Add => IeeeOperation::Add(left, right),
        ArithmeticOperator::Subtract => IeeeOperation::Subtract(left, right),
        ArithmeticOperator::Multiply => IeeeOperation::Multiply(left, right),
        ArithmeticOperator::Divide => IeeeOperation::Divide(left, right),
    }
}

/// Finish `node` with an IEEE operation outcome: the bit pattern is pushed
/// and a non-empty flag set is recorded as a loss at `node`.
fn finish_ieee(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    outcome: Outcome<IeeeResult>,
) -> Flow {
    let outcome = match outcome {
        Outcome::Completed(result) => {
            if !result.flags().is_empty() {
                machine.state.losses.push(LocatedLoss {
                    location: node.location().clone(),
                    loss: ValueLoss::IeeeFlags(result.flags()),
                });
            }
            Outcome::Completed(Value::Float(result.value()))
        }
        Outcome::Undefined(reason) => Outcome::Undefined(reason),
        Outcome::Refused(reason) => Outcome::Refused(reason),
        Outcome::Incomplete(record) => Outcome::Incomplete(record),
    };
    machine.finish(node, outcome)
}

/// One IEEE arithmetic node over already-popped float operands.
fn ieee_arithmetic(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    operation: IeeeOperation,
    rounding: RoundingMode,
) -> Result<Flow, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let next = machine.next_pending(ordinal)?;
    match evaluate_ieee_v2(operation, rounding, machine.cursor, next) {
        Err(error) => ieee_stop(machine, error),
        Ok(Err(_)) => Err(fault("ieee-operands-ill-typed")),
        Ok(Ok(outcome)) => Ok(finish_ieee(machine, node, outcome)),
    }
}

/// One IEEE comparison node over two popped float operands.
fn ieee_comparison(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    comparison: IeeeComparison,
) -> Result<Flow, InternalFault> {
    let operands = machine.pop_many(2)?;
    let (left, right) = (float(&operands[0])?, float(&operands[1])?);
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let next = machine.next_pending(ordinal)?;
    match compare_ieee_v2(comparison, left, right, machine.cursor, next) {
        Err(error) => ieee_stop(machine, error),
        Ok(Err(_)) => Err(fault("ieee-operands-ill-typed")),
        Ok(Ok(outcome)) => Ok(machine.finish(node, map_outcome(outcome, Value::Boolean))),
    }
}

fn ieee_stop(machine: &mut Machine<'_, '_>, error: IeeeV2Error) -> Result<Flow, InternalFault> {
    let stop = match error {
        IeeeV2Error::Preflight(stopped) => {
            super::machine::stop_from_preflight(stopped, machine.cursor)
        }
        IeeeV2Error::Admission(result) => match super::machine::stop_from_admission(
            result,
            machine.cursor,
        ) {
            Ok(()) => return Err(fault("ieee-admission-unexpectedly-granted")),
            Err(stop) => stop,
        },
        IeeeV2Error::CancellationObserved => {
            let Some(cancelled) = machine.cursor.observe_cancellation() else {
                return Err(fault("ieee-cancellation-without-cursor-record"));
            };
            crate::accounting::AccountingStop::cancelled(cancelled)
        }
        IeeeV2Error::Kernel(_) => return Err(fault("ieee-kernel-failure")),
    };
    Ok(Flow::AccountingStop(Box::new(stop)))
}

fn quantity(value: &Value) -> Result<&Quantity, InternalFault> {
    match value {
        Value::Quantity(quantity) => Ok(quantity),
        _ => Err(fault("operand-not-quantity")),
    }
}

/// An exact number as the rational that scales a quantity.
fn exact_factor(value: &Value) -> Result<Rational, InternalFault> {
    match value {
        Value::Integer(integer) => Ok(Rational::from_integer(integer.clone())),
        Value::Rational(rational) => Ok(rational.clone()),
        Value::Decimal(decimal) => Ok(decimal.representation().to_rational()),
        _ => Err(fault("scale-factor-not-exact")),
    }
}

/// One quantity operation over popped operands, through the unit table the
/// package's type environment holds.
fn quantity_operation<'m, 'o>(
    machine: &mut Machine<'m, '_>,
    node: CheckedNode<'_>,
    operands: &'o [Value],
    build: impl FnOnce(&[UnitQuantity<'o>]) -> QuantityOperation<'o>,
) -> Result<Flow, InternalFault>
where
    'm: 'o,
{
    let table: &'o UnitTable = machine.unit.scope.types().units();
    let mut resolved = Vec::with_capacity(operands.len());
    for operand in operands {
        let Value::Quantity(quantity) = operand else {
            resolved.push(None);
            continue;
        };
        resolved.push(table.resolve(quantity));
    }
    let resolved = resolved
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| fault("quantity-unit-unresolved"))?;
    let operation = build(&resolved);
    let outcome = evaluate_quantity(operation, machine.meter)
        .map_err(|_| fault("quantity-operation-ill-typed"))?;
    Ok(machine.finish(node, map_outcome(outcome, Value::Quantity)))
}

/// `q * n` and `q / n`: one `unit.identity-read` of the quantity, the zero
/// divisor (undefined) for `q / n`, one `unit.rational-arithmetic` sized as
/// the `rational-arithmetic.arithmetic` row for the operation on the quantity's
/// value and the factor, and `unit.result-retain`; no edge and no
/// `unit.target-domain` (FR-142 "Quantity scaling").
fn scale_quantity(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    operands: &[Value],
    divide: bool,
) -> Result<Flow, InternalFault> {
    let source = quantity(&operands[0])?;
    let factor = exact_factor(&operands[1])?;
    let magnitude = source.magnitude();
    let read = Charge::new(ChargePoint::UnitIdentityRead)
        .size(LimitKind::ValueOccurrences, 1)
        .size(LimitKind::IntegerBits, magnitude.max_part_bits());
    if let Err(denied) = machine.meter.charge(read) {
        return Ok(stop(node, Outcome::Incomplete(denied)));
    }
    if divide && factor.is_zero() {
        return Ok(stop(node, Outcome::Undefined(Undefined::DivisionByZero)));
    }
    let operation = if divide {
        RationalArithmetic::Divide(magnitude, &factor)
    } else {
        RationalArithmetic::Multiply(magnitude, &factor)
    };
    let event = Charge::new(ChargePoint::UnitRationalArithmetic)
        .exact_size(LimitKind::IntegerBits, rational_arithmetic_bits(operation));
    if let Err(denied) = machine.meter.charge(event) {
        return Ok(stop(node, Outcome::Incomplete(denied)));
    }
    let scaled = if divide {
        magnitude
            .div(&factor)
            .ok_or_else(|| fault("scale-division-by-zero-after-check"))?
    } else {
        magnitude.mul(&factor)
    };
    let retain = Charge::new(ChargePoint::UnitResultRetain)
        .size(LimitKind::ValueOccurrences, 1)
        .results(1);
    if let Err(denied) = machine.meter.charge(retain) {
        return Ok(stop(node, Outcome::Incomplete(denied)));
    }
    machine.push(Value::Quantity(Quantity::new(
        scaled,
        source.unit().clone(),
    )));
    Ok(Flow::Continue)
}

/// A decimal `(c, s)` converted to the exact rational `c / 10^s`:
/// `decimal.operands` on `c`, `decimal.scale-expansion` at `s` with
/// `bits(10^s)`, `decimal.arithmetic` at `max(bits(c), bits(10^s))` and
/// `max(digits(c), s + 1)`, and `decimal.result-retain` at `maxparts` of the
/// reduced rational. There is no rounding step.
fn decimal_to_rational(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    source: &Decimal,
) -> Flow {
    let representation = source.representation();
    let coefficient = representation.coefficient();
    let scale = u64::from(representation.scale());
    let digits = sdigits(coefficient, 0);
    let power_bits = power_of_ten_bits(scale);
    let operands = Charge::new(ChargePoint::DecimalOperands)
        .size(LimitKind::IntegerBits, coefficient.magnitude_bits())
        .exact_size(LimitKind::DecimalDigits, digits.clone())
        .size(LimitKind::ValueOccurrences, 1);
    let expansion = Charge::new(ChargePoint::DecimalScaleExpansion)
        .size(LimitKind::ScaleExpansion, scale)
        .exact_size(LimitKind::IntegerBits, power_bits.clone());
    let bits = Integer::from(coefficient.magnitude_bits()).max(power_bits);
    let scale_digits = Integer::from(scale).add(&Integer::one());
    let arithmetic = Charge::new(ChargePoint::DecimalArithmetic)
        .exact_size(LimitKind::IntegerBits, bits)
        .exact_size(LimitKind::DecimalDigits, digits.max(scale_digits));
    for charge in [operands, expansion, arithmetic] {
        if let Err(denied) = machine.meter.charge(charge) {
            return stop(node, Outcome::Incomplete(denied));
        }
    }
    let rational = representation.to_rational();
    let retain = Charge::new(ChargePoint::DecimalResultRetain)
        .size(LimitKind::IntegerBits, rational.max_part_bits())
        .size(LimitKind::ValueOccurrences, 1)
        .results(1);
    if let Err(denied) = machine.meter.charge(retain) {
        return stop(node, Outcome::Incomplete(denied));
    }
    machine.push(Value::Rational(rational));
    Flow::Continue
}

/// An explicit scalar conversion (`convert<T>(e)` inside an equality, FR-149):
/// the value converts only along the admitted relations, and the converted
/// value must be a member of the target.
fn convert_scalar(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    source_type: &ValueType,
    target: Option<&ValueType>,
    value: Value,
) -> Result<Flow, InternalFault> {
    let Some(target) = target else {
        machine.push(value);
        return Ok(Flow::Continue);
    };
    let converted = if source_type == target {
        value
    } else {
        match (target, value) {
            (ValueType::Integer | ValueType::Int(_), Value::Integer(integer)) => {
                Value::Integer(integer)
            }
            (ValueType::Rational(_), Value::Rational(rational)) => Value::Rational(rational),
            (ValueType::Rational(_), Value::Integer(integer)) => {
                Value::Rational(Rational::from_integer(integer))
            }
            (ValueType::Integer | ValueType::Int(_), Value::Rational(rational))
                if rational.is_integer() =>
            {
                Value::Integer(rational.numerator().clone())
            }
            (ValueType::Decimal(target), Value::Integer(integer)) => {
                return Ok(integer_to_decimal(machine, node, &integer, target));
            }
            (ValueType::Decimal(target), Value::Rational(rational)) if rational.is_integer() => {
                return Ok(integer_to_decimal(
                    machine,
                    node,
                    rational.numerator(),
                    target,
                ));
            }
            (ValueType::Rational(_), Value::Decimal(decimal)) => {
                return Ok(decimal_to_rational(machine, node, &decimal));
            }
            (ValueType::Decimal(target), Value::Decimal(decimal)) => {
                let outcome =
                    evaluate_decimal(DecimalOperation::Round(&decimal), target, machine.meter);
                return Ok(finish_decimal(machine, node, outcome));
            }
            (ValueType::Integer | ValueType::Int(_), Value::Decimal(decimal)) => {
                let normalized = decimal.normalized();
                if normalized.scale() != 0 {
                    return Err(fault("convert-non-integral-decimal"));
                }
                Value::Integer(normalized.coefficient().clone())
            }
            (ValueType::Quantity(id), Value::Quantity(quantity)) => {
                let table = machine.unit.scope.types().units();
                let (Some(source), Some(unit)) = (table.resolve(&quantity), table.get(id.clone()))
                else {
                    return Err(fault("convert-quantity-unit-unresolved"));
                };
                let outcome = convert_quantity(source, unit, &QuantityTarget::Exact, machine.meter)
                    .map_err(|_| fault("convert-quantity-ill-typed"))?;
                let outcome = match outcome {
                    Outcome::Completed(conversion) => match conversion.value() {
                        ConvertedValue::Exact(exact) => Outcome::Completed(Value::Quantity(
                            Quantity::new(exact.clone(), id.clone()),
                        )),
                        _ => return Err(fault("convert-quantity-not-exact")),
                    },
                    Outcome::Undefined(reason) => Outcome::Undefined(reason),
                    Outcome::Refused(reason) => Outcome::Refused(reason),
                    Outcome::Incomplete(record) => Outcome::Incomplete(record),
                };
                return Ok(machine.finish(node, outcome));
            }
            _ => return Err(fault("convert-shape-mismatch")),
        }
    };
    if !target.admits(&converted) {
        return Err(fault("converted-value-not-admitted"));
    }
    machine.push(converted);
    Ok(Flow::Continue)
}

/// Run one step of `node` at `phase`.
///
/// Phase 0 enters the node and schedules its operands; phase 1 makes the one
/// kernel call over the operand values. The coverage scan refuses a kind that
/// [`handles`] does not accept before any charge, so no other kind arrives.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn step(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    if phase == 0 {
        let operands = node.children();
        machine.schedule_operands(node.id(), 1, &operands);
        return Ok(Flow::Continue);
    }
    match node.kind() {
        NodeKind::Divide { domain, .. } => {
            let operands = machine.pop_many(2)?;
            let (Value::Integer(left), Value::Integer(right)) = (&operands[0], &operands[1]) else {
                return Err(fault("divide-operand-not-integer"));
            };
            let left = Rational::from_integer(left.clone());
            let right = Rational::from_integer(right.clone());
            let outcome = evaluate_rational_arithmetic(
                RationalArithmetic::Divide(&left, &right),
                Some(domain),
                machine.meter,
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Rational)))
        }
        NodeKind::Rational {
            operator, domain, ..
        } => {
            let operands = machine.pop_many(2)?;
            let (left, right) = (rational(&operands[0])?, rational(&operands[1])?);
            let outcome = evaluate_rational_arithmetic(
                rational_operation(*operator, left, right),
                Some(domain),
                machine.meter,
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Rational)))
        }
        NodeKind::RationalNegate(_, domain) => {
            let operands = machine.pop_many(1)?;
            let outcome = evaluate_rational_arithmetic(
                RationalArithmetic::Negate(rational(&operands[0])?),
                Some(domain),
                machine.meter,
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Rational)))
        }
        NodeKind::Decimal {
            operator, target, ..
        } => {
            let operands = machine.pop_many(2)?;
            let (left, right) = (decimal(&operands[0])?, decimal(&operands[1])?);
            decimal_v2(machine, node, decimal_operation(*operator, left, right), target)
        }
        NodeKind::DecimalNegate(_, target) => {
            let operands = machine.pop_many(1)?;
            decimal_v2(
                machine,
                node,
                DecimalOperation::Negate(decimal(&operands[0])?),
                target,
            )
        }
        NodeKind::ConvertDecimal(operand, target) => {
            let operands = machine.pop_many(1)?;
            match &operands[0] {
                Value::Decimal(source) => {
                    decimal_v2(machine, node, DecimalOperation::Round(source), target)
                }
                Value::Integer(n) => Ok(integer_to_decimal(machine, node, n, target)),
                Value::Rational(source) => {
                    // A `Rational[..; d, 1]` source is the integer it holds; any wider
                    // denominator bound is decimal division of `(n, 0)` by `(d, 0)`.
                    let integral = match node.at(*operand).value_type() {
                        ValueType::Rational(domain) => {
                            domain.denominator().upper() <= &Integer::one()
                        }
                        _ => false,
                    };
                    if integral {
                        Ok(integer_to_decimal(
                            machine,
                            node,
                            source.numerator(),
                            target,
                        ))
                    } else {
                        let numerator = Decimal::new(source.numerator().clone(), 0);
                        let denominator = Decimal::new(source.denominator().clone(), 0);
                        let outcome = evaluate_decimal(
                            DecimalOperation::Divide(&numerator, &denominator),
                            target,
                            machine.meter,
                        );
                        Ok(finish_decimal(machine, node, outcome))
                    }
                }
                _ => Err(fault("convert-decimal-operand-not-exact")),
            }
        }
        NodeKind::Ieee(operator, rounding, ..) => {
            let operands = machine.pop_many(2)?;
            let operation = ieee_operation(*operator, float(&operands[0])?, float(&operands[1])?);
            ieee_arithmetic(machine, node, operation, *rounding)
        }
        NodeKind::IeeeSquareRoot(rounding, _) => {
            let operands = machine.pop_many(1)?;
            let operation = IeeeOperation::SquareRoot(float(&operands[0])?);
            ieee_arithmetic(machine, node, operation, *rounding)
        }
        NodeKind::IeeeFloat32Fma(rounding, ..) | NodeKind::IeeeFloat64Fma(rounding, ..) => {
            let operands = machine.pop_many(3)?;
            let operation = IeeeOperation::FusedMultiplyAdd(
                float(&operands[0])?,
                float(&operands[1])?,
                float(&operands[2])?,
            );
            ieee_arithmetic(machine, node, operation, *rounding)
        }
        NodeKind::IeeeNumericEquality(..) => {
            ieee_comparison(machine, node, IeeeComparison::NumericEqual)
        }
        NodeKind::IeeeTotalOrder(..) => ieee_comparison(machine, node, IeeeComparison::TotalOrder),
        NodeKind::IeeeBitIdentical(..) => {
            ieee_comparison(machine, node, IeeeComparison::BitIdentical)
        }
        NodeKind::IeeeToRational(_, domain) => {
            let operands = machine.pop_many(1)?;
            let outcome = ieee_to_exact(float(&operands[0])?, domain, machine.meter);
            let outcome = match outcome {
                Outcome::Completed(exact) => {
                    if let Some(loss) = exact.loss() {
                        machine.state.losses.push(LocatedLoss {
                            location: node.location().clone(),
                            loss: ValueLoss::IeeeExact(loss),
                        });
                    }
                    Outcome::Completed(Value::Rational(exact.value().clone()))
                }
                Outcome::Undefined(reason) => Outcome::Undefined(reason),
                Outcome::Refused(reason) => Outcome::Refused(reason),
                Outcome::Incomplete(record) => Outcome::Incomplete(record),
            };
            Ok(machine.finish(node, outcome))
        }
        NodeKind::Quantity(operator, ..) => {
            let operands = machine.pop_many(2)?;
            let operator = *operator;
            quantity_operation(machine, node, &operands, |resolved| {
                let (left, right) = (resolved[0], resolved[1]);
                match operator {
                    ArithmeticOperator::Add => QuantityOperation::Add(left, right),
                    ArithmeticOperator::Subtract => QuantityOperation::Subtract(left, right),
                    ArithmeticOperator::Multiply => QuantityOperation::Multiply(left, right),
                    ArithmeticOperator::Divide => QuantityOperation::Divide(left, right),
                }
            })
        }
        NodeKind::QuantityNegate(_) => {
            let operands = machine.pop_many(1)?;
            quantity_operation(machine, node, &operands, |resolved| {
                QuantityOperation::Negate(resolved[0])
            })
        }
        NodeKind::QuantityPower(..) => {
            let mut operands = machine.pop_many(2)?;
            let exponent = operands.pop().ok_or_else(|| fault("value-stack-empty"))?;
            let Value::Integer(exponent) = exponent else {
                return Err(fault("power-exponent-not-integer"));
            };
            quantity_operation(machine, node, &operands, |resolved| {
                QuantityOperation::Power(resolved[0], &exponent)
            })
        }
        NodeKind::QuantityScale { .. } => {
            let operands = machine.pop_many(2)?;
            scale_quantity(machine, node, &operands, false)
        }
        NodeKind::QuantityScaleDiv { .. } => {
            let operands = machine.pop_many(2)?;
            scale_quantity(machine, node, &operands, true)
        }
        NodeKind::ConvertScalar(operand, child) => {
            let value = machine.pop()?;
            let source_type = node.at(*child).value_type();
            convert_scalar(machine, node, source_type, operand.target(), value)
        }
        _ => Err(fault("unreachable-family")),
    }
}
