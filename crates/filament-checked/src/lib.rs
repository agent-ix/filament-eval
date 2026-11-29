// SPDX-License-Identifier: AGPL-3.0-or-later
//! `filament-checked`: the checked terms an evaluator reads, at ADR-011 layer C.
//!
//! The checker builds checked terms; the evaluator and the simulation read
//! them. This crate holds the terms so a reader never depends on the checker.
//! It is `no_std` with `alloc`, with a default-on `std` feature, and it
//! forbids unsafe code.
//!
//! A checked term's existence claims that the checker admitted it, so every
//! field is private and the only constructors are the functions of the
//! `construct` module, compiled only under the `construct` feature.
#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod integer_division;
pub mod key;
pub mod model;
pub mod node;

pub use node::{CheckedBody, CheckedNode, Node, NodeKind, NodeRead};

/// The only constructors of a checked term. Enabled by the checker alone.
#[cfg(feature = "construct")]
pub mod construct {
    use alloc::vec::Vec;

    use filament_exact::{DivisionProfile, EffectiveId, Identifier, NodeKey, Origin, ValueType};
    use filament_semantic_value::location::ExpressionLocation;

    use crate::integer_division::AdmittedIntegerDivision;
    use crate::key::DeclarationKey;
    use crate::model::domain_package::OperationEffect;
    use crate::model::observation::{Observation, Observations};
    use crate::model::occurrence::OccurrenceMap;
    use crate::model::operation::{
        CheckedOperationFrame, ClauseOperation, OperationDeclaration, OperationSelection,
        OperationTable,
    };
    use crate::model::population::{CheckedPopulationBound, PopulationDomain};
    use crate::model::state_clause::CheckedStateClause;
    use crate::model::state_graph::{
        CheckedPredicateBody, CheckedStatePredicate, OverParameter, PackagePredicate,
        StateGraphForm,
    };
    use crate::model::temporal::{
        CheckedFormula, FormulaNode, FormulaNodeId, ModelTimeBinding, TemporalClaim, TimeSourceKind,
    };
    use crate::model::terminal::{CheckedTerminal, CheckedTerminalPredicate, TerminalDeclaration};
    use crate::model::type_invariant::{CheckedTypeInvariant, TypeSlot};
    use crate::model::type_node::{
        CheckedTypeNode, CompositeForm, ScalarShape, SumVariant, SumVariants,
    };
    use crate::node::AuthoredBound;
    use crate::node::{CheckedBody, Node, NodeId};
    use crate::NodeKind;
    use filament_semantic_value::temporal::StateClauseKind;

    /// A pending reference literal cannot have an empty identity.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum ReferenceLiteralError {
        /// The decoded key contained no bytes.
        EmptyIdentity,
        /// The identity bytes are not valid UTF-8.
        InvalidIdentityEncoding,
    }

    /// Construct a subject-independent reference literal node.
    ///
    /// The identity is the UTF-8 encoding of the literal's decoded string
    /// key. Subject binding later determines whether it names a fixed or
    /// created object.
    pub fn reference_literal(
        object_type: EffectiveId,
        identity: Vec<u8>,
    ) -> Result<NodeKind, ReferenceLiteralError> {
        if identity.is_empty() {
            return Err(ReferenceLiteralError::EmptyIdentity);
        }
        if core::str::from_utf8(&identity).is_err() {
            return Err(ReferenceLiteralError::InvalidIdentityEncoding);
        }
        Ok(NodeKind::ReferenceLiteral {
            object_type,
            identity,
        })
    }

    /// The admitted `div`/`rem` law `profile`. Only the definition admission
    /// calls it (FR-400, "Checking authority" rule 3).
    pub fn admitted_integer_division(profile: DivisionProfile) -> AdmittedIntegerDivision {
        AdmittedIntegerDivision { profile }
    }

    /// Construct one checked node after the checker has admitted its operation
    /// and static type.
    pub fn node(
        kind: NodeKind<NodeId>,
        value_type: ValueType,
        location: ExpressionLocation,
    ) -> Node {
        Node::new(kind, value_type, location)
    }

    /// Construct a checked body whose final node is its root. Returns `None`
    /// for an empty node arena.
    pub fn checked_body(nodes: Vec<Node>) -> Option<CheckedBody> {
        CheckedBody::try_new(nodes)
    }

    /// Create the node id assigned to one position in a checked body.
    pub fn node_id(index: usize) -> NodeId {
        NodeId::from_index(index)
    }

    /// Construct one checked operation declaration.
    pub fn operation_declaration(
        name: impl Into<alloc::string::String>,
        parameters: Vec<(alloc::string::String, ValueType)>,
        result: Option<ValueType>,
        effect: OperationEffect,
    ) -> OperationDeclaration {
        OperationDeclaration::new(name, parameters, result, effect)
    }

    /// Mark the operation's optional data parameters.
    pub fn operation_declaration_with_optional_parameters(
        declaration: OperationDeclaration,
        optional: &[bool],
    ) -> OperationDeclaration {
        declaration.with_optional_parameters(optional)
    }

    /// Add the operation's clock parameters and clock-result flag.
    pub fn operation_declaration_with_clocks(
        declaration: OperationDeclaration,
        clock_parameters: Vec<(usize, alloc::string::String)>,
        clock_result: bool,
    ) -> OperationDeclaration {
        declaration.with_clocks(clock_parameters, clock_result)
    }

    /// Create an empty checked operation table.
    pub fn operation_table() -> OperationTable {
        OperationTable::new()
    }

    /// Declare the operation set owned by one effective object type.
    pub fn declare_operations(
        table: &mut OperationTable,
        owner: EffectiveId,
        operations: Vec<OperationDeclaration>,
    ) {
        table.declare(owner, operations);
    }

    /// Construct an operation associated with a checked state clause.
    pub fn clause_operation(
        declaring: EffectiveId,
        declaration: OperationDeclaration,
    ) -> ClauseOperation {
        ClauseOperation::new(declaring, declaration)
    }

    /// Construct a checked operation selection.
    pub fn operation_selection(
        object: DeclarationKey,
        operation: Identifier,
    ) -> OperationSelection {
        OperationSelection::new(object, operation)
    }

    /// Construct the checked frame emitted for one operation.
    pub fn checked_operation_frame(
        operation: ClauseOperation,
        anchor: NodeKey,
        frame: NodeKey,
        frame_origin: Origin,
    ) -> CheckedOperationFrame {
        CheckedOperationFrame::new(operation, anchor, frame, frame_origin)
    }

    /// Construct the ordered occurrence read view from records finalized by the checker.
    pub fn occurrence_map<Location>(
        records: Vec<(filament_semantic_value::provenance::OccurrenceKey, Location)>,
    ) -> OccurrenceMap<Location> {
        OccurrenceMap::new(records)
    }

    /// Construct a checked temporal formula after the checker admits its arena.
    pub fn checked_formula(nodes: Vec<FormulaNode>, root: FormulaNodeId) -> CheckedFormula {
        CheckedFormula::new(nodes, root)
    }

    /// Construct one admitted population domain value.
    pub fn population_domain(
        object: EffectiveId,
        ordinal: usize,
        maximum: Option<u64>,
    ) -> PopulationDomain {
        PopulationDomain::new(object, ordinal, maximum)
    }

    /// Construct an immutable read view from checker-classified model reads.
    pub fn observations(
        reads: alloc::vec::Vec<(
            filament_semantic_value::location::ExpressionLocation,
            Observation,
        )>,
    ) -> Observations {
        Observations::new(reads)
    }

    /// Construct one checked authored population bound.
    pub fn checked_population_bound(
        label: alloc::string::String,
        model: alloc::string::String,
        population: Identifier,
        maximum: u64,
    ) -> CheckedPopulationBound {
        CheckedPopulationBound::new(label, model, population, maximum)
    }

    /// Construct one admitted state clause without its checker-side declaration spans.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_state_clause(
        name: alloc::string::String,
        kind: StateClauseKind,
        context: EffectiveId,
        operation: Option<ClauseOperation>,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        observations: Observations,
        identity: NodeKey,
        claim: Origin,
        has_result: bool,
        bounds: alloc::vec::Vec<AuthoredBound>,
    ) -> CheckedStateClause {
        CheckedStateClause::new(
            name,
            kind,
            context,
            operation,
            parameters,
            body,
            slots,
            observations,
            identity,
            claim,
            has_result,
            bounds,
        )
    }

    /// Construct the checked body and evaluation slots of a state predicate.
    pub fn checked_predicate_body(
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        slots: usize,
    ) -> CheckedPredicateBody {
        CheckedPredicateBody::new(parameters, body, slots)
    }

    /// Construct a package predicate with its admitted node and binding view.
    pub fn package_predicate(
        node: NodeKey,
        slots: usize,
        binders: alloc::vec::Vec<NodeKey>,
        state_clause_owner: Option<(alloc::string::String, usize)>,
        type_declaration_owner: Option<alloc::string::String>,
    ) -> PackagePredicate {
        PackagePredicate::new(
            node,
            slots,
            binders,
            state_clause_owner,
            type_declaration_owner,
        )
    }

    /// Construct the admitted constant-true state predicate.
    pub fn checked_state_predicate_constant_true() -> CheckedStatePredicate {
        CheckedStatePredicate::constant_true()
    }

    /// Construct one checked source state predicate.
    pub fn checked_state_predicate_checked(body: CheckedPredicateBody) -> CheckedStatePredicate {
        CheckedStatePredicate::checked(body)
    }

    /// Construct one checked package state predicate.
    pub fn checked_state_predicate_package(package: PackagePredicate) -> CheckedStatePredicate {
        CheckedStatePredicate::package(package)
    }

    /// Construct an admitted `possible` state-graph form.
    pub fn state_graph_form_possible(target: CheckedStatePredicate) -> StateGraphForm {
        StateGraphForm::possible(target)
    }

    /// Construct an admitted `always possible` state-graph form.
    pub fn state_graph_form_always_possible(
        from: CheckedStatePredicate,
        target: CheckedStatePredicate,
    ) -> StateGraphForm {
        StateGraphForm::always_possible(from, target)
    }

    /// Construct an admitted `unique path` state-graph form.
    pub fn state_graph_form_unique_path(
        from: CheckedStatePredicate,
        to: CheckedStatePredicate,
    ) -> StateGraphForm {
        StateGraphForm::unique_path(from, to)
    }

    /// Construct the admitted `over` parameter for a state-graph claim.
    pub fn over_parameter(name: alloc::string::String, object: EffectiveId) -> OverParameter {
        OverParameter::new(name, object)
    }

    /// Construct one admitted terminal predicate without checker-side source metadata.
    pub fn checked_terminal_predicate(
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        slots: usize,
    ) -> CheckedTerminalPredicate {
        CheckedTerminalPredicate::new(parameters, body, slots)
    }

    /// Construct one admitted terminal declaration without checker-side source metadata.
    pub fn checked_terminal(
        model: alloc::string::String,
        package: alloc::string::String,
        name: Option<alloc::string::String>,
        declaration: TerminalDeclaration,
        occurrence: Option<filament_semantic_value::provenance::OccurrenceKey>,
    ) -> CheckedTerminal {
        CheckedTerminal::new(model, package, name, declaration, occurrence)
    }

    /// Construct a temporal-satisfaction claim without its checker-side punctual span.
    pub fn temporal_claim(
        parameter_domains: alloc::collections::BTreeMap<
            (usize, alloc::vec::Vec<u32>),
            filament_semantic_value::bound::DomainKind,
        >,
        infinite_trace: bool,
        populations: alloc::vec::Vec<PopulationDomain>,
        fairness: alloc::collections::BTreeSet<filament_semantic_value::fairness::FairnessKind>,
        model_subject: bool,
    ) -> TemporalClaim {
        TemporalClaim::new(
            parameter_domains,
            infinite_trace,
            populations,
            fairness,
            model_subject,
        )
    }

    /// Construct an admitted model-time clock binding.
    pub fn model_time_binding(
        model: alloc::string::String,
        source: TimeSourceKind,
        unit: alloc::string::String,
    ) -> ModelTimeBinding {
        ModelTimeBinding::new(model, source, unit)
    }

    /// Construct one checked type invariant.
    pub fn checked_type_invariant(
        clause: DeclarationKey,
        owner: DeclarationKey,
        applies_to: Vec<TypeSlot>,
        parameters: Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        slots: usize,
    ) -> CheckedTypeInvariant {
        CheckedTypeInvariant::new(clause, owner, applies_to, parameters, body, slots)
    }

    /// Construct a checked scalar type declaration.
    pub fn checked_type_node_scalar(node: NodeKey, shape: ScalarShape) -> CheckedTypeNode {
        CheckedTypeNode::Scalar { node, shape }
    }

    /// Construct a checked composite type declaration.
    pub fn checked_type_node_composite(
        node: NodeKey,
        declaration: NodeKey,
        form: CompositeForm,
    ) -> CheckedTypeNode {
        CheckedTypeNode::Composite {
            node,
            declaration,
            form,
        }
    }

    /// Construct a checked bounded integer type declaration.
    pub fn checked_type_node_bounded_domain(
        node: NodeKey,
        bound: filament_exact::IntegerInterval,
    ) -> CheckedTypeNode {
        CheckedTypeNode::BoundedDomain { node, bound }
    }

    /// Construct a checked sum type declaration.
    pub fn checked_type_node_sum(node: NodeKey, variants: SumVariants) -> CheckedTypeNode {
        CheckedTypeNode::Sum { node, variants }
    }

    /// Construct a sum-variant name already admitted by the checker.
    pub fn sum_variant(name: Identifier) -> SumVariant {
        SumVariant::new(name)
    }

    /// Assemble sum variants whose uniqueness and order have been admitted.
    pub fn sum_variants(variants: Vec<SumVariant>, ordered: bool) -> SumVariants {
        SumVariants::from_admitted(variants, ordered)
    }
}
