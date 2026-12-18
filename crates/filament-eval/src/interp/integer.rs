// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integer nodes (S1): `Arithmetic`, `IntegerDivision`, `Negate`, `Order` and
//! `Equality`.
//!
//! Each node evaluates its operands, left to right, then makes one kernel
//! call that charges at its own points: `integer-arithmetic.*`,
//! `integer-division.*` and `integer-modulus.*`, `ordering.*`, and the
//! `equality.*` schedule. The node's static type supplies the result domain.

use filament_checked::NodeKind;
use filament_checked::node::{Arithmetic, CheckedNode, IntegerDivisionOperator, OrderedKind};
use filament_exact::accounting_v2::{
    AdmissionResult, EventDescriptor, EventKind, EventLocus, GrantRequest, PreflightStop,
    SizeIncrement,
};
use filament_exact::{
    DivisionMember, DivisionV2Error, EqualityV2Error, IdentityCopyError, Integer, IntegerDomain,
    IntegerInterval, IntegerReserveError, IntegerV2Error, Outcome, Rational, RationalReserveError,
    RationalV2Error, Refusal, Reservation, ReservationDenied, Value, ValueType,
    evaluate_integer_add_subtract_v2, evaluate_integer_division_v2, evaluate_integer_modulo_v2,
    evaluate_integer_multiply_v2, evaluate_integer_ordering_v2, planned_equality_v2,
};
use filament_semantic_value::catalog::InternalFault;

use super::dispatch::{control_kinds, integer_kinds, later_family_kinds, record_kinds};
use super::machine::{Flow, Machine, fault, stop, stop_from_admission, stop_from_preflight};

struct Permit;

impl Reservation for Permit {
    fn reserve(&mut self, _bytes: usize) -> Result<(), ReservationDenied> {
        Ok(())
    }
}

enum KernelError {
    Integer(IntegerV2Error),
    Division(DivisionV2Error),
}

impl From<IntegerV2Error> for KernelError {
    fn from(error: IntegerV2Error) -> Self {
        Self::Integer(error)
    }
}

impl From<DivisionV2Error> for KernelError {
    fn from(error: DivisionV2Error) -> Self {
        Self::Division(error)
    }
}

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

fn domain(value_type: &ValueType) -> IntegerDomain {
    bound(value_type).map_or(IntegerDomain::Mathematical, |interval| {
        IntegerDomain::Bounded(interval.clone())
    })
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
            let pending = next_pending(machine, node)?;
            let result = match operator {
                Arithmetic::Add => evaluate_integer_add_subtract_v2(
                    left,
                    right,
                    false,
                    bound(node.value_type()),
                    machine.cursor,
                    pending,
                )
                .map_err(KernelError::from),
                Arithmetic::Subtract => evaluate_integer_add_subtract_v2(
                    left,
                    right,
                    true,
                    bound(node.value_type()),
                    machine.cursor,
                    pending,
                )
                .map_err(KernelError::from),
                Arithmetic::Multiply => {
                    let location = machine.checked_location(node)?;
                    evaluate_integer_multiply_v2(left, right, machine.cursor, &location)
                        .map_err(KernelError::from)
                }
            };
            match result {
                Ok(value) => {
                    machine.push(Value::Integer(value));
                    Ok(Flow::Continue)
                }
                Err(error) => integer_error(machine, node, error),
            }
        }
        NodeKind::Negate(_) => {
            let operands = machine.pop_many(1)?;
            let operand = integer(&operands[0])?;
            let result = operand.neg();
            if let Some(interval) = bound(node.value_type()) {
                if !interval.contains(&result) {
                    return Ok(machine.finish(
                        node,
                        Outcome::Refused(Refusal::IntegerOutOfDomain {
                            target: alloc::boxed::Box::new(interval.clone()),
                        }),
                    ));
                }
            }
            retain_integer(machine, node, result)
        }
        NodeKind::IntegerDivision {
            operator,
            selection,
            ..
        } => {
            let operands = machine.pop_many(2)?;
            let (dividend, divisor) = (integer(&operands[0])?, integer(&operands[1])?);
            let domain = domain(node.value_type());
            let continuation = next_pending(machine, node)?;
            let pending_for = |ordinal| EventDescriptor {
                stream_ordinal: ordinal,
                ..continuation.clone()
            };
            let outcome = match (operator, selection) {
                (IntegerDivisionOperator::Mod, _) => evaluate_integer_modulo_v2(
                    dividend,
                    divisor,
                    &domain,
                    machine.cursor,
                    pending_for,
                )
                .map_err(KernelError::from),
                (IntegerDivisionOperator::Div, Some(law)) => evaluate_integer_division_v2(
                    law.profile(),
                    DivisionMember::Quotient,
                    dividend,
                    divisor,
                    &domain,
                    machine.cursor,
                    pending_for,
                )
                .map_err(KernelError::from),
                (IntegerDivisionOperator::Rem, Some(law)) => evaluate_integer_division_v2(
                    law.profile(),
                    DivisionMember::Remainder,
                    dividend,
                    divisor,
                    &domain,
                    machine.cursor,
                    pending_for,
                )
                .map_err(KernelError::from),
                (IntegerDivisionOperator::Div | IntegerDivisionOperator::Rem, None) => {
                    return Err(fault("division-without-admitted-law"));
                }
            };
            match outcome {
                Ok(value) => {
                    machine.push(Value::Integer(value));
                    Ok(Flow::Continue)
                }
                Err(error) => integer_error(machine, node, error),
            }
        }
        NodeKind::Order(operator, ordered, ..) => {
            let operands = machine.pop_many(2)?;
            match (ordered, &operands[0], &operands[1]) {
                (OrderedKind::Integers, Value::Integer(left), Value::Integer(right)) => {
                    let continuation = next_pending(machine, node)?;
                    let result = evaluate_integer_ordering_v2(
                        *operator,
                        left,
                        right,
                        machine.cursor,
                        continuation,
                    );
                    match result {
                        Ok(value) => {
                            machine.push(Value::Boolean(value));
                            Ok(Flow::Continue)
                        }
                        Err(error) => integer_error(machine, node, error.into()),
                    }
                }
                (OrderedKind::Rationals, Value::Rational(left), Value::Rational(right)) => {
                    let continuation = next_pending(machine, node)?;
                    let pending_for = |ordinal| EventDescriptor {
                        stream_ordinal: ordinal,
                        ..continuation.clone()
                    };
                    let mut permit = Permit;
                    match left.compare_v2(right, machine.cursor, pending_for, &mut permit) {
                        Ok(ordering) => {
                            machine.push(Value::Boolean(operator.holds(ordering)));
                            Ok(Flow::Continue)
                        }
                        Err(error) => rational_order_error(machine, error),
                    }
                }
                // Exact's pinned numeric API exposes no Cursor counterpart to
                // `order_numbers` for Decimal operands.
                (OrderedKind::Decimals, Value::Decimal(_), Value::Decimal(_)) => {
                    Err(fault("exact-decimal-order-cursor-api-unavailable"))
                }
                _ => Err(fault("order-operands-do-not-match-kind")),
            }
        }
        NodeKind::Equality(..) => {
            let operands = machine.pop_many(2)?;
            let continuation = next_pending(machine, node)?;
            let pending_for = |ordinal| EventDescriptor {
                stream_ordinal: ordinal,
                ..continuation.clone()
            };
            match planned_equality_v2(&operands[0], &operands[1], machine.cursor, pending_for) {
                Ok(equal) => {
                    machine.push(Value::Boolean(equal));
                    Ok(Flow::Continue)
                }
                Err(error) => equality_error(machine, node, error),
            }
        }
        _ => Err(fault("unreachable-family")),
    }
}

fn equality_error(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    error: EqualityV2Error,
) -> Result<Flow, InternalFault> {
    match error {
        EqualityV2Error::Preflight(stop) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(
            stop_from_preflight(stop, machine.cursor),
        ))),
        EqualityV2Error::Admission(result) => match stop_from_admission(result, machine.cursor) {
            Ok(()) => Err(fault("equality-v2-granted-as-error")),
            Err(stop) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(stop))),
        },
        EqualityV2Error::Undefined(reason) => Ok(stop(node, Outcome::Undefined(reason))),
        EqualityV2Error::Refused(reason) => Ok(stop(node, Outcome::Refused(reason))),
        EqualityV2Error::Incomplete(record) => Ok(stop(node, Outcome::Incomplete(record))),
        EqualityV2Error::Physical(IdentityCopyError::Allocation { requested }) => {
            Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
                requested,
            }))
        }
        EqualityV2Error::Physical(IdentityCopyError::Capacity { requested }) => {
            Ok(Flow::Failed(crate::body::BodyFailure::Capacity {
                requested,
            }))
        }
        EqualityV2Error::Physical(IdentityCopyError::Policy(never)) => match never {},
    }
}

fn rational_order_error(
    machine: &mut Machine<'_, '_>,
    error: RationalV2Error,
) -> Result<Flow, InternalFault> {
    match error {
        RationalV2Error::Admission(stopped) => match stop_from_admission(stopped, machine.cursor) {
            Ok(()) => Err(fault("rational-order-admission-unexpectedly-granted")),
            Err(stopped) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(stopped))),
        },
        RationalV2Error::Preflight(stopped) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(
            stop_from_preflight(stopped, machine.cursor),
        ))),
        RationalV2Error::CancellationObserved => {
            let Some(cancelled) = machine.cursor.observe_cancellation() else {
                return Err(fault("rational-order-cancellation-without-cursor-record"));
            };
            Ok(Flow::AccountingStop(alloc::boxed::Box::new(
                crate::accounting::AccountingStop::cancelled(cancelled),
            )))
        }
        RationalV2Error::Kernel(RationalReserveError::Reserve(
            IntegerReserveError::Allocation { requested },
        )) => Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
            requested,
        })),
        RationalV2Error::Kernel(RationalReserveError::Reserve(IntegerReserveError::Denied)) => {
            Err(fault("rational-order-permit-denied"))
        }
        _ => Err(fault("rational-order-kernel-failure")),
    }
}

fn next_pending(
    machine: &Machine<'_, '_>,
    node: CheckedNode<'_>,
) -> Result<filament_exact::accounting_v2::EventDescriptor, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let _ = node;
    machine.next_pending(ordinal)
}

fn retain_integer(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    value: Integer,
) -> Result<Flow, InternalFault> {
    let pending = machine.cursor.pending().clone();
    let ordinal = pending
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let event = EventDescriptor {
        kind: EventKind::ResultRetention,
        stream_ordinal: pending.stream_ordinal,
        phase_block: None,
        locus: EventLocus::Checked(machine.checked_location(node)?),
    };
    let next_pending = machine.next_pending(ordinal)?;
    let request = GrantRequest {
        event,
        next_pending,
        work: 0,
        results: 1,
        projection: 0,
        sizes: alloc::vec![SizeIncrement {
            kind: filament_exact::LimitKind::IntegerBits,
            amount: value.magnitude_bits(),
        }],
    };
    match crate::accounting::grant(machine.cursor, request) {
        Ok(()) => {
            machine.push(Value::Integer(value));
            Ok(Flow::Continue)
        }
        Err(stop) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(stop))),
    }
}

pub(super) fn handle_integer_v2_error(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    error: IntegerV2Error,
) -> Result<Flow, InternalFault> {
    integer_error(machine, node, KernelError::Integer(error))
}

fn integer_error(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    error: KernelError,
) -> Result<Flow, InternalFault> {
    match error {
        KernelError::Integer(IntegerV2Error::Preflight(stopped)) => Ok(Flow::AccountingStop(
            alloc::boxed::Box::new(stop_from_preflight(stopped, machine.cursor)),
        )),
        KernelError::Integer(IntegerV2Error::Admission(stopped)) => {
            match stop_from_admission(stopped, machine.cursor) {
                Ok(()) => Err(fault("accounting-admission-result-was-granted")),
                Err(stopped) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(stopped))),
            }
        }
        KernelError::Integer(IntegerV2Error::DomainRefused) => {
            let Some(interval) = bound(node.value_type()) else {
                return Err(fault("integer-domain-refusal-without-result-bound"));
            };
            Ok(machine.finish(
                node,
                Outcome::Refused(Refusal::IntegerOutOfDomain {
                    target: alloc::boxed::Box::new(interval.clone()),
                }),
            ))
        }
        KernelError::Integer(IntegerV2Error::CancellationObserved)
        | KernelError::Division(DivisionV2Error::CancellationObserved) => {
            let Some(cancelled) = machine.cursor.observe_cancellation() else {
                return Err(fault("exact-cancellation-stop-without-cancellation-record"));
            };
            Ok(Flow::AccountingStop(alloc::boxed::Box::new(
                crate::accounting::AccountingStop::cancelled(cancelled),
            )))
        }
        KernelError::Division(DivisionV2Error::Preflight(stopped)) => Ok(Flow::AccountingStop(
            alloc::boxed::Box::new(stop_from_preflight(stopped, machine.cursor)),
        )),
        KernelError::Division(DivisionV2Error::Admission(stopped)) => {
            match stop_from_admission(stopped, machine.cursor) {
                Ok(()) => Err(fault("accounting-admission-result-was-granted")),
                Err(stopped) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(stopped))),
            }
        }
        KernelError::Division(DivisionV2Error::Undefined(reason)) => {
            Ok(machine.finish(node, Outcome::Undefined(reason)))
        }
        KernelError::Division(DivisionV2Error::Refused(reason)) => {
            Ok(machine.finish(node, Outcome::Refused(reason)))
        }
        KernelError::Integer(error) => Err(fault(match error {
            IntegerV2Error::CursorMismatch { .. } => "integer-cursor-mismatch",
            IntegerV2Error::Kernel(_) => "integer-kernel-failure",
            IntegerV2Error::SizeOverflow => "integer-size-overflow",
            IntegerV2Error::InvalidPhysicalChunkWidth => "integer-invalid-chunk-width",
            IntegerV2Error::NativeFallbackRequired => "integer-native-fallback-required",
            IntegerV2Error::DomainRefused
            | IntegerV2Error::Preflight(_)
            | IntegerV2Error::Admission(_)
            | IntegerV2Error::CancellationObserved => unreachable!(),
        })),
        KernelError::Division(error) => Err(fault(match error {
            DivisionV2Error::CursorMismatch { .. } => "division-cursor-mismatch",
            DivisionV2Error::PhysicalInteger(_) | DivisionV2Error::PhysicalValue(_) => {
                "division-kernel-failure"
            }
            DivisionV2Error::SizeOverflow => "division-size-overflow",
            DivisionV2Error::Preflight(_)
            | DivisionV2Error::Admission(_)
            | DivisionV2Error::Undefined(_)
            | DivisionV2Error::Refused(_)
            | DivisionV2Error::CancellationObserved => unreachable!(),
        })),
    }
}
