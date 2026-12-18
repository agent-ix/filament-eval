// SPDX-License-Identifier: AGPL-3.0-or-later
//! Control and scalar-structure nodes (S1): `Literal`, `Local`, `Coerce`,
//! `If`, `Connective`, `Not` and `Call`.
//!
//! None of them requests an account grant itself. A literal, a local read, a
//! branch choice and a call hand-off are steps; the grants of a run are kernel
//! operations the other families make, the Boolean retention of a connective
//! and the `function.call` the scheduler makes for each application.

use filament_checked::NodeKind;
use filament_checked::node::{CheckedNode, Connective};
use filament_exact::{
    BooleanConnective, IntegerV2Error, Outcome, Refusal, Value, evaluate_boolean_v2,
};
use filament_semantic_value::catalog::InternalFault;

use crate::body::ChildRequest;

use super::dispatch::{control_kinds, integer_kinds, later_family_kinds, record_kinds};
use super::machine::{Flow, Machine, fault, stop};

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        control_kinds!() => true,
        integer_kinds!() | NodeKind::Order(..) | record_kinds!() | later_family_kinds!() => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Literal(_) => "literal",
        NodeKind::Local(_) => "local",
        NodeKind::Coerce(..) => "coerce",
        NodeKind::If { .. } => "if",
        NodeKind::Connective(..) | NodeKind::Not(_) => "operator",
        NodeKind::Call { .. } => "call",
        integer_kinds!() | NodeKind::Order(..) | record_kinds!() | later_family_kinds!() => {
            "control"
        }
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
    match node.kind() {
        NodeKind::Literal(literal) => {
            machine.push(literal.0.clone());
            Ok(Flow::Continue)
        }
        NodeKind::Local(slot) => {
            let value = machine.read_slot(*slot)?;
            machine.push(value);
            Ok(Flow::Continue)
        }
        NodeKind::Coerce(operand, interval) => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*operand)]);
                Ok(Flow::Continue)
            }
            _ => {
                let Value::Integer(integer) = machine.pop()? else {
                    return Err(fault("coerce-operand-not-integer"));
                };
                if interval.contains(&integer) {
                    machine.push(Value::Integer(integer));
                    Ok(Flow::Continue)
                } else {
                    let target = alloc::boxed::Box::new(interval.clone());
                    Ok(stop(
                        node,
                        Outcome::Refused(Refusal::IntegerOutOfDomain { target }),
                    ))
                }
            }
        },
        NodeKind::If {
            condition,
            then,
            otherwise,
        } => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*condition)]);
                Ok(Flow::Continue)
            }
            _ => {
                let branch = if pop_bool(machine)? {
                    *then
                } else {
                    *otherwise
                };
                machine.schedule(branch, 0);
                Ok(Flow::Continue)
            }
        },
        NodeKind::Connective(connective, _origin, left, right) => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*left)]);
                Ok(Flow::Continue)
            }
            1 => {
                let left_value = pop_bool(machine)?;
                match short_circuit(*connective, left_value) {
                    Some(decided) => retained(machine, node, decided),
                    None => {
                        machine.push(Value::Boolean(left_value));
                        machine.schedule_operands(node.id(), 2, &[node.at(*right)]);
                        Ok(Flow::Continue)
                    }
                }
            }
            _ => {
                let right_value = pop_bool(machine)?;
                let left_value = pop_bool(machine)?;
                let decided = match connective {
                    Connective::And => BooleanConnective::And(left_value, right_value),
                    Connective::Or => BooleanConnective::Or(left_value, right_value),
                    Connective::Implies => BooleanConnective::Implies(left_value, right_value),
                };
                boolean(machine, node, decided)
            }
        },
        NodeKind::Not(operand) => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*operand)]);
                Ok(Flow::Continue)
            }
            _ => {
                let operand = pop_bool(machine)?;
                boolean(machine, node, BooleanConnective::Not(operand))
            }
        },
        NodeKind::Call {
            function,
            arguments,
        } => match phase {
            0 => {
                let operands = arguments
                    .iter()
                    .map(|argument| node.at(*argument))
                    .collect::<alloc::vec::Vec<_>>();
                machine.schedule_operands(node.id(), 1, &operands);
                Ok(Flow::Continue)
            }
            _ => {
                let callee = machine
                    .unit
                    .functions
                    .function_identity_at(*function)
                    .cloned()
                    .ok_or_else(|| fault("call-function-outside-unit"))?;
                let arguments = machine.pop_many(arguments.len())?;
                Ok(Flow::Call(ChildRequest {
                    callee,
                    arguments,
                    site: machine.checked_location(node)?,
                }))
            }
        },
        _ => Err(fault("unreachable-family")),
    }
}

/// The value of a connective when its left operand already decides it.
const fn short_circuit(connective: Connective, left: bool) -> Option<bool> {
    match (connective, left) {
        (Connective::And, false) => Some(false),
        (Connective::Or, true) | (Connective::Implies, false) => Some(true),
        (Connective::And, true) | (Connective::Or, false) | (Connective::Implies, true) => None,
    }
}

/// Retain an already-decided short-circuit result, which charges
/// `boolean.result-retain` once, and push it.
fn retained(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    decided: bool,
) -> Result<Flow, InternalFault> {
    boolean(machine, node, BooleanConnective::Not(!decided))
}

fn boolean(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    connective: BooleanConnective,
) -> Result<Flow, InternalFault> {
    if machine.needs_span() {
        let site = machine.checked_location(node)?;
        let pending = next_pending(machine)?;
        if let Err(stop) = machine.scalar_checkpoint(site, |_| pending) {
            return Ok(Flow::AccountingStop(alloc::boxed::Box::new(stop)));
        }
    }
    let pending = next_pending(machine)?;
    match evaluate_boolean_v2(connective, machine.cursor, pending) {
        Ok(value) => {
            machine.push(Value::Boolean(value));
            Ok(Flow::Continue)
        }
        Err(error) => super::integer::handle_integer_v2_error(machine, node, error),
    }
}

fn next_pending(
    machine: &Machine<'_, '_>,
) -> Result<filament_exact::accounting_v2::EventDescriptor, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    machine.next_pending(ordinal)
}

fn pop_bool(machine: &mut Machine<'_, '_>) -> Result<bool, InternalFault> {
    match machine.pop()? {
        Value::Boolean(value) => Ok(value),
        _ => Err(fault("operand-not-boolean")),
    }
}
