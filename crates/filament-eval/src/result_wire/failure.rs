// SPDX-License-Identifier: AGPL-3.0-or-later
//! Application failures preserve their native category and the owning payload.

use filament_canonical::{Node, NodeRef, Sink, Writer};
use filament_exact::{CancelCause, Needed};
use filament_semantic_value::{call::InputRefusal, catalog::InternalFault};
use ix_trace_rs::implements;

use crate::{BodyFailure, CallFailure, PrepareLimitReached, PrepareSetting};

use super::{
    array, count, fields, read_optional, text, write_count, write_optional, FaultIdentity,
    ResultOwners, ResultReadScope, ResultWireError, WireResult,
};

/// Write one native call-input refusal as a variant tag and its typed payload.
#[implements("FSL-FR-1059-AC-3")]
pub fn write_input_refusal<S: Sink + ?Sized>(
    refusal: &InputRefusal,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match refusal {
        InputRefusal::UnknownFunction(name) => {
            writer.string("unknown-function")?;
            writer.string(name)?;
        }
        InputRefusal::Arity { declared, supplied } => {
            writer.string("arity")?;
            writer.begin_array()?;
            write_count(writer, filament_exact::length_amount(*declared))?;
            write_count(writer, filament_exact::length_amount(*supplied))?;
            writer.end_array()?;
        }
        InputRefusal::WrongValueKind { parameter } => {
            writer.string("wrong-value-kind")?;
            write_count(writer, filament_exact::length_amount(*parameter))?;
        }
        InputRefusal::DanglingReference { parameter } => {
            writer.string("dangling-reference")?;
            write_count(writer, filament_exact::length_amount(*parameter))?;
        }
        InputRefusal::UnknownClause(name) => {
            writer.string("unknown-clause")?;
            writer.string(name)?;
        }
        InputRefusal::ObservationsMismatch => {
            writer.string("observations-mismatch")?;
            writer.null()?;
        }
        InputRefusal::DuplicateClause(name) => {
            writer.string("duplicate-clause")?;
            writer.string(name)?;
        }
    }
    Ok(writer.end_array()?)
}

/// Read one native call-input refusal, reserving any name in the result owner.
#[implements("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
pub fn read_input_refusal(
    value: NodeRef<'_>,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<InputRefusal> {
    scope.bounds().poll()?;
    let [tag, detail] = fields(value)?;
    Ok(match text(tag)? {
        "unknown-function" => InputRefusal::UnknownFunction(scope.copy_text(text(detail)?)?),
        "arity" => {
            let [declared, supplied] = fields(detail)?;
            InputRefusal::Arity {
                declared: index(declared)?,
                supplied: index(supplied)?,
            }
        }
        "wrong-value-kind" => InputRefusal::WrongValueKind {
            parameter: index(detail)?,
        },
        "dangling-reference" => InputRefusal::DanglingReference {
            parameter: index(detail)?,
        },
        "unknown-clause" => InputRefusal::UnknownClause(scope.copy_text(text(detail)?)?),
        "observations-mismatch" if matches!(detail.node(), Node::Null) => {
            InputRefusal::ObservationsMismatch
        }
        "duplicate-clause" => InputRefusal::DuplicateClause(scope.copy_text(text(detail)?)?),
        _ => return Err(ResultWireError::Invalid),
    })
}

pub(super) fn write<S: Sink + ?Sized>(
    failure: &CallFailure,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match failure {
        CallFailure::Input(cause) => {
            writer.string("input")?;
            owners.write(cause, writer)?;
        }
        CallFailure::Admission(cause) => {
            writer.string("admission")?;
            owners.write(cause.as_ref(), writer)?;
        }
        CallFailure::Fault(cause) => {
            writer.string("fault")?;
            write_fault(cause, owners, writer)?;
        }
        CallFailure::Body(cause) => {
            writer.string("body")?;
            write_body(cause, owners, writer)?;
        }
        CallFailure::Cancelled(cause) => {
            writer.string("cancelled")?;
            writer.string(cancel_tag(*cause))?;
        }
        CallFailure::Storage { parameter, stop } => {
            writer.string("storage")?;
            writer.begin_array()?;
            write_count(writer, filament_exact::length_amount(*parameter))?;
            owners.write(stop, writer)?;
            writer.end_array()?;
        }
        CallFailure::Supplied(cause) => {
            writer.string("supplied")?;
            owners.write(cause.as_ref(), writer)?;
        }
        CallFailure::UnsupportedHelper(cause) => {
            writer.string("unsupported-helper")?;
            owners.write(cause.as_ref(), writer)?;
        }
        CallFailure::Unsupported(cause) => {
            writer.string("unsupported")?;
            owners.write(cause, writer)?;
        }
        CallFailure::Limit(cause) => {
            writer.string("prepare-limit")?;
            writer.begin_array()?;
            writer.string(cause.setting.name())?;
            write_count(writer, cause.bound)?;
            write_count(writer, cause.actual)?;
            writer.end_array()?;
        }
    }
    Ok(writer.end_array()?)
}

pub(super) fn read(
    value: NodeRef<'_>,
    owners: &impl ResultOwners,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<CallFailure> {
    let [tag, detail] = fields(value)?;
    Ok(match text(tag)? {
        "input" => CallFailure::Input(owners.read(detail, scope)?),
        "admission" => {
            let cause = owners.read(detail, scope)?;
            CallFailure::Admission(scope.boxed(cause)?)
        }
        "fault" => CallFailure::Fault(read_fault(detail, owners, scope)?),
        "body" => {
            let cause = read_body(detail, owners, scope)?;
            CallFailure::Body(scope.boxed(cause)?)
        }
        "cancelled" => CallFailure::Cancelled(read_cancel(detail)?),
        "storage" => {
            let [parameter, stop] = fields(detail)?;
            CallFailure::Storage {
                parameter: index(parameter)?,
                stop: owners.read(stop, scope)?,
            }
        }
        "supplied" => {
            let cause = owners.read(detail, scope)?;
            CallFailure::Supplied(scope.boxed(cause)?)
        }
        "unsupported-helper" => {
            let cause = owners.read(detail, scope)?;
            CallFailure::UnsupportedHelper(scope.boxed(cause)?)
        }
        "unsupported" => CallFailure::Unsupported(owners.read(detail, scope)?),
        "prepare-limit" => {
            let [setting, bound, actual] = fields(detail)?;
            let name = text(setting)?;
            let setting = [PrepareSetting::CompileWorkUnits, PrepareSetting::CodeBytes]
                .into_iter()
                .find(|setting| setting.name() == name)
                .ok_or(ResultWireError::Invalid)?;
            CallFailure::Limit(PrepareLimitReached {
                setting,
                bound: count(bound)?,
                actual: count(actual)?,
            })
        }
        _ => return Err(ResultWireError::Invalid),
    })
}

fn write_body<S: Sink + ?Sized>(
    body: &BodyFailure,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match body {
        BodyFailure::FsvEnvironment { failure } => {
            writer.string("environment")?;
            owners.write(failure, writer)?;
        }
        BodyFailure::Allocation { requested_bytes } => {
            writer.string("allocation")?;
            write_count(writer, filament_exact::length_amount(*requested_bytes))?;
        }
        BodyFailure::Capacity { requested } => {
            writer.string("capacity")?;
            write_needed(*requested, writer)?;
        }
        BodyFailure::Fault(fault) => {
            writer.string("fault")?;
            write_fault(fault, owners, writer)?;
        }
    }
    Ok(writer.end_array()?)
}

fn read_body(
    value: NodeRef<'_>,
    owners: &impl ResultOwners,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<BodyFailure> {
    let [tag, detail] = fields(value)?;
    Ok(match text(tag)? {
        "environment" => BodyFailure::FsvEnvironment {
            failure: owners.read(detail, scope)?,
        },
        "allocation" => BodyFailure::Allocation {
            requested_bytes: index(detail)?,
        },
        "capacity" => BodyFailure::Capacity {
            requested: read_needed(detail)?,
        },
        "fault" => BodyFailure::Fault(read_fault(detail, owners, scope)?),
        _ => return Err(ResultWireError::Invalid),
    })
}

fn fault_identity(
    owners: &impl ResultOwners,
    stage: &str,
    invariant: &str,
) -> WireResult<FaultIdentity> {
    let identity = owners
        .fault_identity(stage, invariant)
        .ok_or(ResultWireError::UnsupportedOwner)?;
    if identity.stage != stage || identity.invariant != invariant {
        return Err(ResultWireError::Invalid);
    }
    Ok(identity)
}

fn write_fault<S: Sink + ?Sized>(
    cause: &InternalFault,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    let identity = fault_identity(owners, cause.stage(), cause.invariant())?;
    if identity.kernel_cause != cause.kernel_cause().is_some() {
        return Err(ResultWireError::Invalid);
    }
    writer.begin_array()?;
    writer.string(identity.stage)?;
    writer.string(identity.invariant)?;
    write_optional(cause.kernel_cause().as_ref(), owners, writer)?;
    writer.begin_array()?;
    for (key, value) in cause.named() {
        if !identity.fields.contains(key) {
            return Err(ResultWireError::Invalid);
        }
        writer.begin_array()?;
        writer.string(key)?;
        writer.string(value)?;
        writer.end_array()?;
    }
    writer.end_array()?;
    Ok(writer.end_array()?)
}

fn read_fault(
    node: NodeRef<'_>,
    owners: &impl ResultOwners,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<InternalFault> {
    let [stage, invariant, kernel, names] = fields(node)?;
    let identity = fault_identity(owners, text(stage)?, text(invariant)?)?;
    let kernel = read_optional(kernel, owners, scope)?;
    if identity.kernel_cause != kernel.is_some() {
        return Err(ResultWireError::Invalid);
    }
    let fault = match kernel {
        Some(cause) => InternalFault::from_kernel(identity.stage, identity.invariant, cause),
        None => InternalFault::new(identity.stage, identity.invariant),
    };
    let names = array(names)?;
    let mut named = scope.list(names.len())?;
    for name in names {
        let [wire_key, value] = fields(name)?;
        let wire_key = text(wire_key)?;
        let key = identity
            .fields
            .iter()
            .copied()
            .find(|key| *key == wire_key)
            .ok_or(ResultWireError::Invalid)?;
        named.push((key, scope.copy_text(text(value)?)?));
    }
    Ok(fault.with_named(named))
}

fn index(node: NodeRef<'_>) -> WireResult<usize> {
    usize::try_from(count(node)?).map_err(|_| ResultWireError::Invalid)
}

fn cancel_tag(cause: CancelCause) -> &'static str {
    match cause {
        CancelCause::Requested => "requested",
        CancelCause::Deadline => "deadline",
    }
}

fn read_cancel(node: NodeRef<'_>) -> WireResult<CancelCause> {
    match text(node)? {
        "requested" => Ok(CancelCause::Requested),
        "deadline" => Ok(CancelCause::Deadline),
        _ => Err(ResultWireError::Invalid),
    }
}

fn write_needed<S: Sink + ?Sized>(needed: Needed, writer: &mut Writer<'_, S>) -> WireResult<()> {
    writer.begin_array()?;
    match needed {
        Needed::Exact(amount) => {
            writer.string("exact")?;
            write_count(writer, amount)?;
        }
        Needed::AtLeast(amount) => {
            writer.string("at-least")?;
            write_count(writer, amount)?;
        }
        Needed::Unrepresentable => writer.string("unrepresentable")?,
    }
    Ok(writer.end_array()?)
}

fn read_needed(node: NodeRef<'_>) -> WireResult<Needed> {
    let mut items = array(node)?;
    let tag = items.next().ok_or(ResultWireError::Invalid)?;
    match (text(tag)?, items.next(), items.next()) {
        ("exact", Some(amount), None) => Ok(Needed::Exact(count(amount)?)),
        ("at-least", Some(amount), None) => Ok(Needed::AtLeast(count(amount)?)),
        ("unrepresentable", None, None) => Ok(Needed::Unrepresentable),
        _ => Err(ResultWireError::Invalid),
    }
}
