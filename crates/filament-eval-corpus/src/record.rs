// SPDX-License-Identifier: AGPL-3.0-or-later
//! The case record (FSL FR-402 "The case record").

use std::collections::BTreeMap;

use filament_exact::LimitKind;
use serde_json::{Map, Value};

use crate::compared::ComparedRecord;
use crate::encode::{dec, jcs, EncodeError};

/// The `format` member every case record carries.
pub const FORMAT: &str = "filament.evaluator-case/v1";

/// The four FR-001 labels of a source identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceLabels {
    /// The `authority` label.
    pub authority: String,
    /// The `identity` label.
    pub identity: String,
    /// The `revision_namespace` label.
    pub revision_namespace: String,
    /// The `revision` label.
    pub revision: String,
}

/// A source object: one unit's identity, display path and text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    /// The identity labels.
    pub identity: SourceLabels,
    /// The display path.
    pub path: String,
    /// The unit's source text.
    pub text: String,
}

/// One library dependency of a case.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    /// The library identity string.
    pub identity: String,
    /// The library's source.
    pub source: Source,
}

/// One source reference of a package id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRef {
    /// The `authority` label.
    pub authority: String,
    /// The `identity` label.
    pub identity: String,
}

/// The `package_id` a compile of the case declares.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageId {
    /// The package identity.
    pub identity: String,
    /// The package version.
    pub version: String,
    /// The source references, strictly ascending by `authority` then `identity`.
    pub sources: Vec<SourceRef>,
}

/// The members of a case record other than its fixed `format`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseMembers {
    /// The case id, unique in its bundle.
    pub case_id: String,
    /// The unit under test.
    pub source: Source,
    /// The library dependencies, strictly ascending by `identity`.
    pub dependencies: Vec<Dependency>,
    /// The compiled package id.
    pub package_id: PackageId,
    /// The function the case calls.
    pub function: String,
    /// The arguments in their FR-071 wire shape.
    pub arguments: Vec<Value>,
    /// `None` for `null`; version 1 refuses `Some` on load.
    pub object_environment: Option<Map<String, Value>>,
    /// Counter limits; a counter with no entry runs at its default.
    pub limits: BTreeMap<LimitKind, u64>,
    /// Callables whose generated bodies were registered for `expected`.
    pub generated_bodies: Vec<String>,
    /// The recorded expectation, if any.
    pub expected: Option<ComparedRecord>,
}

/// One evaluator case: a checked application and its limits.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseRecord {
    members: CaseMembers,
}

fn strings(pairs: &[(&str, &str)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(name, text)| ((*name).to_owned(), Value::String((*text).to_owned())))
            .collect(),
    )
}

fn source_value(source: &Source) -> Value {
    let labels = &source.identity;
    let mut object = Map::new();
    object.insert(
        "identity".to_owned(),
        strings(&[
            ("authority", &labels.authority),
            ("identity", &labels.identity),
            ("revision_namespace", &labels.revision_namespace),
            ("revision", &labels.revision),
        ]),
    );
    object.insert("path".to_owned(), Value::String(source.path.clone()));
    object.insert("text".to_owned(), Value::String(source.text.clone()));
    Value::Object(object)
}

impl CaseRecord {
    /// A record from its members. [`crate::load`] refuses a record whose
    /// members break the FR-402 rules.
    #[must_use]
    pub fn new(members: CaseMembers) -> Self {
        Self { members }
    }

    /// The record's members.
    #[must_use]
    pub fn members(&self) -> &CaseMembers {
        &self.members
    }

    /// The record's `case_id`.
    #[must_use]
    pub fn case_id(&self) -> &str {
        &self.members.case_id
    }

    /// The record as a JSON value.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let m = &self.members;
        let mut object = Map::new();
        object.insert("format".to_owned(), Value::String(FORMAT.to_owned()));
        object.insert("case_id".to_owned(), Value::String(m.case_id.clone()));
        object.insert("source".to_owned(), source_value(&m.source));
        let dependencies = m
            .dependencies
            .iter()
            .map(|dependency| {
                let mut entry = Map::new();
                entry.insert(
                    "identity".to_owned(),
                    Value::String(dependency.identity.clone()),
                );
                entry.insert("source".to_owned(), source_value(&dependency.source));
                Value::Object(entry)
            })
            .collect();
        object.insert("dependencies".to_owned(), Value::Array(dependencies));
        let sources = m
            .package_id
            .sources
            .iter()
            .map(|s| strings(&[("authority", &s.authority), ("identity", &s.identity)]))
            .collect();
        let mut package = Map::new();
        package.insert(
            "identity".to_owned(),
            Value::String(m.package_id.identity.clone()),
        );
        package.insert(
            "version".to_owned(),
            Value::String(m.package_id.version.clone()),
        );
        package.insert("sources".to_owned(), Value::Array(sources));
        object.insert("package_id".to_owned(), Value::Object(package));
        object.insert("function".to_owned(), Value::String(m.function.clone()));
        object.insert("arguments".to_owned(), Value::Array(m.arguments.clone()));
        object.insert(
            "object_environment".to_owned(),
            m.object_environment
                .clone()
                .map_or(Value::Null, Value::Object),
        );
        let limits = m
            .limits
            .iter()
            .map(|(kind, amount)| (kind.as_str().to_owned(), dec(amount)))
            .collect();
        object.insert("limits".to_owned(), Value::Object(limits));
        let bodies = m
            .generated_bodies
            .iter()
            .map(|name| Value::String(name.clone()))
            .collect();
        object.insert("generated_bodies".to_owned(), Value::Array(bodies));
        object.insert(
            "expected".to_owned(),
            m.expected
                .as_ref()
                .map_or(Value::Null, |record| record.as_value().clone()),
        );
        Value::Object(object)
    }

    /// The record's JCS text followed by `\n`.
    ///
    /// # Errors
    ///
    /// [`EncodeError`] when the encoder refuses a member.
    pub fn line(&self) -> Result<Vec<u8>, EncodeError> {
        let mut bytes = jcs(&self.to_value())?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}
