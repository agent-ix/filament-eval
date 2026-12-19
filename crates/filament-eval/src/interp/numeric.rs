// SPDX-License-Identifier: AGPL-3.0-or-later
//! Numeric nodes (S3): rational, decimal, IEEE, quantity and conversions.
//!
//! Numeric operations use the shared Cursor at the kernel's reached
//! checkpoints. Quantity scaling and scale-division remain provider blockers;
//! they have no alternate accounting path in this interpreter.
//!
//! `ConvertText` (FR-478) is not handled here: no kernel reads text as a
//! number, so the coverage scan reports it as typed `Unsupported`.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::convert::Infallible;

use filament_checked::NodeKind;
use filament_checked::node::CheckedNode;
use filament_exact::accounting_v2::EventDescriptor;
use filament_exact::{
    ArithmeticOperator, Decimal, DecimalOperation, DecimalResult, DecimalType, DecimalV2Error,
    IeeeComparison, IeeeOperation, IeeeRationalV2Error, IeeeResult, IeeeV2Error, IeeeValue,
    Integer, IntegerReserveError, Outcome, Rational, RationalArithmetic, RationalArithmeticV2Error,
    RationalDomain, RationalReserveError, RationalV2Error, RoundingMode, V2Funded, Value,
    ValueFundingRequest, ValueType, compare_ieee_v2, decimal_to_rational_v2_with_funding,
    decimal_type_contains_v2_with_funding, evaluate_decimal_v2, evaluate_ieee_v2,
    evaluate_rational_arithmetic_v2, ieee_to_rational_unretained_v2_grants,
    ieee_to_rational_unretained_v2_with_funding, integer_to_decimal_unretained_v2_with_funding,
    rational_to_decimal_unretained_v2_with_funding, round_decimal_unretained_v2_with_funding,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use filament_semantic_value::quantity::{
    QuantityOperation, QuantityTarget, UnitQuantity, UnitTable,
};

use super::machine::{Flow, Machine, Permit, fault, map_outcome};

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

pub(super) fn rational_v2_error(
    machine: &mut Machine<'_, '_>,
    error: RationalArithmeticV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::RationalV2Error as V2;
    let failure = match error {
        RationalArithmeticV2Error::Arithmetic(IntegerReserveError::Allocation { requested }) => {
            return Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
                requested,
            }));
        }
        RationalArithmeticV2Error::Arithmetic(IntegerReserveError::Denied) => {
            return Err(fault("rational-permit-denied"));
        }
        RationalArithmeticV2Error::Normalization(error) => error,
    };
    match failure {
        V2::Admission(result) => {
            match super::machine::stop_from_admission(result, machine.cursor) {
                Ok(()) => Err(fault("rational-admission-unexpectedly-granted")),
                Err(stop) => Ok(Flow::AccountingStop(Box::new(stop))),
            }
        }
        V2::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        V2::CancellationObserved => {
            let Some(cancelled) = machine.cursor.observe_cancellation() else {
                return Err(fault("rational-cancellation-without-cursor-record"));
            };
            Ok(Flow::AccountingStop(Box::new(
                crate::accounting::AccountingStop::cancelled(cancelled),
            )))
        }
        V2::Kernel(RationalReserveError::Reserve(IntegerReserveError::Allocation {
            requested,
        })) => Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
            requested,
        })),
        V2::Kernel(RationalReserveError::Reserve(IntegerReserveError::Denied)) => {
            Err(fault("rational-permit-denied"))
        }
        V2::ZeroDenominator(_) | V2::SizeOverflow | V2::Kernel(_) | V2::CapacityBoundExceeded => {
            Err(fault("rational-kernel-failure"))
        }
    }
}

pub(super) fn rational_order_error(
    machine: &mut Machine<'_, '_>,
    error: RationalV2Error,
) -> Result<Flow, InternalFault> {
    match error {
        RationalV2Error::Admission(stopped) => {
            match super::machine::stop_from_admission(stopped, machine.cursor) {
                Ok(()) => Err(fault("rational-order-admission-unexpectedly-granted")),
                Err(stopped) => Ok(Flow::AccountingStop(Box::new(stopped))),
            }
        }
        RationalV2Error::Preflight(stopped) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stopped, machine.cursor),
        ))),
        RationalV2Error::CancellationObserved => {
            let Some(cancelled) = machine.cursor.observe_cancellation() else {
                return Err(fault("rational-order-cancellation-without-cursor-record"));
            };
            Ok(Flow::AccountingStop(Box::new(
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
        RationalV2Error::ZeroDenominator(_)
        | RationalV2Error::SizeOverflow
        | RationalV2Error::Kernel(RationalReserveError::ZeroDenominator(_))
        | RationalV2Error::CapacityBoundExceeded => Err(fault("rational-order-kernel-failure")),
    }
}

pub(super) fn rational_pow_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::RationalPowV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::RationalPowV2Error as Pow;
    match error {
        Pow::Preflight(stopped) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stopped, machine.cursor),
        ))),
        Pow::Admission(stopped) => {
            match super::machine::stop_from_admission(stopped, machine.cursor) {
                Ok(()) => Err(fault("quantity-power-admission-unexpectedly-granted")),
                Err(stopped) => Ok(Flow::AccountingStop(Box::new(stopped))),
            }
        }
        Pow::CancellationObserved => {
            cancellation_flow(machine, "quantity-power-cancellation-without-cursor-record")
        }
        Pow::Kernel(IntegerReserveError::Allocation { requested }) => {
            Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
                requested,
            }))
        }
        Pow::Kernel(IntegerReserveError::Denied) => Err(fault("quantity-power-permit-denied")),
        Pow::SizeOverflow => Ok(capacity_failure(usize::MAX)),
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
            let (value, loss) = result.into_parts();
            if let Some(loss) = loss {
                machine.state.losses.push(LocatedLoss {
                    location: node.location().clone(),
                    loss: ValueLoss::Decimal(loss),
                });
            }
            Outcome::Completed(Value::Decimal(value))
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
        Err(error) => decimal_v2_error(machine, error),
    }
}

pub(super) fn decimal_v2_error(
    machine: &mut Machine<'_, '_>,
    error: DecimalV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::{IntegerPowV2Error as Pow, IntegerSeamV2Error as Seam};

    match error {
        DecimalV2Error::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        DecimalV2Error::Admission(result) => {
            admission_flow(machine, result, "decimal-admission-unexpectedly-granted")
        }
        DecimalV2Error::IntegerPower(Pow::Preflight(stop))
        | DecimalV2Error::IntegerSeam(Seam::Preflight(stop)) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        DecimalV2Error::IntegerPower(Pow::Admission(result))
        | DecimalV2Error::IntegerSeam(Seam::Admission(result)) => admission_flow(
            machine,
            result,
            "decimal-nested-admission-unexpectedly-granted",
        ),
        DecimalV2Error::IntegerPower(Pow::CancellationObserved)
        | DecimalV2Error::IntegerSeam(Seam::CancellationObserved) => {
            cancellation_flow(machine, "decimal-nested-cancellation-without-cursor-record")
        }
        DecimalV2Error::RationalNormalization(error) => rational_order_error(machine, error),
        DecimalV2Error::IntegerArithmetic(error) => integer_v2_error(machine, error),
        DecimalV2Error::IntegerDivision(error) => division_v2_error(machine, error),
        DecimalV2Error::NumericOrdering(error) => order_numbers_v2_error(machine, error),
        DecimalV2Error::IntegerPower(Pow::Kernel(error))
        | DecimalV2Error::IntegerSeam(Seam::Kernel(error)) => reserve_failure(error),
        DecimalV2Error::IntegerPower(Pow::SizeOverflow)
        | DecimalV2Error::IntegerSeam(Seam::SizeOverflow)
        | DecimalV2Error::SizeOverflow => Ok(capacity_failure(usize::MAX)),
        DecimalV2Error::IntegerPower(Pow::DomainRefused) => {
            Err(fault("decimal-integer-power-domain-refused"))
        }
        DecimalV2Error::ScheduleOpen => Err(fault("decimal-v2-schedule-open")),
        DecimalV2Error::Physical(error) => value_funding_failure(error),
    }
}

fn admission_flow(
    machine: &mut Machine<'_, '_>,
    result: filament_exact::accounting_v2::AdmissionResult,
    fault_name: &'static str,
) -> Result<Flow, InternalFault> {
    match super::machine::stop_from_admission(result, machine.cursor) {
        Ok(()) => Err(fault(fault_name)),
        Err(stop) => Ok(Flow::AccountingStop(Box::new(stop))),
    }
}

fn cancellation_flow(
    machine: &mut Machine<'_, '_>,
    fault_name: &'static str,
) -> Result<Flow, InternalFault> {
    let Some(cancelled) = machine.cursor.observe_cancellation() else {
        return Err(fault(fault_name));
    };
    Ok(Flow::AccountingStop(Box::new(
        crate::accounting::AccountingStop::cancelled(cancelled),
    )))
}

fn capacity_failure(requested: usize) -> Flow {
    Flow::Failed(crate::body::BodyFailure::Capacity { requested })
}

fn reserve_failure(error: IntegerReserveError) -> Result<Flow, InternalFault> {
    match error {
        IntegerReserveError::Allocation { requested } => {
            Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
                requested,
            }))
        }
        IntegerReserveError::Denied => Err(fault("decimal-kernel-permit-denied")),
    }
}

pub(super) fn value_funding_failure(
    error: filament_exact::ValueFundingError<core::convert::Infallible>,
) -> Result<Flow, InternalFault> {
    match error {
        filament_exact::IdentityCopyError::Policy(never) => match never {},
        filament_exact::IdentityCopyError::Capacity { requested } => {
            Ok(capacity_failure(requested))
        }
        filament_exact::IdentityCopyError::Allocation { requested } => {
            Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
                requested,
            }))
        }
    }
}

pub(super) fn value_copy_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::ValueCopyV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::ValueCopyV2Error as Copy;
    match error {
        Copy::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        Copy::Admission(result) => {
            admission_flow(machine, result, "value-copy-admission-unexpectedly-granted")
        }
        Copy::CancellationObserved => {
            cancellation_flow(machine, "value-copy-cancellation-without-cursor-record")
        }
        Copy::SizeOverflow => Ok(capacity_failure(usize::MAX)),
        Copy::Physical(error) => value_funding_failure(error),
        Copy::ReservationDenied => Err(fault("value-copy-permit-denied")),
    }
}

pub(super) fn text_compare_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::TextCompareV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::TextCompareV2Error as Text;
    match error {
        Text::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        Text::Admission(result) => {
            admission_flow(machine, result, "text-admission-unexpectedly-granted")
        }
        Text::CancellationObserved => {
            cancellation_flow(machine, "text-cancellation-without-cursor-record")
        }
        Text::SizeOverflow => Ok(capacity_failure(usize::MAX)),
        Text::IllTyped(_) => Err(fault("checked-equality-text-schedule-mismatch")),
    }
}

pub(super) fn integer_seam_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::IntegerSeamV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::IntegerSeamV2Error as Seam;
    match error {
        Seam::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        Seam::Admission(result) => admission_flow(
            machine,
            result,
            "integer-seam-admission-unexpectedly-granted",
        ),
        Seam::CancellationObserved => {
            cancellation_flow(machine, "integer-seam-cancellation-without-cursor-record")
        }
        Seam::Kernel(error) => reserve_failure(error),
        Seam::SizeOverflow => Ok(capacity_failure(usize::MAX)),
    }
}

fn integer_v2_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::IntegerV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::IntegerV2Error as IntegerError;

    match error {
        IntegerError::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        IntegerError::Admission(result) => admission_flow(
            machine,
            result,
            "decimal-integer-admission-unexpectedly-granted",
        ),
        IntegerError::CancellationObserved => cancellation_flow(
            machine,
            "decimal-integer-cancellation-without-cursor-record",
        ),
        IntegerError::Kernel(error) => reserve_failure(error),
        IntegerError::SizeOverflow => Ok(capacity_failure(usize::MAX)),
        IntegerError::CursorMismatch { .. }
        | IntegerError::InvalidPhysicalChunkWidth
        | IntegerError::NativeFallbackRequired
        | IntegerError::DomainRefused => Err(fault("decimal-integer-kernel-failure")),
    }
}

fn division_v2_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::DivisionV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::DivisionV2Error as DivisionError;

    match error {
        DivisionError::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        DivisionError::Admission(result) => admission_flow(
            machine,
            result,
            "decimal-division-admission-unexpectedly-granted",
        ),
        DivisionError::CancellationObserved => cancellation_flow(
            machine,
            "decimal-division-cancellation-without-cursor-record",
        ),
        DivisionError::PhysicalInteger(error) => reserve_failure(error),
        DivisionError::PhysicalValue(error) => value_funding_failure(error),
        DivisionError::SizeOverflow => Ok(capacity_failure(usize::MAX)),
        DivisionError::Undefined(_) | DivisionError::Refused(_) => {
            Err(fault("decimal-division-kernel-failure"))
        }
    }
}

pub(super) fn order_numbers_v2_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::OrderNumbersV2Error,
) -> Result<Flow, InternalFault> {
    match error {
        filament_exact::OrderNumbersV2Error::Integer(error) => integer_v2_error(machine, error),
        filament_exact::OrderNumbersV2Error::Rational(error) => {
            rational_order_error(machine, error)
        }
        filament_exact::OrderNumbersV2Error::Decimal(error) => {
            decimal_order_v2_error(machine, error)
        }
        filament_exact::OrderNumbersV2Error::Physical(error) => value_funding_failure(error),
    }
}

fn decimal_order_v2_error(
    machine: &mut Machine<'_, '_>,
    error: filament_exact::DecimalOrderV2Error,
) -> Result<Flow, InternalFault> {
    use filament_exact::DecimalOrderV2Error as DecimalOrderError;

    match error {
        DecimalOrderError::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        DecimalOrderError::Admission(result) => admission_flow(
            machine,
            result,
            "decimal-order-admission-unexpectedly-granted",
        ),
        DecimalOrderError::CancellationObserved => {
            cancellation_flow(machine, "decimal-order-cancellation-without-cursor-record")
        }
        DecimalOrderError::Kernel(error) => reserve_failure(error),
        DecimalOrderError::Physical(error) => value_funding_failure(error),
        DecimalOrderError::CapacityBoundExceeded => Ok(capacity_failure(usize::MAX)),
        DecimalOrderError::SizeOverflow => Ok(capacity_failure(usize::MAX)),
    }
}

/// An integer `n` converted into `target` at its minimum scale, with result
/// retention owned by the containing equality route.
fn integer_to_decimal(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    n: &Integer,
    target: &DecimalType,
) -> Result<Flow, InternalFault> {
    let ordinal = next_ordinal(machine)?;
    let next = machine.next_pending(ordinal)?;
    let pending_for = |ordinal| EventDescriptor {
        stream_ordinal: ordinal,
        ..next.clone()
    };
    let mut before = no_value_funding;
    let result = integer_to_decimal_unretained_v2_with_funding(
        n,
        target,
        machine.cursor,
        pending_for,
        &mut before,
    );
    match result {
        Ok(Outcome::Completed(result)) => {
            let continuation = next_pending(machine)?;
            let pending_for = |ordinal| EventDescriptor {
                stream_ordinal: ordinal,
                ..continuation.clone()
            };
            let mut before = no_value_funding;
            match decimal_type_contains_v2_with_funding(
                target,
                result.value(),
                machine.cursor,
                pending_for,
                &mut before,
            ) {
                Ok(true) => Ok(finish_decimal(machine, node, Outcome::Completed(result))),
                Ok(false) => Ok(finish_decimal(
                    machine,
                    node,
                    Outcome::Refused(filament_exact::Refusal::DecimalOutOfDomain {
                        target: Box::new(target.clone()),
                    }),
                )),
                Err(V2Funded::Accounting(error)) => decimal_v2_error(machine, error),
                Err(V2Funded::Funding(never)) => match never {},
            }
        }
        Ok(outcome) => Ok(finish_decimal(machine, node, outcome)),
        Err(V2Funded::Accounting(error)) => decimal_v2_error(machine, error),
        Err(V2Funded::Funding(never)) => match never {},
    }
}

fn no_value_funding(_: ValueFundingRequest) -> Result<(), Infallible> {
    Ok(())
}

fn next_ordinal(machine: &Machine<'_, '_>) -> Result<u64, InternalFault> {
    machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))
}

fn decimal_funded(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    result: Result<Outcome<DecimalResult>, V2Funded<Infallible, DecimalV2Error>>,
) -> Result<Flow, InternalFault> {
    match result {
        Ok(outcome) => Ok(finish_decimal(machine, node, outcome)),
        Err(V2Funded::Accounting(error)) => decimal_v2_error(machine, error),
        Err(V2Funded::Funding(never)) => match never {},
    }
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

pub(super) fn ieee_stop(
    machine: &mut Machine<'_, '_>,
    error: IeeeV2Error,
) -> Result<Flow, InternalFault> {
    let stop = match error {
        IeeeV2Error::Preflight(stopped) => {
            super::machine::stop_from_preflight(stopped, machine.cursor)
        }
        IeeeV2Error::Admission(result) => {
            match super::machine::stop_from_admission(result, machine.cursor) {
                Ok(()) => return Err(fault("ieee-admission-unexpectedly-granted")),
                Err(stop) => stop,
            }
        }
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
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let continuation = machine.next_pending(ordinal)?;
    let describe = |stream_ordinal| EventDescriptor {
        stream_ordinal,
        ..continuation.clone()
    };
    let mut before = no_value_funding;
    match filament_semantic_value::quantity::evaluate_quantity_with_funding(
        operation,
        machine.cursor,
        &describe,
        &mut before,
    ) {
        Ok(Ok(outcome)) => Ok(machine.finish(node, map_outcome(outcome, Value::Quantity))),
        Ok(Err(filament_semantic_value::quantity::QuantityRefusal::IllTyped(_))) => {
            Err(fault("quantity-operation-ill-typed"))
        }
        Ok(Err(filament_semantic_value::quantity::QuantityRefusal::Identity(_))) => {
            Err(fault("quantity-operation-identity-refused"))
        }
        Err(filament_semantic_value::declaration::CheckedValueError::Accounting(stop)) => {
            Ok(Flow::AccountingStop(Box::new(stop.into())))
        }
        Err(filament_semantic_value::declaration::CheckedValueError::Native(error)) => {
            value_funding_failure(error)
        }
        Err(filament_semantic_value::declaration::CheckedValueError::Semantic(stop)) => {
            let outcome = filament_semantic_value::stop::outcome_from_stop(Err(stop));
            Ok(machine.finish(node, map_outcome(outcome, Value::Quantity)))
        }
        Err(filament_semantic_value::declaration::CheckedValueError::Exact {
            error,
            pending: _,
            paid: _,
        }) => match error {
            filament_semantic_value::declaration::CheckedExactError::RationalArithmetic(error) => {
                rational_v2_error(machine, error)
            }
            filament_semantic_value::declaration::CheckedExactError::RationalPower(error) => {
                rational_pow_error(machine, error)
            }
            filament_semantic_value::declaration::CheckedExactError::RationalOrder(error) => {
                rational_order_error(machine, error)
            }
            _ => Err(fault("quantity-operation-unexpected-exact-stop")),
        },
    }
}

/// Cursor blocker: Exact exposes no quantity scaling entrypoint that accounts
/// for unit reads, arithmetic, and result retention through the caller's
/// Cursor.
fn scale_quantity(
    _machine: &mut Machine<'_, '_>,
    _node: CheckedNode<'_>,
    _operands: &[Value],
    _divide: bool,
) -> Result<Flow, InternalFault> {
    Err(fault("exact-quantity-scaling-cursor-api-unavailable"))
}

/// Convert a checked Decimal into its exact Rational representation.
fn decimal_to_rational(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    source: &Decimal,
) -> Result<Flow, InternalFault> {
    let ordinal = next_ordinal(machine)?;
    let next = machine.next_pending(ordinal)?;
    let pending_for = |ordinal| EventDescriptor {
        stream_ordinal: ordinal,
        ..next.clone()
    };
    let mut before = no_value_funding;
    let result =
        decimal_to_rational_v2_with_funding(source, machine.cursor, pending_for, &mut before);
    rational_funded(machine, node, result)
}

/// Convert a Rational to the target Decimal through the unretained route; the
/// containing checked equality owns the result retention.
fn rational_to_decimal(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    source: &Rational,
    target: &DecimalType,
) -> Result<Flow, InternalFault> {
    let ordinal = next_ordinal(machine)?;
    let next = machine.next_pending(ordinal)?;
    let pending_for = |ordinal| EventDescriptor {
        stream_ordinal: ordinal,
        ..next.clone()
    };
    let mut before = no_value_funding;
    let result = rational_to_decimal_unretained_v2_with_funding(
        target,
        source,
        machine.cursor,
        pending_for,
        &mut before,
    );
    decimal_funded(machine, node, result)
}

fn round_decimal(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    source: &Decimal,
    target: &DecimalType,
) -> Result<Flow, InternalFault> {
    let ordinal = next_ordinal(machine)?;
    let next = machine.next_pending(ordinal)?;
    let pending_for = |stream_ordinal| EventDescriptor {
        stream_ordinal,
        ..next.clone()
    };
    let mut before = no_value_funding;
    let result = round_decimal_unretained_v2_with_funding(
        source,
        target,
        machine.cursor,
        pending_for,
        &mut before,
    );
    decimal_funded(machine, node, result)
}

fn rational_funded(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    result: Result<Outcome<Rational>, V2Funded<Infallible, DecimalV2Error>>,
) -> Result<Flow, InternalFault> {
    match result {
        Ok(outcome) => Ok(machine.finish(node, map_outcome(outcome, Value::Rational))),
        Err(V2Funded::Accounting(error)) => decimal_v2_error(machine, error),
        Err(V2Funded::Funding(never)) => match never {},
    }
}

fn rational_domain_error(
    machine: &mut Machine<'_, '_>,
    error: IeeeRationalV2Error,
) -> Result<Flow, InternalFault> {
    match error {
        IeeeRationalV2Error::Preflight(stop) => Ok(Flow::AccountingStop(Box::new(
            super::machine::stop_from_preflight(stop, machine.cursor),
        ))),
        IeeeRationalV2Error::Admission(result) => admission_flow(
            machine,
            result,
            "ieee-rational-admission-unexpectedly-granted",
        ),
        IeeeRationalV2Error::CancellationObserved => {
            cancellation_flow(machine, "ieee-rational-cancellation-without-cursor-record")
        }
        IeeeRationalV2Error::Kernel(error) => reserve_failure(error),
        IeeeRationalV2Error::SizeOverflow => Ok(capacity_failure(usize::MAX)),
    }
}

fn ieee_to_rational(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    value: IeeeValue,
    domain: &RationalDomain,
) -> Result<Flow, InternalFault> {
    let grants = match ieee_to_rational_unretained_v2_grants(value) {
        Ok(grants) => grants,
        Err(error) => return rational_domain_error(machine, error),
    };
    let Some(ordinal) = machine.cursor.pending().stream_ordinal.checked_add(grants) else {
        return Ok(capacity_failure(usize::MAX));
    };
    let next = machine.next_pending(ordinal)?;
    let mut before = no_value_funding;
    let result = ieee_to_rational_unretained_v2_with_funding(
        value,
        Some(domain),
        machine.cursor,
        next,
        &mut before,
    );
    match result {
        Ok(Ok(outcome)) => Ok(machine.finish(node, map_outcome(outcome, Value::Rational))),
        Ok(Err(_)) => Err(fault("ieee-rational-operand-ill-typed")),
        Err(V2Funded::Accounting(error)) => rational_domain_error(machine, error),
        Err(V2Funded::Funding(never)) => match never {},
    }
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
                return integer_to_decimal(machine, node, &integer, target);
            }
            (ValueType::Decimal(target), Value::Rational(rational)) if rational.is_integer() => {
                return integer_to_decimal(machine, node, rational.numerator(), target);
            }
            (ValueType::Decimal(target), Value::Rational(rational)) => {
                return rational_to_decimal(machine, node, &rational, target);
            }
            (ValueType::Rational(_), Value::Decimal(decimal)) => {
                return decimal_to_rational(machine, node, &decimal);
            }
            (ValueType::Decimal(target), Value::Decimal(decimal)) => {
                return round_decimal(machine, node, &decimal, target);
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
                let source = table
                    .resolve(&quantity)
                    .ok_or_else(|| fault("quantity-conversion-source-unit-unresolved"))?;
                let unit = table
                    .get(id.clone())
                    .ok_or_else(|| fault("quantity-conversion-target-unit-unresolved"))?;
                let ordinal = next_ordinal(machine)?;
                let pending = machine.next_pending(ordinal)?;
                let describe = |stream_ordinal| EventDescriptor {
                    stream_ordinal,
                    ..pending.clone()
                };
                let mut before = no_value_funding;
                let converted = filament_semantic_value::quantity::convert_quantity_with_funding(
                    source,
                    unit,
                    &QuantityTarget::Exact,
                    machine.cursor,
                    &describe,
                    &mut before,
                );
                match converted {
                    Ok(Ok(Outcome::Completed(conversion))) => {
                        let mut before = no_value_funding;
                        match conversion.identified_quantity_with_funding(
                            filament_canonical::Limits::new(16_777_216),
                            &mut before,
                        ) {
                            Ok(Ok((quantity, _identified_unit))) => Value::Quantity(quantity),
                            Ok(Err(_)) => return Err(fault("quantity-conversion-handoff-refused")),
                            Err(error) => return value_funding_failure(error),
                        }
                    }
                    Ok(Ok(outcome)) => {
                        return Ok(machine.finish(
                            node,
                            map_outcome(outcome, |_| Value::Quantity(quantity.clone())),
                        ));
                    }
                    Ok(Err(_)) => return Err(fault("quantity-conversion-ill-typed")),
                    Err(filament_semantic_value::declaration::CheckedValueError::Accounting(
                        stop,
                    )) => {
                        return Ok(Flow::AccountingStop(Box::new(stop.into())));
                    }
                    Err(filament_semantic_value::declaration::CheckedValueError::Native(error)) => {
                        return value_funding_failure(error);
                    }
                    Err(filament_semantic_value::declaration::CheckedValueError::Semantic(
                        stop,
                    )) => {
                        let outcome = filament_semantic_value::stop::outcome_from_stop::<
                            filament_exact::Quantity,
                        >(Err(stop));
                        return Ok(machine.finish(
                            node,
                            map_outcome(outcome, |_| Value::Quantity(quantity.clone())),
                        ));
                    }
                    Err(filament_semantic_value::declaration::CheckedValueError::Exact {
                        error,
                        pending: _,
                        paid: _,
                    }) => {
                        return match error {
                            filament_semantic_value::declaration::CheckedExactError::RationalArithmetic(error) => {
                                rational_v2_error(machine, error)
                            }
                            filament_semantic_value::declaration::CheckedExactError::RationalPower(error) => {
                                rational_pow_error(machine, error)
                            }
                            filament_semantic_value::declaration::CheckedExactError::RationalOrder(error) => {
                                rational_order_error(machine, error)
                            }
                            _ => Err(fault("quantity-conversion-unexpected-exact-stop")),
                        };
                    }
                }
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
            let pending = next_pending(machine)?;
            let mut permit = Permit;
            let outcome = evaluate_rational_arithmetic_v2(
                RationalArithmetic::Divide(&left, &right),
                Some(domain),
                machine.cursor,
                pending,
                &mut permit,
            );
            match outcome {
                Ok(outcome) => Ok(machine.finish(node, map_outcome(outcome, Value::Rational))),
                Err(error) => rational_v2_error(machine, error),
            }
        }
        NodeKind::Rational {
            operator, domain, ..
        } => {
            let operands = machine.pop_many(2)?;
            let (left, right) = (rational(&operands[0])?, rational(&operands[1])?);
            let pending = next_pending(machine)?;
            let mut permit = Permit;
            let outcome = evaluate_rational_arithmetic_v2(
                rational_operation(*operator, left, right),
                Some(domain),
                machine.cursor,
                pending,
                &mut permit,
            );
            match outcome {
                Ok(outcome) => Ok(machine.finish(node, map_outcome(outcome, Value::Rational))),
                Err(error) => rational_v2_error(machine, error),
            }
        }
        NodeKind::RationalNegate(_, domain) => {
            let operands = machine.pop_many(1)?;
            let pending = next_pending(machine)?;
            let mut permit = Permit;
            let outcome = evaluate_rational_arithmetic_v2(
                RationalArithmetic::Negate(rational(&operands[0])?),
                Some(domain),
                machine.cursor,
                pending,
                &mut permit,
            );
            match outcome {
                Ok(outcome) => Ok(machine.finish(node, map_outcome(outcome, Value::Rational))),
                Err(error) => rational_v2_error(machine, error),
            }
        }
        NodeKind::Decimal {
            operator, target, ..
        } => {
            let operands = machine.pop_many(2)?;
            let (left, right) = (decimal(&operands[0])?, decimal(&operands[1])?);
            decimal_v2(
                machine,
                node,
                decimal_operation(*operator, left, right),
                target,
            )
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
                Value::Decimal(source) => round_decimal(machine, node, source, target),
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
                        rational_to_decimal(machine, node, source, target)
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
            ieee_to_rational(machine, node, float(&operands[0])?, domain)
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
