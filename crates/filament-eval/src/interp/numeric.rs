// SPDX-License-Identifier: AGPL-3.0-or-later
//! Numeric nodes (S3): rational, decimal, IEEE, quantity and conversions.
//!
//! Every node evaluates its operands left to right, then makes one bounded
//! kernel call under the execution's bounds.
//!
//! `ConvertText` (FR-478) is not handled here: no kernel reads text as a
//! number, so the coverage scan reports it as typed `Unsupported`.

use alloc::vec::Vec;

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_exact::{
    compare_ieee, evaluate_decimal, evaluate_ieee, evaluate_rational_arithmetic, ieee_to_exact,
    ArithmeticOperator, Bounds, Decimal, DecimalOperation, DecimalResult, DecimalType,
    IeeeComparison, IeeeOperation, IeeeResult, IeeeValue, Integer, Outcome, Quantity, Rational,
    RationalArithmetic, RoundingMode, Stop, StorageBudget, Value, ValueType,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use filament_semantic_value::quantity::{
    convert_quantity, evaluate_quantity, ConvertedValue, QuantityFactor, QuantityOperation,
    QuantityTarget, UnitQuantity, UnitTable,
};

use super::machine::{fault, map_outcome, or_stop, Flow, Machine};
use crate::exec::Exec;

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
) -> Result<Flow, InternalFault> {
    let result = match outcome {
        Outcome::Completed(result) => result,
        Outcome::Stopped(reason) => return Ok(machine.finish(node, Outcome::Stopped(reason))),
    };
    // The kernel keeps a decimal loss record only inside its result and exports
    // no owned copy, so a rounded result has no record to report yet.
    if result.loss().is_some() {
        return Err(fault("decimal-loss-not-recordable"));
    }
    let value = or_stop!(
        machine,
        node,
        result
            .value()
            .checked_copy(machine.exec.bounds(), machine.exec.builder())
    );
    Ok(machine.finish(node, Outcome::Completed(Value::Decimal(value))))
}

/// The decimal `(n, 0)` of an integer, copied under the execution's bounds.
fn decimal_of(n: &Integer, exec: &Exec<'_>) -> Result<Decimal, Stop> {
    let coefficient = n.checked_copy(exec.bounds(), exec.builder())?;
    Decimal::from_coefficient(coefficient, 0, exec.bounds(), exec.builder())
}

/// An integer `n` converted into `target` at its minimum scale, with no
/// rounding step: the kernel places `(n, 0)` in the target and refuses a
/// coefficient outside its domain.
fn integer_to_decimal(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    n: &Integer,
    target: &DecimalType,
) -> Result<Flow, InternalFault> {
    let coefficient = or_stop!(
        machine,
        node,
        n.checked_copy(machine.exec.bounds(), machine.exec.builder())
    );
    let source = or_stop!(
        machine,
        node,
        Decimal::from_coefficient(
            coefficient,
            0,
            machine.exec.bounds(),
            machine.exec.builder()
        )
    );
    let outcome = evaluate_decimal(
        DecimalOperation::Round(&source),
        target,
        machine.exec.bounds(),
        machine.exec.builder(),
    );
    finish_decimal(machine, node, outcome)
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
                machine.push_loss(LocatedLoss {
                    location: node.location().clone(),
                    loss: ValueLoss::IeeeFlags(result.flags()),
                });
            }
            Outcome::Completed(Value::Float(result.value()))
        }
        Outcome::Stopped(reason) => Outcome::Stopped(reason),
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
    let outcome = evaluate_ieee(
        operation,
        rounding,
        machine.exec.bounds(),
        machine.exec.builder(),
    )
    .map_err(|_| fault("ieee-operands-ill-typed"))?;
    Ok(finish_ieee(machine, node, outcome))
}

/// One IEEE comparison node over two popped float operands.
fn ieee_comparison(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    comparison: IeeeComparison,
) -> Result<Flow, InternalFault> {
    let operands = machine.pop_many(2)?;
    let (left, right) = (float(&operands[0])?, float(&operands[1])?);
    let outcome = compare_ieee(
        comparison,
        left,
        right,
        machine.exec.bounds(),
        machine.exec.builder(),
    )
    .map_err(|_| fault("ieee-operands-ill-typed"))?;
    Ok(machine.finish(node, map_outcome(outcome, Value::Boolean)))
}

/// The exact number that scales a quantity: an integer or a rational.
enum ScaleFactor {
    Integer(Integer),
    Rational(Rational),
}

impl ScaleFactor {
    fn of(
        value: &Value,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Result<Self, Stop>, InternalFault> {
        Ok(match value {
            Value::Integer(integer) => integer.checked_copy(bounds, storage).map(Self::Integer),
            Value::Rational(rational) => rational.checked_copy(bounds, storage).map(Self::Rational),
            Value::Decimal(decimal) => decimal
                .representation()
                .to_rational(bounds, storage)
                .map(Self::Rational),
            _ => return Err(fault("scale-factor-not-exact")),
        })
    }

    const fn factor(&self) -> QuantityFactor<'_> {
        match self {
            Self::Integer(integer) => QuantityFactor::Integer(integer),
            Self::Rational(rational) => QuantityFactor::Rational(rational),
        }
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
    let outcome = evaluate_quantity(operation, machine.exec.bounds(), machine.exec.builder())
        .map_err(|_| fault("quantity-operation-ill-typed"))?;
    Ok(machine.finish(node, map_outcome(outcome, Value::Quantity)))
}

/// `q * n` and `q / n` in the operand's own unit, through the unit kernel; a
/// zero divisor is undefined before any admission (FR-142 "Quantity scaling").
fn scale_quantity(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    operands: &[Value],
    divide: bool,
) -> Result<Flow, InternalFault> {
    let factor = or_stop!(
        machine,
        node,
        ScaleFactor::of(&operands[1], machine.exec.bounds(), machine.exec.builder())?
    );
    quantity_operation(machine, node, &operands[..1], |resolved| {
        if divide {
            QuantityOperation::ScaleDiv(resolved[0], factor.factor())
        } else {
            QuantityOperation::Scale(resolved[0], factor.factor())
        }
    })
}

/// A decimal `(c, s)` converted to the exact rational `c / 10^s`. There is no
/// rounding step.
fn decimal_to_rational(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    source: &Decimal,
) -> Flow {
    let rational = source
        .representation()
        .to_rational(machine.exec.bounds(), machine.exec.builder());
    let outcome = match rational {
        Ok(rational) => Outcome::Completed(Value::Rational(rational)),
        Err(stop) => Outcome::Stopped(stop),
    };
    machine.finish(node, outcome)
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
            (ValueType::Rational(_), Value::Integer(integer)) => Value::Rational(or_stop!(
                machine,
                node,
                Rational::from_parts(
                    &integer,
                    &Integer::one(),
                    machine.exec.bounds(),
                    machine.exec.builder()
                )
            )),
            (ValueType::Integer | ValueType::Int(_), Value::Rational(rational))
                if rational.is_integer() =>
            {
                Value::Integer(or_stop!(
                    machine,
                    node,
                    rational
                        .numerator()
                        .checked_copy(machine.exec.bounds(), machine.exec.builder())
                ))
            }
            (ValueType::Decimal(target), Value::Integer(integer)) => {
                return integer_to_decimal(machine, node, &integer, target);
            }
            (ValueType::Decimal(target), Value::Rational(rational)) if rational.is_integer() => {
                return integer_to_decimal(machine, node, rational.numerator(), target);
            }
            (ValueType::Rational(_), Value::Decimal(decimal)) => {
                return Ok(decimal_to_rational(machine, node, &decimal));
            }
            (ValueType::Decimal(target), Value::Decimal(decimal)) => {
                let outcome = evaluate_decimal(
                    DecimalOperation::Round(&decimal),
                    target,
                    machine.exec.bounds(),
                    machine.exec.builder(),
                );
                return finish_decimal(machine, node, outcome);
            }
            (ValueType::Integer | ValueType::Int(_), Value::Decimal(decimal)) => {
                let exact = or_stop!(
                    machine,
                    node,
                    decimal
                        .representation()
                        .to_rational(machine.exec.bounds(), machine.exec.builder())
                );
                if !exact.is_integer() {
                    return Err(fault("convert-non-integral-decimal"));
                }
                Value::Integer(or_stop!(
                    machine,
                    node,
                    exact
                        .numerator()
                        .checked_copy(machine.exec.bounds(), machine.exec.builder())
                ))
            }
            (ValueType::Quantity(id), Value::Quantity(quantity)) => {
                let table = machine.unit.scope.types().units();
                let (Some(source), Some(unit)) = (table.resolve(&quantity), table.get(id.clone()))
                else {
                    return Err(fault("convert-quantity-unit-unresolved"));
                };
                let outcome = convert_quantity(
                    source,
                    unit,
                    &QuantityTarget::Exact,
                    machine.exec.bounds(),
                    machine.exec.builder(),
                )
                .map_err(|_| fault("convert-quantity-ill-typed"))?;
                let outcome = match outcome {
                    Outcome::Completed(conversion) => match conversion.value() {
                        ConvertedValue::Exact(exact) => {
                            match exact.checked_copy(machine.exec.bounds(), machine.exec.builder())
                            {
                                Ok(magnitude) => Outcome::Completed(Value::Quantity(
                                    Quantity::new(magnitude, id.clone()),
                                )),
                                Err(stop) => Outcome::Stopped(stop),
                            }
                        }
                        _ => return Err(fault("convert-quantity-not-exact")),
                    },
                    Outcome::Stopped(reason) => Outcome::Stopped(reason),
                };
                return Ok(machine.finish(node, outcome));
            }
            _ => return Err(fault("convert-shape-mismatch")),
        }
    };
    if !or_stop!(
        machine,
        node,
        target.admits(&converted, machine.exec.bounds(), machine.exec.builder())
    ) {
        return Err(fault("converted-value-not-admitted"));
    }
    machine.push(converted);
    Ok(Flow::Continue)
}

/// Run one step of `node` at `phase`.
///
/// Phase 0 enters the node and schedules its operands; phase 1 makes the one
/// kernel call over the operand values. The coverage scan refuses a kind that
/// [`handles`] does not accept before any dispatch, so no other kind arrives.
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
            let left = or_stop!(
                machine,
                node,
                Rational::from_parts(
                    left,
                    &Integer::one(),
                    machine.exec.bounds(),
                    machine.exec.builder()
                )
            );
            let right = or_stop!(
                machine,
                node,
                Rational::from_parts(
                    right,
                    &Integer::one(),
                    machine.exec.bounds(),
                    machine.exec.builder()
                )
            );
            let outcome = evaluate_rational_arithmetic(
                RationalArithmetic::Divide(&left, &right),
                Some(domain),
                machine.exec.bounds(),
                machine.exec.builder(),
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
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Rational)))
        }
        NodeKind::RationalNegate(_, domain) => {
            let operands = machine.pop_many(1)?;
            let outcome = evaluate_rational_arithmetic(
                RationalArithmetic::Negate(rational(&operands[0])?),
                Some(domain),
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Rational)))
        }
        NodeKind::Decimal {
            operator, target, ..
        } => {
            let operands = machine.pop_many(2)?;
            let (left, right) = (decimal(&operands[0])?, decimal(&operands[1])?);
            let outcome = evaluate_decimal(
                decimal_operation(*operator, left, right),
                target,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            finish_decimal(machine, node, outcome)
        }
        NodeKind::DecimalNegate(_, target) => {
            let operands = machine.pop_many(1)?;
            let outcome = evaluate_decimal(
                DecimalOperation::Negate(decimal(&operands[0])?),
                target,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            finish_decimal(machine, node, outcome)
        }
        NodeKind::ConvertDecimal(operand, target) => {
            let operands = machine.pop_many(1)?;
            match &operands[0] {
                Value::Decimal(source) => {
                    let outcome = evaluate_decimal(
                        DecimalOperation::Round(source),
                        target,
                        machine.exec.bounds(),
                        machine.exec.builder(),
                    );
                    finish_decimal(machine, node, outcome)
                }
                Value::Integer(n) => integer_to_decimal(machine, node, n, target),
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
                        integer_to_decimal(machine, node, source.numerator(), target)
                    } else {
                        let numerator =
                            or_stop!(machine, node, decimal_of(source.numerator(), machine.exec));
                        let denominator = or_stop!(
                            machine,
                            node,
                            decimal_of(source.denominator(), machine.exec)
                        );
                        let outcome = evaluate_decimal(
                            DecimalOperation::Divide(&numerator, &denominator),
                            target,
                            machine.exec.bounds(),
                            machine.exec.builder(),
                        );
                        finish_decimal(machine, node, outcome)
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
            let outcome = ieee_to_exact(
                float(&operands[0])?,
                domain,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            let outcome = match outcome {
                Outcome::Completed(exact) => {
                    if let Some(loss) = exact.loss() {
                        machine.push_loss(LocatedLoss {
                            location: node.location().clone(),
                            loss: ValueLoss::IeeeExact(loss),
                        });
                    }
                    match exact
                        .value()
                        .checked_copy(machine.exec.bounds(), machine.exec.builder())
                    {
                        Ok(value) => Outcome::Completed(Value::Rational(value)),
                        Err(stop) => Outcome::Stopped(stop),
                    }
                }
                Outcome::Stopped(reason) => Outcome::Stopped(reason),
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
