// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native unsupported-entry payloads, composed with checked leaf owners.

use filament_canonical::{Node, NodeRef, Sink, Writer};
use filament_exact::{NodeKey, ValueType};
use filament_semantic_value::location::ExpressionLocation;
use ix_trace_rs::implements;

use crate::{
    EnvironmentRefusal, ExecutionBackendChoice, UnsupportedCause, UnsupportedEntry,
    UntranslatableConstruct, UntranslatableLocation,
};

use super::{
    fields, index, text, write_count, ResultLeaf, ResultReadScope, ResultWireError, WireResult,
};

/// Write the native backend identity and unsupported cause.
#[implements("FSL-FR-1059-AC-3")]
pub fn write_unsupported_entry<S: Sink + ?Sized>(
    entry: &UnsupportedEntry,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ExpressionLocation> + ResultLeaf<ValueType>),
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    writer.string(entry.backend.name())?;
    write_unsupported_cause(&entry.cause, owners, writer)?;
    Ok(writer.end_array()?)
}

/// Read the native backend identity and unsupported cause.
#[implements("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
pub fn read_unsupported_entry(
    value: NodeRef<'_>,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ExpressionLocation> + ResultLeaf<ValueType>),
    scope: &mut ResultReadScope<'_>,
) -> WireResult<UnsupportedEntry> {
    let [backend, cause] = fields(value)?;
    let backend = match text(backend)? {
        "interpreter" => ExecutionBackendChoice::Interpreter,
        "aot" => ExecutionBackendChoice::Aot,
        "jit" => ExecutionBackendChoice::Jit,
        _ => return Err(ResultWireError::Invalid),
    };
    Ok(UnsupportedEntry {
        backend,
        cause: read_unsupported_cause(cause, owners, scope)?,
    })
}

/// Write the native cause's variant and exact payload.
pub fn write_unsupported_cause<S: Sink + ?Sized>(
    cause: &UnsupportedCause,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ExpressionLocation> + ResultLeaf<ValueType>),
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match cause {
        UnsupportedCause::NotSupplied => {
            writer.string("not-supplied")?;
            writer.null()?;
        }
        UnsupportedCause::EnvironmentRefused(EnvironmentRefusal::ExecutableMemoryRefused) => {
            writer.string("environment-refused")?;
            writer.string("executable-memory-refused")?;
        }
        UnsupportedCause::Untranslatable {
            construct,
            location,
        } => {
            writer.string("untranslatable")?;
            writer.begin_array()?;
            write_construct(construct, owners, writer)?;
            write_untranslatable_location(location, owners, writer)?;
            writer.end_array()?;
        }
    }
    Ok(writer.end_array()?)
}

/// Read the native cause under the caller's checked leaf owners.
pub fn read_unsupported_cause(
    value: NodeRef<'_>,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ExpressionLocation> + ResultLeaf<ValueType>),
    scope: &mut ResultReadScope<'_>,
) -> WireResult<UnsupportedCause> {
    scope.bounds().poll()?;
    let [tag, detail] = fields(value)?;
    Ok(match text(tag)? {
        "not-supplied" if matches!(detail.node(), Node::Null) => UnsupportedCause::NotSupplied,
        "environment-refused" if text(detail)? == "executable-memory-refused" => {
            UnsupportedCause::EnvironmentRefused(EnvironmentRefusal::ExecutableMemoryRefused)
        }
        "untranslatable" => {
            let [construct, location] = fields(detail)?;
            UnsupportedCause::Untranslatable {
                construct: read_construct(construct, owners, scope)?,
                location: read_untranslatable_location(location, owners, scope)?,
            }
        }
        _ => return Err(ResultWireError::Invalid),
    })
}

/// Write either a checked expression location or a function identity and slot.
pub fn write_untranslatable_location<S: Sink + ?Sized>(
    location: &UntranslatableLocation,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ExpressionLocation>),
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match location {
        UntranslatableLocation::Expression(expression) => {
            writer.string("expression")?;
            owners.write(expression, writer)?;
        }
        UntranslatableLocation::FunctionParameter { function, slot } => {
            writer.string("function-parameter")?;
            writer.begin_array()?;
            owners.write(function, writer)?;
            write_count(writer, filament_exact::length_amount(*slot))?;
            writer.end_array()?;
        }
    }
    Ok(writer.end_array()?)
}

/// Read either native location, resolving its checked identity through its owner.
pub fn read_untranslatable_location(
    value: NodeRef<'_>,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ExpressionLocation>),
    scope: &mut ResultReadScope<'_>,
) -> WireResult<UntranslatableLocation> {
    scope.bounds().poll()?;
    let [tag, detail] = fields(value)?;
    Ok(match text(tag)? {
        "expression" => UntranslatableLocation::Expression(owners.read(detail, scope)?),
        "function-parameter" => {
            let [function, slot] = fields(detail)?;
            UntranslatableLocation::FunctionParameter {
                function: owners.read(function, scope)?,
                slot: index(slot)?,
            }
        }
        _ => return Err(ResultWireError::Invalid),
    })
}

fn write_construct<S: Sink + ?Sized>(
    construct: &UntranslatableConstruct,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ValueType>),
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match construct {
        UntranslatableConstruct::ExpressionForm(name) => {
            writer.string("expression-form")?;
            writer.string(name)?;
        }
        UntranslatableConstruct::ValueType(value_type) => {
            writer.string("value-type")?;
            owners.write(value_type.as_ref(), writer)?;
        }
        UntranslatableConstruct::Operation(operation) => {
            writer.string("operation")?;
            owners.write(operation, writer)?;
        }
    }
    Ok(writer.end_array()?)
}

fn read_construct(
    value: NodeRef<'_>,
    owners: &(impl ResultLeaf<NodeKey> + ResultLeaf<ValueType>),
    scope: &mut ResultReadScope<'_>,
) -> WireResult<UntranslatableConstruct> {
    let [tag, detail] = fields(value)?;
    Ok(match text(tag)? {
        "expression-form" => {
            UntranslatableConstruct::ExpressionForm(scope.copy_text(text(detail)?)?)
        }
        "value-type" => {
            let value_type = owners.read(detail, scope)?;
            UntranslatableConstruct::ValueType(scope.boxed(value_type)?)
        }
        "operation" => UntranslatableConstruct::Operation(owners.read(detail, scope)?),
        _ => return Err(ResultWireError::Invalid),
    })
}
