// SPDX-License-Identifier: AGPL-3.0-or-later
//! The payload of `CallFailure::Unsupported` (FR-294, FR-296, FR-401): an
//! entry the chosen execution backend cannot run.

use alloc::boxed::Box;
use alloc::string::String;

use core::mem::size_of;

use filament_exact::{
    Bounds, Needed, NodeKey, PhysicalStop, Stop, StorageBudget, StorageLease, ValueType,
};
use filament_semantic_value::catalog::CatalogCode;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::implements;

/// The catalog code of an unsupported entry (QSpec FR-271).
const CODE: &str = "unimplemented_capability";
/// QSpec FR-272's cause when the caller supplied no such backend.
const CAUSE_NOT_SUPPLIED: &str = "backend-not-supplied";
/// QSpec FR-272's cause when the backend cannot translate a construct.
const CAUSE_UNTRANSLATABLE: &str = "untranslatable-entry";
/// QSpec FR-294's cause when the host refuses a resource a backend requires.
const CAUSE_ENVIRONMENT_REFUSED: &str = "environment-refused";

/// The execution backend a request chose (FR-296).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExecutionBackendChoice {
    /// The interpreter.
    #[default]
    Interpreter,
    /// The ahead-of-time compiler.
    Aot,
    /// The just-in-time compiler.
    Jit,
}

impl ExecutionBackendChoice {
    /// The lower-case name a diagnostic carries as its `backend` key.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Interpreter => "interpreter",
            Self::Aot => "aot",
            Self::Jit => "jit",
        }
    }
}

/// The construct of an entry that a backend cannot translate (FR-294).
#[derive(Debug, Eq, PartialEq)]
pub enum UntranslatableConstruct {
    /// A checked expression form, by its ADR-012 form name (`literal`,
    /// `operator`, `let`, `if`, `call`, `record`, `collection`, or the owning
    /// family's form name).
    ExpressionForm(String),
    /// A checked value type the backend has no representation for.
    ValueType(Box<ValueType>),
    /// The node key of a checked operation the backend does not implement.
    Operation(NodeKey),
}

impl UntranslatableConstruct {
    /// The construct kind a diagnostic carries as its `construct` key:
    /// `expression-form`, `value-type` or `operation`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::ExpressionForm(_) => "expression-form",
            Self::ValueType(_) => "value-type",
            Self::Operation(_) => "operation",
        }
    }

    /// The name a diagnostic carries as its `construct_name` key: the form
    /// name, the value type's canonical name, or the operation's node key.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::ExpressionForm(name) => name.clone(),
            Self::ValueType(value_type) => String::from(value_type_name(value_type.as_ref())),
            Self::Operation(key) => alloc::format!("{key:?}"),
        }
    }
}

/// A host resource refusal that prevents preparing every entry for a backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvironmentRefusal {
    /// The operating system refused executable memory for generated code.
    ExecutableMemoryRefused,
}

/// Where an untranslatable construct belongs.
///
/// Function parameters use their stable function identity and argument slot.
/// The checked public model intentionally omits source regions, so this
/// location does not carry a source span.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UntranslatableLocation {
    /// A checked expression location, including its expression-child path.
    Expression(ExpressionLocation),
    /// A declared function parameter, in argument order.
    FunctionParameter {
        /// Stable identity of the function declaring the parameter.
        function: NodeKey,
        /// Zero-based argument slot of the parameter.
        slot: usize,
    },
}

/// The canonical name of a value type's kind. The match has no wildcard, so a
/// new kernel type fails to compile here until it is named.
const fn value_type_name(value_type: &ValueType) -> &'static str {
    match value_type {
        ValueType::Boolean => "Boolean",
        ValueType::Integer => "Integer",
        ValueType::Int(_) => "Int",
        ValueType::Rational(_) => "Rational",
        ValueType::Decimal(_) => "Decimal",
        ValueType::Float(_) => "Float",
        ValueType::Quantity(_) => "Quantity",
        ValueType::CarriedQuantity(_) => "CarriedQuantity",
        ValueType::Text(_) => "Text",
        ValueType::Bytes => "Bytes",
        ValueType::JsonObject => "JsonObject",
        ValueType::String => "String",
        ValueType::Uuid => "Uuid",
        ValueType::Timestamp => "Timestamp",
        ValueType::Enum(_) => "Enum",
        ValueType::Option(_) => "Option",
        ValueType::Composite(_) => "Composite",
        ValueType::Collection(_) => "Collection",
        ValueType::Map(_) => "Map",
        ValueType::BoundedQuantity(_) => "BoundedQuantity",
        ValueType::Reference(_) => "Reference",
        ValueType::Population(_) => "Population",
        ValueType::ClockReference => "ClockReference",
    }
}

/// Why a backend did not run an entry (FR-294).
#[derive(Debug, Eq, PartialEq)]
pub enum UnsupportedCause {
    /// The caller supplied no such backend (FR-296).
    NotSupplied,
    /// The first construct of the entry, in clause-node order, that the
    /// backend cannot translate, and where it is.
    Untranslatable {
        /// The construct.
        construct: UntranslatableConstruct,
        /// The construct's location.
        location: UntranslatableLocation,
    },
    /// A host resource required by the backend was refused.
    EnvironmentRefused(EnvironmentRefusal),
}

/// An entry the chosen execution backend cannot run (FR-294, FR-296): the
/// payload of `CallFailure::Unsupported`.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("the {} backend cannot run the entry: {cause:?}", backend.name())]
pub struct UnsupportedEntry {
    /// The backend that did not run the entry.
    pub backend: ExecutionBackendChoice,
    /// Why it did not.
    pub cause: UnsupportedCause,
}

/// The payload keys of an unsupported entry's diagnostic (FR-286): `backend`,
/// and for an untranslatable entry `construct`, `construct_name` and
/// `location`. An environment refusal has no expression construct or location.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnsupportedPayload<'a> {
    /// The `backend` key: the backend's lower-case name.
    pub backend: &'static str,
    /// The `construct` key; `None` when the cause does not name an expression.
    pub construct: Option<&'static str>,
    /// The `construct_name` key; `None` when the cause does not name an expression.
    pub construct_name: Option<String>,
    /// The typed location of an untranslatable construct, if present.
    pub location: Option<&'a UntranslatableLocation>,
}

impl UnsupportedEntry {
    /// The catalog code: `unimplemented_capability` with QSpec FR-272's
    /// causes or `environment-refused` for a host resource refusal.
    #[must_use]
    pub const fn catalog_code(&self) -> CatalogCode {
        CatalogCode::new(
            CODE,
            match self.cause {
                UnsupportedCause::NotSupplied => CAUSE_NOT_SUPPLIED,
                UnsupportedCause::Untranslatable { .. } => CAUSE_UNTRANSLATABLE,
                UnsupportedCause::EnvironmentRefused(_) => CAUSE_ENVIRONMENT_REFUSED,
            },
        )
    }

    /// The diagnostic's payload keys.
    #[implements("FR-007-AC-2")]
    #[must_use]
    pub fn payload(&self) -> UnsupportedPayload<'_> {
        let backend = self.backend.name();
        match &self.cause {
            UnsupportedCause::NotSupplied => UnsupportedPayload {
                backend,
                construct: None,
                construct_name: None,
                location: None,
            },
            UnsupportedCause::Untranslatable {
                construct,
                location,
            } => UnsupportedPayload {
                backend,
                construct: Some(construct.kind()),
                construct_name: Some(construct.name()),
                location: Some(location),
            },
            UnsupportedCause::EnvironmentRefused(_) => UnsupportedPayload {
                backend,
                construct: None,
                construct_name: None,
                location: None,
            },
        }
    }

    /// Copy this entry under the caller's bounds and storage budget. The
    /// construct name, the boxed value type and the location's owner name are
    /// held under one lease reserved before each grows; the value type's own
    /// descriptor keeps a kernel lease for as long as the copy lives. The node
    /// key and the location path are shared handles, retained rather than
    /// duplicated. Cancellation is polled before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-007-AC-4")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        bounds.poll()?;
        let mut lease = storage.reserve(0)?;
        let cause = match &self.cause {
            UnsupportedCause::NotSupplied => UnsupportedCause::NotSupplied,
            UnsupportedCause::EnvironmentRefused(refusal) => {
                UnsupportedCause::EnvironmentRefused(*refusal)
            }
            UnsupportedCause::Untranslatable {
                construct,
                location,
            } => {
                let construct = match construct {
                    UntranslatableConstruct::ExpressionForm(form) => {
                        hold(bounds, &mut lease, form.len())?;
                        let mut copy = String::new();
                        copy.try_reserve_exact(form.len()).map_err(|_| {
                            Stop::Physical(PhysicalStop::Allocation {
                                requested_bytes: form.len(),
                            })
                        })?;
                        copy.push_str(form);
                        UntranslatableConstruct::ExpressionForm(copy)
                    }
                    UntranslatableConstruct::ValueType(value_type) => {
                        hold(bounds, &mut lease, size_of::<ValueType>())?;
                        UntranslatableConstruct::ValueType(Box::new(
                            value_type.checked_copy(bounds, storage)?,
                        ))
                    }
                    UntranslatableConstruct::Operation(key) => {
                        UntranslatableConstruct::Operation(key.clone())
                    }
                };
                if let UntranslatableLocation::Expression(location) = location {
                    hold(bounds, &mut lease, owner_bytes(&location.origin))?;
                }
                UnsupportedCause::Untranslatable {
                    construct,
                    location: location.clone(),
                }
            }
        };
        Ok(Self {
            backend: self.backend,
            cause,
        })
    }
}

/// Reserve `bytes` more on `lease` before the growth they pay for is made.
fn hold(bounds: &Bounds, lease: &mut StorageLease, bytes: usize) -> Result<(), Stop> {
    bounds.poll()?;
    let capacity = Stop::Physical(PhysicalStop::Capacity {
        requested: Needed::Unrepresentable,
    });
    let bytes = u64::try_from(bytes).map_err(|_| capacity.clone())?;
    let total = lease.bytes().checked_add(bytes).ok_or(capacity)?;
    lease.resize(total)
}

/// The bytes of the name a location's owner holds.
fn owner_bytes(owner: &ExpressionOwner) -> usize {
    match owner {
        ExpressionOwner::Body { function, .. } | ExpressionOwner::Measure { function, .. } => {
            function.len()
        }
        ExpressionOwner::TypeDeclaration { name } => name.len(),
        ExpressionOwner::StateClause { clause, .. } => clause.len(),
        ExpressionOwner::ModelOperationClause { operation, .. } => operation.len(),
        ExpressionOwner::Expression | ExpressionOwner::ProtocolAttempt { .. } => 0,
    }
}
