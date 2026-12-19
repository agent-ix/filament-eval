// SPDX-License-Identifier: AGPL-3.0-or-later
//! Argument admission (FR-403, "Argument admission"): the pre-dispatch checks
//! of the arguments of an application, and of the arguments a body requests.
//!
//! `Begin` admits through a supplied-value run at the default limits over the
//! execution's bounds and builder budget, so a cancellation the caller's handle
//! carries ends `Begin` with `CallFailure::Cancelled`.

use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{ObjectReference, Value, ValueType};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::declaration::{EnvironmentError, TypeEnvironment};
use filament_semantic_value::supplied_stop::{SuppliedLimits, SuppliedPhase, SuppliedRun};

use crate::closure::RequestRefusal;
use crate::exec::Exec;
use crate::result::CallFailure;

use super::env::ValueEnvironment;

/// One declared parameter: its name and type.
pub(crate) type Parameters<'a> = &'a [(String, ValueType)];

/// Admit the completed `arguments` of an application, in order, against the
/// declared `parameters`: arity, then for each parameter its `Population`
/// binding or its type membership, then its references.
///
/// # Errors
///
/// The pre-dispatch failure of the first argument that is not admitted.
pub(crate) fn admit_arguments(
    types: &TypeEnvironment,
    parameters: Parameters<'_>,
    arguments: &[Value],
    environment: &dyn ValueEnvironment,
    exec: &Exec<'_>,
) -> Result<(), CallFailure> {
    if parameters.len() != arguments.len() {
        return Err(InputRefusal::Arity {
            declared: parameters.len(),
            supplied: arguments.len(),
        }
        .into());
    }
    let mut run = SuppliedRun::new(
        SuppliedLimits::default(),
        exec.bounds().clone(),
        exec.builder().clone(),
    )
    .map_err(CallFailure::Supplied)?;
    for (parameter, ((_, declared), argument)) in parameters.iter().zip(arguments).enumerate() {
        if let ValueType::Population(maximum) = declared {
            if !population_admitted(*maximum, argument, environment) {
                return Err(InputRefusal::WrongValueKind { parameter }.into());
            }
        } else {
            run.admit(
                SuppliedPhase::Admission,
                parameter,
                types,
                declared,
                argument,
            )?;
        }
        if !environment.references_unresolved()
            && references(argument)
                .any(|reference| !environment.object_closure().contains(reference))
        {
            return Err(InputRefusal::DanglingReference { parameter }.into());
        }
    }
    Ok(())
}

/// Admit the arguments a body requests of a callee: the count, each
/// `Population` binding and each type membership. It runs no supplied-value
/// run and observes no cancellation.
///
/// # Errors
///
/// The refusal of the first argument that is not admitted.
pub(crate) fn admit_request(
    types: &TypeEnvironment,
    parameters: Parameters<'_>,
    arguments: &[Value],
    environment: &dyn ValueEnvironment,
    exec: &Exec<'_>,
) -> Result<(), RequestRefusal> {
    if parameters.len() != arguments.len() {
        return Err(RequestRefusal::NotAdmitted);
    }
    for (parameter, ((_, declared), argument)) in parameters.iter().zip(arguments).enumerate() {
        let admitted = if let ValueType::Population(maximum) = declared {
            population_admitted(*maximum, argument, environment)
        } else {
            types
                .admits(declared, argument, exec.entry_bounds(), exec.builder())
                .map_err(|error| stopped(parameter, error))?
        };
        if !admitted {
            return Err(RequestRefusal::NotAdmitted);
        }
    }
    Ok(())
}

/// The refusal of a membership check that did not decide.
fn stopped(parameter: usize, error: EnvironmentError) -> RequestRefusal {
    match error {
        EnvironmentError::Stopped(stop) => RequestRefusal::Stopped { parameter, stop },
        EnvironmentError::Failure(failure) => RequestRefusal::Environment(failure),
    }
}

/// Whether `argument` is a `Population` value the environment resolves to a
/// binding of exactly the declared `maximum` (absence included).
fn population_admitted(
    maximum: Option<u64>,
    argument: &Value,
    environment: &dyn ValueEnvironment,
) -> bool {
    let Value::Population(population) = argument else {
        return false;
    };
    environment
        .population_binding(population)
        .is_some_and(|binding| binding.declared_maximum == maximum)
}

/// The object references held anywhere inside `value`, walked with an
/// explicit stack.
fn references(value: &Value) -> impl Iterator<Item = &ObjectReference> {
    let mut pending = alloc::vec![value];
    let mut found = Vec::new();
    while let Some(value) = pending.pop() {
        match value {
            Value::Reference(reference) => found.push(reference),
            Value::Option(option) => pending.extend(option.payload()),
            Value::Composite(composite) => {
                pending.extend(composite.slots().iter().filter_map(|slot| match slot {
                    filament_exact::FieldValue::Present(value) => Some(value),
                    filament_exact::FieldValue::Absent | filament_exact::FieldValue::Null => None,
                }));
            }
            Value::Union(union) => pending.extend(union.payload()),
            Value::Collection(collection) => pending.extend(collection.elements()),
            Value::Map(map) => {
                for (key, value) in map.entries() {
                    pending.push(key);
                    pending.push(value);
                }
            }
            Value::UnavailableSequenceOccurrence
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Rational(_)
            | Value::Decimal(_)
            | Value::Float(_)
            | Value::Quantity(_)
            | Value::Text(_)
            | Value::String(_)
            | Value::Bytes(_)
            | Value::JsonObject(_)
            | Value::ClockReference(_)
            | Value::Uuid(_)
            | Value::Timestamp(_)
            | Value::Enum(_)
            | Value::Population(_) => {}
        }
    }
    found.into_iter()
}
