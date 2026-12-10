// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluator-facing state-graph predicate values (FR-400).

use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{EffectiveId, NodeKey, ValueType};
use filament_semantic_value::provenance::OccurrenceKey;

use crate::node::{CheckedBody, CheckedNode};

/// One checked Boolean state predicate over the slots a claim's `over`
/// parameter binds.
#[derive(Debug)]
pub struct CheckedPredicateBody {
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
}

impl CheckedPredicateBody {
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

    /// The checked Boolean body.
    pub fn body(&self) -> CheckedNode<'_> {
        self.body.root()
    }

    /// The slots the body is typed over, in binding order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// The number of evaluation slots in the body.
    pub const fn slots(&self) -> usize {
        self.slots
    }
}

/// An admitted package expression and its evaluation-slot bindings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackagePredicate {
    node: NodeKey,
    slots: usize,
    binders: Vec<NodeKey>,
    state_clause_owner: Option<(String, usize)>,
    type_declaration_owner: Option<String>,
}

impl PackagePredicate {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        node: NodeKey,
        slots: usize,
        binders: Vec<NodeKey>,
        state_clause_owner: Option<(String, usize)>,
        type_declaration_owner: Option<String>,
    ) -> Self {
        Self {
            node,
            slots,
            binders,
            state_clause_owner,
            type_declaration_owner,
        }
    }

    /// The predicate's expression node.
    pub fn node(&self) -> &NodeKey {
        &self.node
    }

    /// The number of evaluation slots in the expression.
    pub const fn slots(&self) -> usize {
        self.slots
    }

    /// The ordered package parameter nodes used by the expression.
    pub fn binders(&self) -> &[NodeKey] {
        &self.binders
    }

    /// The state-clause projection site, when this is an operation predicate.
    pub fn state_clause_owner(&self) -> Option<(&str, usize)> {
        self.state_clause_owner
            .as_ref()
            .map(|(clause, index)| (clause.as_str(), *index))
    }

    /// The type-declaration projection site, when this body belongs to one.
    pub fn type_declaration_owner(&self) -> Option<&str> {
        self.type_declaration_owner.as_deref()
    }
}

/// The read-only view of a checked predicate variant.
#[derive(Clone, Copy, Debug)]
pub enum CheckedStatePredicateView<'a> {
    /// The omitted `from` predicate, represented as `true`.
    ConstantTrue,
    /// A source-checked predicate body.
    Checked(&'a CheckedPredicateBody),
    /// A predicate read from an admitted package.
    Package(&'a PackagePredicate),
}

#[derive(Debug)]
#[cfg_attr(
    not(feature = "construct"),
    allow(
        dead_code,
        reason = "checker-only variants are populated through the construct API"
    )
)]
enum CheckedStatePredicateKind {
    ConstantTrue,
    Checked(CheckedPredicateBody),
    Package(PackagePredicate),
}

/// One checked state predicate, readable through a borrowed view.
#[derive(Debug)]
pub struct CheckedStatePredicate {
    kind: CheckedStatePredicateKind,
}

impl CheckedStatePredicate {
    #[cfg(feature = "construct")]
    pub(crate) const fn constant_true() -> Self {
        Self {
            kind: CheckedStatePredicateKind::ConstantTrue,
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn checked(body: CheckedPredicateBody) -> Self {
        Self {
            kind: CheckedStatePredicateKind::Checked(body),
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn from_package(package: PackagePredicate) -> Self {
        Self {
            kind: CheckedStatePredicateKind::Package(package),
        }
    }

    /// Inspect the checked variant without exposing a constructor.
    pub fn view(&self) -> CheckedStatePredicateView<'_> {
        match &self.kind {
            CheckedStatePredicateKind::ConstantTrue => CheckedStatePredicateView::ConstantTrue,
            CheckedStatePredicateKind::Checked(body) => CheckedStatePredicateView::Checked(body),
            CheckedStatePredicateKind::Package(package) => {
                CheckedStatePredicateView::Package(package)
            }
        }
    }

    /// Whether the predicate is the constant `true` an omitted `from` stands for.
    pub fn is_constant_true(&self) -> bool {
        matches!(&self.kind, CheckedStatePredicateKind::ConstantTrue)
    }

    /// Whether the predicate is written, rather than the constant `true`.
    pub fn is_written(&self) -> bool {
        !self.is_constant_true()
    }

    /// The checked body of a source predicate; `None` for other variants.
    pub fn body(&self) -> Option<CheckedNode<'_>> {
        match self.view() {
            CheckedStatePredicateView::Checked(body) => Some(body.body()),
            CheckedStatePredicateView::ConstantTrue | CheckedStatePredicateView::Package(_) => None,
        }
    }

    /// The checked source body, when this predicate was written in source.
    pub fn predicate_body(&self) -> Option<&CheckedPredicateBody> {
        match &self.kind {
            CheckedStatePredicateKind::Checked(body) => Some(body),
            CheckedStatePredicateKind::ConstantTrue | CheckedStatePredicateKind::Package(_) => None,
        }
    }

    /// The package expression and slots, when this predicate came from a package.
    pub fn package(&self) -> Option<&PackagePredicate> {
        match &self.kind {
            CheckedStatePredicateKind::Package(package) => Some(package),
            CheckedStatePredicateKind::ConstantTrue | CheckedStatePredicateKind::Checked(_) => None,
        }
    }

    /// The checked body of a written source predicate.
    pub fn written(&self) -> Option<&CheckedPredicateBody> {
        self.predicate_body()
    }
}

/// A checked state predicate's data as read by state and probability evaluators.
pub trait StatePredicate {
    /// The source-checked Boolean body, absent for a package predicate.
    fn body(&self) -> Option<CheckedNode<'_>>;

    /// The owning claim occurrence for a package predicate, when present.
    fn package_claim(&self) -> Option<&OccurrenceKey> {
        None
    }

    /// The admitted expression node for a package predicate, when present.
    fn package_predicate_node(&self) -> Option<&NodeKey> {
        None
    }

    /// The package expression when this predicate is a package projection.
    fn package_expression(&self) -> Option<&PackagePredicate> {
        None
    }

    /// The number of evaluation slots in the predicate.
    fn slots(&self) -> usize;
}

impl StatePredicate for CheckedPredicateBody {
    fn body(&self) -> Option<CheckedNode<'_>> {
        Some(Self::body(self))
    }

    fn slots(&self) -> usize {
        Self::slots(self)
    }
}

impl StatePredicate for PackagePredicate {
    fn body(&self) -> Option<CheckedNode<'_>> {
        None
    }

    fn package_predicate_node(&self) -> Option<&NodeKey> {
        Some(self.node())
    }

    fn package_expression(&self) -> Option<&PackagePredicate> {
        Some(self)
    }

    fn slots(&self) -> usize {
        self.slots()
    }
}

#[derive(Debug)]
#[cfg_attr(
    not(feature = "construct"),
    allow(
        dead_code,
        reason = "checker-only variants are populated through the construct API"
    )
)]
enum StateGraphFormKind {
    Possible {
        target: CheckedStatePredicate,
    },
    AlwaysPossible {
        from: CheckedStatePredicate,
        target: CheckedStatePredicate,
    },
    UniquePath {
        from: CheckedStatePredicate,
        to: CheckedStatePredicate,
    },
}

/// Which predicate of a state-graph claim is meant.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PredicateRole {
    /// `possible`'s, `always possible`'s and `unique path`'s end predicate.
    Target,
    /// `always possible`'s `Q` and `unique path`'s `X`.
    From,
}

/// The read-only view of a checked state-graph form.
#[derive(Clone, Copy, Debug)]
pub enum StateGraphFormView<'a> {
    /// `possible P`.
    Possible {
        /// `P`.
        target: &'a CheckedStatePredicate,
    },
    /// `always possible Q, P`.
    AlwaysPossible {
        /// `Q`, or the constant `true` when omitted.
        from: &'a CheckedStatePredicate,
        /// `P`.
        target: &'a CheckedStatePredicate,
    },
    /// `unique path X, Y`.
    UniquePath {
        /// `X`.
        from: &'a CheckedStatePredicate,
        /// `Y`.
        to: &'a CheckedStatePredicate,
    },
}

/// The admitted form of one state-graph claim, readable through a borrowed view.
#[derive(Debug)]
pub struct StateGraphForm {
    kind: StateGraphFormKind,
}

impl StateGraphForm {
    /// The predicates the claim's node references, in the order `from`,
    /// `target`.
    pub fn node_predicates(&self) -> (Option<&CheckedStatePredicate>, &CheckedStatePredicate) {
        match self.view() {
            StateGraphFormView::Possible { target } => (None, target),
            StateGraphFormView::AlwaysPossible { from, target } => (Some(from), target),
            StateGraphFormView::UniquePath { from, to } => (Some(from), to),
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn possible(target: CheckedStatePredicate) -> Self {
        Self {
            kind: StateGraphFormKind::Possible { target },
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn always_possible(
        from: CheckedStatePredicate,
        target: CheckedStatePredicate,
    ) -> Self {
        Self {
            kind: StateGraphFormKind::AlwaysPossible { from, target },
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn unique_path(from: CheckedStatePredicate, to: CheckedStatePredicate) -> Self {
        Self {
            kind: StateGraphFormKind::UniquePath { from, to },
        }
    }

    /// Inspect the form without exposing a constructor.
    pub fn view(&self) -> StateGraphFormView<'_> {
        match &self.kind {
            StateGraphFormKind::Possible { target } => StateGraphFormView::Possible { target },
            StateGraphFormKind::AlwaysPossible { from, target } => {
                StateGraphFormView::AlwaysPossible { from, target }
            }
            StateGraphFormKind::UniquePath { from, to } => {
                StateGraphFormView::UniquePath { from, to }
            }
        }
    }
}

/// The `over (x: T)` parameter of a checked state-graph claim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OverParameter {
    name: String,
    object: EffectiveId,
}

/// Claim-domain metadata for a state-graph assertion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StateGraphClaim {
    kind: crate::model::capability::Capability,
}
impl StateGraphClaim {
    #[cfg(feature = "construct")]
    pub(crate) const fn new(kind: crate::model::capability::Capability) -> Self {
        Self { kind }
    }
    /// Capability requested by this claim.
    pub const fn kind(&self) -> crate::model::capability::Capability {
        self.kind
    }
}

/// A checked state-graph claim with its outer claim occurrence.
#[derive(Debug)]
pub struct CheckedStateGraphClaim {
    name: String,
    over: Option<OverParameter>,
    form: StateGraphForm,
    claim: StateGraphClaim,
    occurrence: Option<OccurrenceKey>,
}
impl CheckedStateGraphClaim {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        over: Option<OverParameter>,
        form: StateGraphForm,
        claim: StateGraphClaim,
        occurrence: Option<OccurrenceKey>,
    ) -> Self {
        Self {
            name,
            over,
            form,
            claim,
            occurrence,
        }
    }
    /// Claim name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Optional object parameter.
    pub fn over(&self) -> Option<&OverParameter> {
        self.over.as_ref()
    }
    /// State-graph assertion form.
    pub fn form(&self) -> &StateGraphForm {
        &self.form
    }
    /// Claim-domain metadata.
    pub fn claim(&self) -> &StateGraphClaim {
        &self.claim
    }
    /// Claim occurrence in an assembled package.
    pub fn occurrence(&self) -> Option<&OccurrenceKey> {
        self.occurrence.as_ref()
    }
}

impl OverParameter {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: String, object: EffectiveId) -> Self {
        Self { name, object }
    }

    /// The parameter's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The object type the parameter ranges over.
    pub fn object(&self) -> &EffectiveId {
        &self.object
    }
}
