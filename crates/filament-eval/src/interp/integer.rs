// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integer nodes (S1): `Arithmetic`, `IntegerDivision`, `Negate`, `Order` and
//! `Equality`.
//!
//! Each node evaluates its operands, left to right, then makes one bounded
//! kernel call under the execution's bounds. The node's static type supplies
//! the result domain.

use filament_checked::node::{Arithmetic, CheckedNode, IntegerDivisionOperator, OrderedKind};
use filament_checked::NodeKind;
use filament_exact::{
    divide, evaluate_integer_arithmetic, order_numbers, DivisionMember, Integer, IntegerArithmetic,
    IntegerDomain, IntegerInterval, OrderedOperands, Outcome, Stop, Value, ValueType,
};
use filament_semantic_value::catalog::InternalFault;

use super::dispatch::{control_kinds, integer_kinds, later_family_kinds, record_kinds};
use super::machine::{fault, map_outcome, Flow, Machine};
use crate::exec::Exec;

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        integer_kinds!() => true,
        NodeKind::Order(_, ordered, ..) => matches!(
            ordered,
            OrderedKind::Integers | OrderedKind::Rationals | OrderedKind::Decimals
        ),
        control_kinds!() | record_kinds!() | later_family_kinds!() => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(_)
        | NodeKind::Order(..)
        | NodeKind::Equality(..) => "operator",
        control_kinds!() | record_kinds!() | later_family_kinds!() => "integer",
    }
}

/// The interval an `Int[..]`-typed node result must lie in.
fn bound(value_type: &ValueType) -> Option<&IntegerInterval> {
    match value_type {
        ValueType::Int(interval) => Some(interval),
        _ => None,
    }
}

fn domain(value_type: &ValueType, exec: &Exec<'_>) -> Result<IntegerDomain, Stop> {
    match bound(value_type) {
        None => Ok(IntegerDomain::Mathematical),
        Some(interval) => Ok(IntegerDomain::Bounded(
            interval.checked_copy(exec.bounds(), exec.builder())?,
        )),
    }
}

fn integer(value: &Value) -> Result<&Integer, InternalFault> {
    match value {
        Value::Integer(integer) => Ok(integer),
        _ => Err(fault("operand-not-integer")),
    }
}

/// Run one step of `node` at `phase`.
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
        NodeKind::Arithmetic(operator, ..) => {
            let operands = machine.pop_many(2)?;
            let (left, right) = (integer(&operands[0])?, integer(&operands[1])?);
            let operation = match operator {
                Arithmetic::Add => IntegerArithmetic::Add(left, right),
                Arithmetic::Subtract => IntegerArithmetic::Subtract(left, right),
                Arithmetic::Multiply => IntegerArithmetic::Multiply(left, right),
            };
            let outcome = evaluate_integer_arithmetic(
                operation,
                bound(node.value_type()),
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Integer)))
        }
        NodeKind::Negate(_) => {
            let operands = machine.pop_many(1)?;
            let operand = integer(&operands[0])?;
            let outcome = evaluate_integer_arithmetic(
                IntegerArithmetic::Negate(operand),
                bound(node.value_type()),
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Integer)))
        }
        NodeKind::IntegerDivision {
            operator,
            selection,
            ..
        } => {
            let operands = machine.pop_many(2)?;
            let (dividend, divisor) = (integer(&operands[0])?, integer(&operands[1])?);
            let domain = match domain(node.value_type(), machine.exec) {
                Ok(domain) => domain,
                Err(stop) => return Ok(machine.finish(node, Outcome::Stopped(stop))),
            };
            let outcome = match (operator, selection) {
                (IntegerDivisionOperator::Mod, _) => {
                    crate::integer::modulo(dividend, divisor, &domain, machine.exec)
                }
                (IntegerDivisionOperator::Div, Some(law)) => divide(
                    law.profile(),
                    DivisionMember::Quotient,
                    dividend,
                    divisor,
                    &domain,
                    machine.exec.bounds(),
                    machine.exec.builder(),
                ),
                (IntegerDivisionOperator::Rem, Some(law)) => divide(
                    law.profile(),
                    DivisionMember::Remainder,
                    dividend,
                    divisor,
                    &domain,
                    machine.exec.bounds(),
                    machine.exec.builder(),
                ),
                (IntegerDivisionOperator::Div | IntegerDivisionOperator::Rem, None) => {
                    return Err(fault("division-without-admitted-law"));
                }
            };
            Ok(machine.finish(node, map_outcome(outcome, Value::Integer)))
        }
        NodeKind::Order(operator, ordered, ..) => {
            let operands = machine.pop_many(2)?;
            let outcome = match (ordered, &operands[0], &operands[1]) {
                (OrderedKind::Integers, Value::Integer(left), Value::Integer(right)) => {
                    order_numbers(
                        *operator,
                        OrderedOperands::Integers(left, right),
                        machine.exec.bounds(),
                        machine.exec.builder(),
                    )
                }
                (OrderedKind::Rationals, Value::Rational(left), Value::Rational(right)) => {
                    order_numbers(
                        *operator,
                        OrderedOperands::Rationals(left, right),
                        machine.exec.bounds(),
                        machine.exec.builder(),
                    )
                }
                (OrderedKind::Decimals, Value::Decimal(left), Value::Decimal(right)) => {
                    order_numbers(
                        *operator,
                        OrderedOperands::Decimals(left, right),
                        machine.exec.bounds(),
                        machine.exec.builder(),
                    )
                }
                _ => return Err(fault("order-operands-do-not-match-kind")),
            };
            Ok(machine.finish(node, map_outcome(outcome, Value::Boolean)))
        }
        NodeKind::Equality(_, checked, ..) => {
            let operands = machine.pop_many(2)?;
            let outcome = checked.evaluate(
                machine.unit.scope.types(),
                &operands[0],
                &operands[1],
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, map_outcome(outcome, Value::Boolean)))
        }
        _ => Err(fault("unreachable-family")),
    }
}
