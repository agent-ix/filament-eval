// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluator-facing checked terminal declaration values (FR-400).

use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::ValueType;
use filament_semantic_value::provenance::OccurrenceKey;

use crate::node::{CheckedBody, CheckedNode};

/// The checked body of a `terminal when` predicate.
#[derive(Debug)]
pub struct CheckedTerminalPredicate {
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
}

impl CheckedTerminalPredicate {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        slots: usize,
    ) -> Self {
        Self {
            parameters,
            body,
            slots,
        }
    }

    /// `self` with its type, when the predicate reads it.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// The checked Boolean body.
    pub fn body(&self) -> CheckedNode<'_> {
        self.body.root()
    }

    /// The number of evaluation slots of the body.
    pub const fn slots(&self) -> usize {
        self.slots
    }
}

/// The intended terminal states of a state model.
#[derive(Debug)]
pub enum TerminalDeclaration {
    /// The model declares none: it intends no terminal state.
    None,
    /// A terminal state is intended when the predicate holds at it.
    When(CheckedTerminalPredicate),
    /// Every terminal state is intended.
    Any,
}

/// One selected model's checked terminal declaration.
#[derive(Debug)]
pub struct CheckedTerminal {
    model: String,
    package: String,
    name: Option<String>,
    declaration: TerminalDeclaration,
    occurrence: Option<OccurrenceKey>,
}

impl CheckedTerminal {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        model: String,
        package: String,
        name: Option<String>,
        declaration: TerminalDeclaration,
        occurrence: Option<OccurrenceKey>,
    ) -> Self {
        Self {
            model,
            package,
            name,
            declaration,
            occurrence,
        }
    }

    /// The model alias.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The identity of the domain package the model alias selects.
    pub fn package(&self) -> &str {
        &self.package
    }

    /// The declared name; `None` when the model declares none.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The occurrence of the emitted declaration node.
    pub fn occurrence(&self) -> Option<&OccurrenceKey> {
        self.occurrence.as_ref()
    }

    /// The model's intended terminal states.
    pub fn declaration(&self) -> &TerminalDeclaration {
        &self.declaration
    }
}
