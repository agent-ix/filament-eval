// SPDX-License-Identifier: AGPL-3.0-or-later
//! Admitted operations of checked object types (FR-400).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{EffectiveId, ValueType};
use filament_semantic_value::declaration::TypeEnvironment;

use super::domain_package::OperationEffect;

/// One admitted operation declaration of an object type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationDeclaration {
    name: String,
    parameters: Vec<(String, ValueType)>,
    optional_parameters: Vec<bool>,
    required_arity: usize,
    result: Option<ValueType>,
    effect: OperationEffect,
    clock_parameters: Vec<(usize, String)>,
    clock_result: bool,
}

impl OperationDeclaration {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: impl Into<String>,
        parameters: Vec<(String, ValueType)>,
        result: Option<ValueType>,
        effect: OperationEffect,
    ) -> Self {
        Self {
            name: name.into(),
            optional_parameters: alloc::vec![false; parameters.len()],
            required_arity: parameters.len(),
            parameters,
            result,
            effect,
            clock_parameters: Vec::new(),
            clock_result: false,
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn with_optional_parameters(mut self, optional: &[bool]) -> Self {
        self.optional_parameters = optional.to_vec();
        self.required_arity = optional
            .iter()
            .rposition(|is_optional| !is_optional)
            .map_or(0, |position| position + 1);
        self
    }

    #[cfg(feature = "construct")]
    pub(crate) fn with_clocks(
        mut self,
        clock_parameters: Vec<(usize, String)>,
        clock_result: bool,
    ) -> Self {
        self.clock_parameters = clock_parameters;
        self.clock_result = clock_result;
        self
    }

    /// The number of leading arguments every call must supply.
    pub fn required_arity(&self) -> usize {
        self.required_arity
    }

    /// Whether the data parameter at `index` may be omitted or explicitly absent.
    pub fn parameter_is_optional(&self, index: usize) -> bool {
        self.optional_parameters
            .get(index)
            .copied()
            .unwrap_or(false)
    }

    /// The clock parameters, by position among every declared parameter and name.
    pub fn clock_parameters(&self) -> &[(usize, String)] {
        &self.clock_parameters
    }

    /// Whether the operation's result is a clock.
    pub fn clock_result(&self) -> bool {
        self.clock_result
    }

    /// The declared name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The declared data parameters, in declaration order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// The declared result type, or `None` when the operation has no result.
    pub fn result(&self) -> Option<&ValueType> {
        self.result.as_ref()
    }

    /// The declared effect frame.
    pub fn effect(&self) -> &OperationEffect {
        &self.effect
    }
}

/// Where an operation name resolves in an admitted object's effective view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OperationLookup<'a> {
    /// The operation and the object type that declares it.
    Declared {
        /// The declaring object type.
        declaring: EffectiveId,
        /// The operation.
        operation: &'a OperationDeclaration,
    },
    /// No type in the view declares this operation name.
    Missing,
    /// Several declarations, none more derived than every other declaration.
    Ambiguous(Vec<EffectiveId>),
}

/// Each object type's own declared operations, keyed by its effective identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationTable(BTreeMap<EffectiveId, Vec<OperationDeclaration>>);

impl OperationTable {
    #[cfg(feature = "construct")]
    pub(crate) fn new() -> Self {
        Self(BTreeMap::new())
    }

    #[cfg(feature = "construct")]
    pub(crate) fn declare(&mut self, owner: EffectiveId, operations: Vec<OperationDeclaration>) {
        self.0.insert(owner, operations);
    }

    /// The object's own declared operations, in declaration order.
    pub fn declared_by(&self, owner: EffectiveId) -> &[OperationDeclaration] {
        self.0.get(&owner).map_or(&[], Vec::as_slice)
    }

    /// Every unambiguous operation of the object's effective view, by name order.
    pub fn effective(
        &self,
        types: &TypeEnvironment,
        object_type: EffectiveId,
    ) -> Vec<(EffectiveId, &OperationDeclaration)> {
        let names: BTreeSet<&str> = self
            .0
            .iter()
            .filter(|(declaring, _)| types.conforms(object_type.clone(), (*declaring).clone()))
            .flat_map(|(_, operations)| operations.iter().map(OperationDeclaration::name))
            .collect();
        names
            .into_iter()
            .filter_map(
                |name| match self.resolve(types, object_type.clone(), name) {
                    OperationLookup::Declared {
                        declaring,
                        operation,
                    } => Some((declaring, operation)),
                    OperationLookup::Missing | OperationLookup::Ambiguous(_) => None,
                },
            )
            .collect()
    }

    /// Resolve `name` in the object's effective view, preserving declaration identity.
    pub fn resolve(
        &self,
        types: &TypeEnvironment,
        object_type: EffectiveId,
        name: &str,
    ) -> OperationLookup<'_> {
        let candidates: Vec<(EffectiveId, &OperationDeclaration)> = self
            .0
            .iter()
            .filter(|(declaring, _)| {
                types.object_type((*declaring).clone()).is_some()
                    && types.conforms(object_type.clone(), (*declaring).clone())
            })
            .flat_map(|(declaring, operations)| {
                operations
                    .iter()
                    .filter(|operation| operation.name() == name)
                    .map(move |operation| (declaring.clone(), operation))
            })
            .collect();
        let nearest: Vec<(EffectiveId, &OperationDeclaration)> = candidates
            .iter()
            .filter(|(declaring, _)| {
                !candidates.iter().any(|(other, _)| {
                    other != declaring && types.conforms(other.clone(), declaring.clone())
                })
            })
            .cloned()
            .collect();
        match nearest.as_slice() {
            [] => OperationLookup::Missing,
            [(declaring, operation)] => OperationLookup::Declared {
                declaring: declaring.clone(),
                operation,
            },
            many => OperationLookup::Ambiguous(
                many.iter()
                    .map(|(declaring, _)| declaring.clone())
                    .collect(),
            ),
        }
    }
}
