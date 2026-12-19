// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluator-facing checked terminal declaration values (FR-400).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use filament_exact::{NodeKey, ValueType};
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

/// The terminal node key of each selected model, by selection identity and
/// the declaration's ordinal among that identity's declarations in node key
/// order. Settlement compares the keys a request was written under with those
/// a run, a certificate check or a replay read.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TerminalKeys(BTreeMap<(String, usize), NodeKey>);

/// A declaration's name in a [`TerminalMismatch`].
fn terminal_name((identity, ordinal): &(String, usize)) -> String {
    if *ordinal == 0 {
        identity.clone()
    } else {
        format!("{identity}#{ordinal}")
    }
}

impl TerminalKeys {
    /// The keys of `declarations`, each a model selection identity and
    /// ordinal with its terminal node key.
    pub fn of(declarations: impl IntoIterator<Item = ((String, usize), NodeKey)>) -> Self {
        Self(declarations.into_iter().collect())
    }

    /// The first model selection identity, in ascending order, whose
    /// declaration differs between `self`, the declarations a request was
    /// written under, and `read`, those a run, check or replay read. An
    /// identity one side does not list has no declaration there.
    pub fn mismatch(&self, read: &Self) -> Option<TerminalMismatch> {
        let key = |keys: &Self, model: &(String, usize)| keys.0.get(model).cloned();
        self.0
            .keys()
            .chain(read.0.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .find_map(|model| {
                let requested = key(self, model);
                let recompiled = key(read, model);
                (requested != recompiled).then(|| TerminalMismatch {
                    model: terminal_name(model),
                    requested,
                    recompiled,
                })
            })
    }
}

/// A model whose terminal declaration differs between a request and what was
/// read: `stale_dependency`/`content-mismatch`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalMismatch {
    /// The model's selection identity, with `#` and the declaration's ordinal
    /// when it is not the identity's first.
    pub model: String,
    /// The terminal node key the request was written under; `None` for no
    /// declaration.
    pub requested: Option<NodeKey>,
    /// The terminal node key that was read; `None` for no declaration.
    pub recompiled: Option<NodeKey>,
}

impl fmt::Display for TerminalMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = |key: &Option<NodeKey>| {
            key.as_ref()
                .map_or_else(|| String::from("none"), |key| alloc::format!("{key:?}"))
        };
        write!(
            f,
            "model {}: requested terminal {}, read terminal {}",
            self.model,
            key(&self.requested),
            key(&self.recompiled)
        )
    }
}
