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

pub mod budget;
mod debug_nest;
mod graph;
mod held;
pub mod integer_division;
pub mod key;
mod key_index;
pub mod model;
pub mod node;

pub use graph::{ByModelAlias, CheckedGraph, ClaimPopulations, GraphIdentity, PopulationTypes};
pub use node::{
    BodyIdentity, BodyLookupKey, CheckedBody, CheckedChildren, CheckedNode, Node, NodeChildIds,
    NodeKind, NodeRead,
};

/// The only constructors of a checked term. Enabled by the checker alone.
#[cfg(feature = "construct")]
pub mod construct {
    use alloc::vec::Vec;
    use ix_trace_rs::implements;

    use filament_exact::{DivisionProfile, EffectiveId, Identifier, NodeKey, Origin, ValueType};
    use filament_semantic_value::location::ExpressionLocation;

    use crate::integer_division::AdmittedIntegerDivision;
    use crate::key::DeclarationKey;
    use crate::model::dispatch::{DispatchCandidate, DispatchTable};
    use crate::model::domain_package::OperationEffect;
    use crate::model::expression::CheckedExpression;
    use crate::model::function::{CheckedFunction, CheckedFunctions, FormedUnits};
    use crate::model::hyper::{
        ArgumentRead, AtomSlot, CheckedAtomCondition, CheckedHyperClause, CheckedModelRelation,
        CheckedQuantifier, CheckedStepPredicate, CopyGenerator, CopyGroup, HyperForm,
        HyperIdentity, ObjectParameter, PackageStepPredicate, PackageSteps, QuantifierKind,
        RelationExecution, StepRead,
    };
    use crate::model::observation::{Observation, Observations};
    use crate::model::occurrence::OccurrenceMap;
    use crate::model::operation::{
        CheckedOperationFrame, ClauseOperation, OperationDeclaration, OperationSelection,
        OperationTable,
    };
    use crate::model::operation_clause::CheckedOperationClause;
    use crate::model::plan::{CheckedPlan, PlanOperation, PlanPopulation, PlanShape};
    use crate::model::population::{CheckedPopulationBound, PopulationDomain};
    use crate::model::probabilistic::{
        Bound, CheckedDelay, CheckedPredicate, CheckedProbabilisticClaim,
        CheckedProbabilisticModel, CheckedRandomParameter, CheckedReadReward, CheckedReward,
        CheckedTemporalFormula, ClaimActivation, Confidence, DelayDistribution, FractionMeasure,
        ProbForm, ProbScheduler, SupportValue, Weighting,
    };
    use crate::model::protocol::{
        AccessClass, CaptureOwner, CaptureStage, CausalEdge, CheckedAccess, CheckedActivation,
        CheckedAttempt, CheckedAwait, CheckedBinder, CheckedCapture, CheckedCase, CheckedChannel,
        CheckedChoice, CheckedCommit, CheckedCompensation, CheckedConnection, CheckedControl,
        CheckedControlTree, CheckedDeadline, CheckedFence, CheckedFifoOrdering, CheckedLifetime,
        CheckedLoopProof, CheckedMemory, CheckedNodeBody, CheckedObligations,
        CheckedOperationNodes, CheckedOwner, CheckedParallel, CheckedParallelMemory,
        CheckedProtocol, CheckedProtocolBinderKey, CheckedProtocolExpressionBindings,
        CheckedProtocolFairness, CheckedProtocolNodeKeys, CheckedProtocolTarget,
        CheckedRecommendation, CheckedRecovery, CheckedRelated, CheckedRelationship, CheckedRepeat,
        CheckedReplicatedRole, CheckedRequirement, CheckedRetry, CheckedRole, CheckedScheduling,
        CheckedSlotBinder, CheckedSlotScopes, CheckedSlots, CheckedTerminalMember, CheckedVia,
        ConnectionDirection, EdgeKind, Port, PortRef, ProtocolNodeId,
    };
    use crate::model::refinement::{
        CheckedFieldRow, CheckedHistoryRow, CheckedHistoryUpdate, CheckedObjectRow,
        CheckedPopulationRow, CheckedPopulationUse, CheckedRefinement, CheckedRow,
        CheckedStepClass, CheckedStepRow, CheckedStepTarget, PopulationValue,
        RefinementEmissionFailure,
    };
    use crate::model::scope::{
        CheckedEnumBinding, CheckedScopeView, CheckedVariantCase, CheckedVariantType,
    };
    use crate::model::state_clause::CheckedStateClause;
    use crate::model::state_graph::{
        CheckedPredicateBody, CheckedStateGraphClaim, CheckedStatePredicate, OverParameter,
        PackagePredicate, StateGraphClaim, StateGraphForm,
    };
    use crate::model::task::{
        Arrival, CheckedModeSwitch, CheckedRelease, CheckedScheduleClaim, CheckedTaskSet,
        CheckedTaskSets, Criticality, ProbabilisticOperation, ScheduleClaim, Task, Wcet, Workload,
    };
    use crate::model::temporal::CheckedAggregate;
    use crate::model::temporal::{
        CaptureSite, CheckedAggregateConditions, CheckedFormula, CheckedTemporalClause,
        CheckedTemporalClauseNode, FormulaNode, FormulaNodeId, ModelTimeBinding, TemporalClaim,
        TimeSourceKind,
    };
    use crate::model::terminal::{CheckedTerminal, CheckedTerminalPredicate, TerminalDeclaration};
    use crate::model::type_invariant::{CheckedTypeInvariant, TypeSlot};
    use crate::model::type_node::{
        CheckedTypeNode, CompositeForm, ScalarShape, SumVariant, SumVariants,
    };
    use crate::node::AuthoredBound;
    use crate::node::{BodyIdentity, CheckedBody, Node, NodeId};
    use crate::NodeKind;
    use filament_semantic_value::temporal::StateClauseKind;

    /// Construct one source-free dispatch candidate.
    pub fn dispatch_candidate(
        body: usize,
        precondition: Option<usize>,
        precondition_clauses: alloc::vec::Vec<usize>,
    ) -> DispatchCandidate {
        DispatchCandidate::new(body, precondition, precondition_clauses)
    }

    /// Construct a linked dispatch table and its candidate charge count.
    pub fn dispatch_table(
        entries: alloc::vec::Vec<(EffectiveId, DispatchCandidate)>,
        candidate_count: u64,
    ) -> DispatchTable {
        DispatchTable::new(entries, candidate_count)
    }

    /// Construct one evaluator-readable enum binding.
    pub fn checked_enum_binding(
        name: alloc::string::String,
        declaration: NodeKey,
        ordered: bool,
        members: alloc::vec::Vec<filament_semantic_value::enumeration::EnumValue>,
    ) -> CheckedEnumBinding {
        CheckedEnumBinding::new(name, declaration, ordered, members)
    }

    /// Construct one evaluator-readable variant case.
    pub fn checked_variant_case(
        key: EffectiveId,
        name: alloc::string::String,
        variant: filament_exact::VariantId,
    ) -> CheckedVariantCase {
        CheckedVariantCase::new(key, name, variant)
    }

    /// Construct one evaluator-readable variant type declaration.
    pub fn checked_variant_type(
        key: EffectiveId,
        name: alloc::string::String,
        declaration: DeclarationKey,
        node: NodeKey,
        cases: alloc::vec::Vec<CheckedVariantCase>,
    ) -> CheckedVariantType {
        CheckedVariantType::new(key, name, declaration, node, cases)
    }

    /// Construct the bounded evaluator-facing checked scope view.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_scope_view(
        types: filament_semantic_value::declaration::TypeEnvironment,
        variant_types: alloc::vec::Vec<CheckedVariantType>,
        enums: alloc::vec::Vec<CheckedEnumBinding>,
        operations: OperationTable,
        record_slots: alloc::collections::BTreeMap<(NodeKey, crate::node::RecordField), usize>,
        ieee_profile: bool,
        enum_member_index: filament_semantic_value::enumeration::EnumMemberIndex,
        dispatch_operations: alloc::vec::Vec<crate::model::dispatch::DispatchOperation>,
        imports: alloc::vec::Vec<crate::model::scope::ImportedGraph>,
    ) -> CheckedScopeView {
        CheckedScopeView::new(
            types,
            variant_types,
            enums,
            operations,
            record_slots,
            ieee_profile,
            enum_member_index,
            dispatch_operations,
            imports,
        )
    }

    /// Construct the units formed while checking an expression or function.
    pub fn formed_units(
        units: alloc::vec::Vec<filament_semantic_value::quantity::IdentifiedUnit>,
    ) -> FormedUnits {
        FormedUnits::new(units)
    }

    /// Construct one source-free checked function.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_function(
        identity: NodeKey,
        name: alloc::string::String,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        result: ValueType,
        body: CheckedBody,
        slots: usize,
        formed_units: FormedUnits,
        callable_by_name: bool,
        importable: bool,
    ) -> CheckedFunction {
        CheckedFunction::new(
            identity,
            name,
            parameters,
            result,
            body,
            slots,
            formed_units,
            callable_by_name,
            importable,
        )
    }

    /// Construct the ordered checked function collection read by evaluators.
    pub fn checked_functions(functions: alloc::vec::Vec<CheckedFunction>) -> CheckedFunctions {
        CheckedFunctions::new(functions)
    }

    /// Construct one plan operation declaration projection.
    pub fn plan_operation(
        declaring: EffectiveId,
        name: alloc::string::String,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
    ) -> PlanOperation {
        PlanOperation::new(declaring, name, parameters)
    }

    /// Construct one plan population declaration projection.
    pub fn plan_population(
        field: alloc::string::String,
        key: DeclarationKey,
        object: EffectiveId,
    ) -> PlanPopulation {
        PlanPopulation::new(field, key, object)
    }

    /// Construct the source-free plan declaration shape.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_shape(
        plan: NodeKey,
        state: NodeKey,
        step: NodeKey,
        arguments: NodeKey,
        receiver_type: Option<ValueType>,
        receiver_union: Option<NodeKey>,
        receiver_cases: alloc::vec::Vec<(EffectiveId, alloc::string::String)>,
        grammar: EffectiveId,
        inline: alloc::vec::Vec<alloc::string::String>,
        objects: alloc::collections::BTreeMap<EffectiveId, NodeKey>,
        populations: alloc::vec::Vec<PlanPopulation>,
        operations: alloc::vec::Vec<PlanOperation>,
        argument_fields: alloc::vec::Vec<(alloc::string::String, ValueType)>,
    ) -> PlanShape {
        PlanShape::new(
            plan,
            state,
            step,
            arguments,
            receiver_type,
            receiver_union,
            receiver_cases,
            grammar,
            inline,
            objects,
            populations,
            operations,
            argument_fields,
        )
    }

    /// Construct a checked synthesized plan value.
    pub fn checked_plan(shape: PlanShape) -> CheckedPlan {
        CheckedPlan::new(shape)
    }

    /// Construct a span-free population-use projection.
    pub fn checked_population_use(
        row: alloc::string::String,
        population: alloc::string::String,
        key: DeclarationKey,
        member: EffectiveId,
        value: PopulationValue,
        required: ValueType,
    ) -> CheckedPopulationUse {
        CheckedPopulationUse::new(row, population, key, member, value, required)
    }

    /// Construct a checked refinement row projection.
    pub fn checked_row(
        name: alloc::string::String,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        population_uses: alloc::vec::Vec<CheckedPopulationUse>,
        observations: Observations,
        slot_names: alloc::vec::Vec<alloc::string::String>,
    ) -> CheckedRow {
        CheckedRow::new(
            name,
            parameters,
            body,
            slots,
            population_uses,
            observations,
            slot_names,
        )
    }

    /// Construct a checked population mapping in a refinement.
    pub fn checked_refinement_population(
        abstract_population: DeclarationKey,
        order_key: NodeKey,
        concrete_population: DeclarationKey,
    ) -> CheckedPopulationRow {
        CheckedPopulationRow::new(abstract_population, order_key, concrete_population)
    }

    /// Construct one checked field mapping in an object row.
    pub fn checked_refinement_field(
        field: DeclarationKey,
        expression: CheckedRow,
    ) -> CheckedFieldRow {
        CheckedFieldRow::new(field, expression)
    }

    /// Construct a checked object mapping.
    pub fn checked_refinement_object(
        abstract_type: DeclarationKey,
        concrete_type: DeclarationKey,
        fields: alloc::vec::Vec<CheckedFieldRow>,
        hidden: alloc::vec::Vec<DeclarationKey>,
    ) -> CheckedObjectRow {
        CheckedObjectRow::new(abstract_type, concrete_type, fields, hidden)
    }

    /// Construct a checked refinement step mapping.
    pub fn checked_refinement_step(
        class: CheckedStepClass,
        target: CheckedStepTarget,
        spelling: alloc::string::String,
    ) -> CheckedStepRow {
        CheckedStepRow::new(class, target, spelling)
    }

    /// Construct a checked history update.
    pub fn checked_refinement_history_update(
        operation: DeclarationKey,
        expression: CheckedRow,
    ) -> CheckedHistoryUpdate {
        CheckedHistoryUpdate::new(operation, expression)
    }

    /// Construct a checked history row.
    pub fn checked_refinement_history(
        object_type: DeclarationKey,
        field: alloc::string::String,
        declared: ValueType,
        initial: filament_exact::Value,
        updates: alloc::vec::Vec<CheckedHistoryUpdate>,
    ) -> CheckedHistoryRow {
        CheckedHistoryRow::new(object_type, field, declared, initial, updates)
    }

    /// Construct the evaluator-readable outer refinement projection.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn checked_refinement(
        name: alloc::string::String,
        abstract_model: alloc::string::String,
        concrete_model: alloc::string::String,
        populations: alloc::vec::Vec<CheckedPopulationRow>,
        objects: alloc::vec::Vec<CheckedObjectRow>,
        steps: alloc::vec::Vec<CheckedStepRow>,
        history: alloc::vec::Vec<CheckedHistoryRow>,
        identity: Option<NodeKey>,
        abstract_protocol: Option<NodeKey>,
        concrete_protocol: Option<NodeKey>,
        abstract_subject: Option<NodeKey>,
        concrete_subject: Option<NodeKey>,
        proof_eligible: bool,
        emission_failure: Option<RefinementEmissionFailure>,
        concrete_object_types: alloc::vec::Vec<EffectiveId>,
    ) -> CheckedRefinement {
        CheckedRefinement::new(
            name,
            abstract_model,
            concrete_model,
            populations,
            objects,
            steps,
            history,
            identity,
            abstract_protocol,
            concrete_protocol,
            abstract_subject,
            concrete_subject,
            proof_eligible,
            emission_failure,
            concrete_object_types,
        )
    }

    /// Construct state-graph claim metadata.
    pub const fn state_graph_claim(kind: crate::model::capability::Capability) -> StateGraphClaim {
        StateGraphClaim::new(kind)
    }

    /// Construct a checked outer state-graph claim projection.
    pub fn checked_state_graph_claim(
        name: alloc::string::String,
        over: Option<OverParameter>,
        form: StateGraphForm,
        claim: StateGraphClaim,
        occurrence: Option<filament_semantic_value::provenance::OccurrenceKey>,
    ) -> CheckedStateGraphClaim {
        CheckedStateGraphClaim::new(name, over, form, claim, occurrence)
    }

    /// Construct an admitted lower or upper probability bound.
    pub fn probabilistic_bound(at_least: bool, value: filament_exact::Rational) -> Bound {
        if at_least {
            Bound::AtLeast(value)
        } else {
            Bound::AtMost(value)
        }
    }

    /// Construct a checked bounded fraction measure.
    pub fn fraction_measure(
        predicate: CheckedPredicate,
        window: u64,
        timed_window: Option<filament_exact::Rational>,
        weight: Option<Weighting>,
    ) -> FractionMeasure {
        FractionMeasure::new(predicate, window, timed_window, weight)
    }

    /// Construct a probabilistic-claim predicate over the discrete state: a
    /// source body, or a package predicate's claim occurrence and node.
    pub fn checked_probabilistic_predicate(
        body: Option<CheckedBody>,
        package: Option<(filament_semantic_value::provenance::OccurrenceKey, NodeKey)>,
        slots: usize,
    ) -> CheckedPredicate {
        CheckedPredicate::new(body, package, slots)
    }

    /// Construct a predicate that reads a clock, from its convex parts.
    pub fn checked_clocked_predicate(
        slots: usize,
        parts: alloc::vec::Vec<crate::model::probabilistic::ClaimClockPart>,
    ) -> CheckedPredicate {
        CheckedPredicate::clocked(slots, parts)
    }

    /// Construct one convex part of a clock-reading predicate.
    pub fn claim_clock_part(
        data: Option<CheckedPredicate>,
        clocks: alloc::vec::Vec<crate::model::timed::CheckedClockConstraint>,
    ) -> crate::model::probabilistic::ClaimClockPart {
        crate::model::probabilistic::ClaimClockPart::new(data, clocks)
    }

    /// Construct a checked bounded temporal event formula.
    pub fn checked_probabilistic_temporal_formula(
        formula: crate::model::temporal::CheckedFormula,
        conditions: alloc::collections::BTreeMap<usize, CheckedPredicate>,
    ) -> CheckedTemporalFormula {
        CheckedTemporalFormula::new(formula, conditions)
    }

    /// Construct probabilistic confidence parameters.
    pub const fn confidence(
        alpha: filament_exact::Rational,
        beta: filament_exact::Rational,
        indifference: filament_exact::Rational,
    ) -> Confidence {
        Confidence::new(alpha, beta, indifference)
    }

    /// Construct probabilistic activation metadata.
    pub fn claim_activation(
        binder: Option<alloc::string::String>,
        value_type: Option<alloc::boxed::Box<ValueType>>,
        guard: Option<CheckedPredicate>,
    ) -> ClaimActivation {
        ClaimActivation::new(binder, value_type, guard)
    }

    /// Construct an evaluator-readable probabilistic claim.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn checked_probabilistic_claim(
        name: alloc::string::String,
        subject: crate::model::probabilistic::ModelSubjectRef,
        profile: crate::model::temporal::TemporalProfile,
        scheduler: ProbScheduler,
        fairness: alloc::vec::Vec<filament_semantic_value::fairness::FairnessConstraint>,
        activation: ClaimActivation,
        form: ProbForm,
        confidence: Option<Confidence>,
        over: Option<(alloc::string::String, ValueType, Option<NodeKey>)>,
        occurrence: Option<filament_semantic_value::provenance::OccurrenceKey>,
    ) -> CheckedProbabilisticClaim {
        CheckedProbabilisticClaim::new(
            name, subject, profile, scheduler, fairness, activation, form, confidence, over,
            occurrence,
        )
    }

    /// Construct one admitted random-distribution support value.
    pub fn support_value(
        value: crate::node::CheckedLiteral,
        weight: filament_exact::Rational,
        probability: filament_exact::Rational,
    ) -> SupportValue {
        SupportValue::new(value, weight, probability)
    }

    /// Construct one source-free random-parameter model value.
    pub fn checked_random_parameter(
        declared: usize,
        operation: ProbabilisticOperation,
        parameter: alloc::string::String,
        position: usize,
        value_type: ValueType,
        support: alloc::vec::Vec<SupportValue>,
    ) -> CheckedRandomParameter {
        CheckedRandomParameter::new(
            declared, operation, parameter, position, value_type, support,
        )
    }

    /// Construct one source-free reward expression.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_reward(
        declared: usize,
        name: alloc::string::String,
        operation: ProbabilisticOperation,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        value_type: ValueType,
        body: CheckedBody,
        slots: usize,
        slot_names: alloc::vec::Vec<alloc::string::String>,
        function: Option<NodeKey>,
        expression_operand: Option<filament_exact::PathSegment>,
        declaring_node: Option<NodeKey>,
        function_mode: Option<filament_semantic_value::checking::CheckMode>,
    ) -> CheckedReward {
        CheckedReward::new(
            declared,
            name,
            operation,
            parameters,
            value_type,
            body,
            slots,
            slot_names,
            function,
            expression_operand,
            declaring_node,
            function_mode,
        )
    }

    /// Construct one source-free package reward projection.
    pub fn checked_read_reward(
        declared: usize,
        name: alloc::string::String,
        operation: ProbabilisticOperation,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        value_type: NodeKey,
        function: NodeKey,
    ) -> CheckedReadReward {
        CheckedReadReward::new(declared, name, operation, parameters, value_type, function)
    }

    /// Construct the evaluator-readable probabilistic model collection.
    pub fn checked_probabilistic_model(
        random_parameters: alloc::vec::Vec<CheckedRandomParameter>,
        rewards: alloc::vec::Vec<CheckedReward>,
        read_rewards: alloc::vec::Vec<CheckedReadReward>,
        workloads: alloc::vec::Vec<Workload>,
        delays: alloc::vec::Vec<CheckedDelay>,
        claims: alloc::vec::Vec<CheckedProbabilisticClaim>,
    ) -> CheckedProbabilisticModel {
        CheckedProbabilisticModel::new(
            random_parameters,
            rewards,
            read_rewards,
            workloads,
            delays,
            claims,
        )
    }

    /// Construct a checked delay-distribution projection.
    pub fn checked_delay(
        declared: usize,
        operation: ProbabilisticOperation,
        distribution: DelayDistribution,
    ) -> CheckedDelay {
        CheckedDelay::new(declared, operation, distribution)
    }

    /// Construct an evaluator-facing checked operation clause.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_operation_clause(
        operation: DeclarationKey,
        declaring: EffectiveId,
        operation_name: alloc::string::String,
        kind: filament_semantic_value::location::OperationClauseKind,
        position: usize,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        observations: Observations,
        slots: usize,
        has_result: bool,
    ) -> CheckedOperationClause {
        CheckedOperationClause::new(
            operation,
            declaring,
            operation_name,
            kind,
            position,
            parameters,
            body,
            observations,
            slots,
            has_result,
        )
    }

    /// Construct evaluator-readable checked aggregate conditions.
    pub fn checked_aggregate_conditions(
        value: Option<(CheckedBody, usize)>,
        filter: Option<(CheckedBody, usize)>,
        predicate: Option<(CheckedBody, usize)>,
        threshold: (CheckedBody, usize),
    ) -> CheckedAggregateConditions {
        CheckedAggregateConditions::new(value, filter, predicate, threshold)
    }

    /// Construct a checked duration window.
    pub fn duration_window(
        lower: filament_exact::Rational,
        upper: filament_exact::Rational,
        unit: NodeKey,
    ) -> crate::model::temporal::DurationWindow {
        crate::model::temporal::DurationWindow::new(lower, upper, unit)
    }

    /// Construct the checked term of one window aggregate.
    pub fn checked_aggregate(
        kind: crate::model::temporal::AggregateKind,
        window: crate::model::temporal::AggregateWindow,
        min_count: u64,
        comparison: crate::model::task::ClockOp,
    ) -> CheckedAggregate {
        CheckedAggregate::new(kind, window, min_count, comparison)
    }

    /// Construct a source-free checked temporal clause. `time_bound` says
    /// the clause's intervals are read in a time binding or role unit.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_temporal_clause(
        name: alloc::string::String,
        profile: crate::model::temporal::TemporalProfile,
        over: (alloc::string::String, ValueType),
        clock: alloc::string::String,
        clock_binding: NodeKey,
        horizon: Option<u64>,
        formula: CheckedFormula,
        activation: crate::model::temporal::Activation,
        trigger: Option<(alloc::string::String, ValueType)>,
        captures: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        fairness: alloc::vec::Vec<filament_semantic_value::fairness::FairnessConstraint>,
        protocol_fairness: alloc::vec::Vec<crate::model::protocol::CheckedProtocolFairness>,
        claim: TemporalClaim,
        capture_site: CaptureSite,
        aggregates: alloc::collections::BTreeMap<usize, CheckedAggregate>,
        property_form: Option<filament_semantic_value::fairness::PropertyForm>,
        time_bound: bool,
        bounds: &filament_exact::Bounds,
        storage: &filament_exact::StorageBudget,
    ) -> Result<CheckedTemporalClause, filament_exact::Stop> {
        CheckedTemporalClause::new(
            name,
            profile,
            over,
            clock,
            clock_binding,
            horizon,
            formula,
            activation,
            trigger,
            captures,
            fairness,
            protocol_fairness,
            claim,
            capture_site,
            aggregates,
            property_form,
            time_bound,
            bounds,
            storage,
        )
    }

    /// Construct a checked temporal clause node without source spans.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_temporal_clause_node(
        clause: CheckedTemporalClause,
        identity: NodeKey,
        claim: Origin,
        over: NodeKey,
        formula_nodes: alloc::vec::Vec<NodeKey>,
        conditions: alloc::collections::BTreeMap<usize, (CheckedBody, usize)>,
        aggregates: alloc::collections::BTreeMap<usize, CheckedAggregateConditions>,
        guard: Option<(CheckedBody, usize)>,
        captures: alloc::vec::Vec<(CheckedBody, usize)>,
    ) -> CheckedTemporalClauseNode {
        CheckedTemporalClauseNode::new(
            clause,
            identity,
            claim,
            over,
            formula_nodes,
            conditions,
            aggregates,
            guard,
            captures,
        )
    }

    /// Construct a checked expression projection.
    pub fn checked_expression(
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        formed_units: FormedUnits,
    ) -> CheckedExpression {
        CheckedExpression::new(parameters, body, slots, formed_units)
    }

    /// Construct a checked loop proof.
    pub fn checked_loop_proof(invariant: CheckedBody, variant: CheckedBody) -> CheckedLoopProof {
        CheckedLoopProof::new(invariant, variant)
    }

    /// Construct a typed step-identity read of `node` in protocol `protocol`.
    /// The caller types the node `Option` of the identity.
    pub const fn step_read(
        field: crate::node::StepIdentityField,
        protocol: usize,
        node: ProtocolNodeId,
    ) -> NodeKind {
        NodeKind::StepRead {
            field,
            protocol,
            node,
        }
    }

    /// Construct a projection of `member` from the delivery identity `operand`.
    pub const fn step_identity_project(
        operand: crate::node::NodeId,
        member: crate::node::StepIdentityMember,
    ) -> NodeKind {
        NodeKind::StepIdentityProject { operand, member }
    }

    /// Construct a checked control node.
    pub fn checked_control(
        node: ProtocolNodeId,
        kind: filament_semantic_value::protocol::ProtocolNodeKind,
        name: alloc::string::String,
        path: alloc::vec::Vec<alloc::string::String>,
        children: alloc::vec::Vec<ProtocolNodeId>,
        observe_only: bool,
    ) -> CheckedControl {
        CheckedControl::new(node, kind, name, path, children, observe_only)
    }

    /// Construct a checked protocol channel.
    pub fn checked_fifo_ordering(
        binder: alloc::string::String,
        value_type: ValueType,
        key: CheckedBody,
        slots: usize,
    ) -> CheckedFifoOrdering {
        CheckedFifoOrdering::new(binder, value_type, key, slots)
    }

    /// Construct a checked protocol channel.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn checked_channel(
        name: alloc::string::String,
        from: alloc::string::String,
        to: alloc::string::String,
        carries: ValueType,
        connection: Option<DeclarationKey>,
        ordering: crate::model::protocol::CheckedOrdering,
        delivery: filament_semantic_value::protocol::ChannelDelivery,
        capacity: filament_semantic_value::protocol::ChannelCapacity,
        overflow: filament_semantic_value::protocol::ChannelOverflow,
    ) -> CheckedChannel {
        CheckedChannel::new(
            name, from, to, carries, connection, ordering, delivery, capacity, overflow,
        )
    }

    /// Construct a checked protocol role.
    pub fn checked_role(
        name: alloc::string::String,
        context: Option<EffectiveId>,
        model_member: Option<DeclarationKey>,
        model_selection: Option<alloc::string::String>,
        replicated: bool,
        observe_only: bool,
    ) -> CheckedRole {
        CheckedRole::new(
            name,
            context,
            model_member,
            model_selection,
            replicated,
            observe_only,
        )
    }

    /// Construct one checked parallel join.
    pub fn checked_parallel(
        node: ProtocolNodeId,
        policy: crate::model::protocol::CheckedJoinPolicy,
        joined: alloc::vec::Vec<alloc::string::String>,
        outstanding: Option<crate::model::protocol::CheckedOutstanding>,
    ) -> CheckedParallel {
        CheckedParallel::new(node, policy, joined, outstanding)
    }

    /// Construct an await window.
    pub const fn checked_deadline(lower: u64, upper: u64) -> CheckedDeadline {
        CheckedDeadline::new(lower, upper)
    }

    /// Construct one checked await control.
    pub fn checked_await(
        node: ProtocolNodeId,
        name: alloc::string::String,
        clock: alloc::string::String,
        within: CheckedDeadline,
        profile: Option<crate::model::temporal::TemporalProfile>,
    ) -> CheckedAwait {
        CheckedAwait::new(node, name, clock, within, profile)
    }

    /// Construct a checked access premise.
    pub const fn checked_access(
        node: ProtocolNodeId,
        class: Option<AccessClass>,
        ordering: Option<filament_semantic_value::protocol::AccessOrdering>,
    ) -> CheckedAccess {
        CheckedAccess::new(node, class, ordering)
    }

    /// Construct the protocol's memory premises.
    pub fn checked_memory(
        parallels: alloc::vec::Vec<CheckedParallelMemory>,
        fences: alloc::vec::Vec<CheckedFence>,
        accesses: alloc::vec::Vec<CheckedAccess>,
    ) -> CheckedMemory {
        CheckedMemory::new(parallels, fences, accesses)
    }

    /// Construct a checked fence premise.
    pub const fn checked_fence(
        node: ProtocolNodeId,
        ordering: filament_semantic_value::protocol::AccessOrdering,
    ) -> CheckedFence {
        CheckedFence::new(node, ordering)
    }

    /// Construct one parallel memory premise.
    pub const fn checked_parallel_memory(
        node: ProtocolNodeId,
        memory: filament_semantic_value::memory::MemoryModelName,
    ) -> CheckedParallelMemory {
        CheckedParallelMemory::new(node, memory)
    }

    /// Construct a checked protocol binder.
    pub fn checked_binder(name: alloc::string::String, value_type: ValueType) -> CheckedBinder {
        CheckedBinder::new(name, value_type)
    }

    /// Construct a source-free protocol binder identity for evaluator slot supply.
    pub fn checked_protocol_binder_key(
        name: alloc::string::String,
        level: usize,
        introducing: Option<ProtocolNodeId>,
        node: NodeKey,
        semantic_type: NodeKey,
    ) -> CheckedProtocolBinderKey {
        CheckedProtocolBinderKey::new(name, level, introducing, node, semantic_type)
    }

    /// Construct the protocol identity projection consumed by the evaluator.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn checked_protocol_node_keys(
        clause: Option<NodeKey>,
        nodes: alloc::collections::BTreeMap<ProtocolNodeId, NodeKey>,
        channels: alloc::collections::BTreeMap<alloc::string::String, NodeKey>,
        roles: alloc::collections::BTreeMap<alloc::string::String, NodeKey>,
        compensations: alloc::collections::BTreeMap<usize, NodeKey>,
        terminal: Option<NodeKey>,
        binders: alloc::vec::Vec<CheckedProtocolBinderKey>,
        expressions: alloc::vec::Vec<CheckedProtocolExpressionBindings>,
    ) -> CheckedProtocolNodeKeys {
        CheckedProtocolNodeKeys::new(
            clause,
            nodes,
            channels,
            roles,
            compensations,
            terminal,
            binders,
            expressions,
        )
    }

    /// Construct the parameter identities of one protocol expression.
    pub fn checked_protocol_expression_bindings(
        location: ExpressionLocation,
        binders: alloc::vec::Vec<CheckedProtocolBinderKey>,
    ) -> CheckedProtocolExpressionBindings {
        CheckedProtocolExpressionBindings::new(location, binders)
    }

    /// Construct one checked capture initializer.
    pub fn checked_capture(
        name: alloc::string::String,
        declared_type: ValueType,
        stage: CaptureStage,
        initializer: CheckedBody,
        slot_names: alloc::vec::Vec<alloc::string::String>,
        owner: CaptureOwner,
    ) -> CheckedCapture {
        CheckedCapture::new(name, declared_type, stage, initializer, slot_names, owner)
    }

    /// Construct the checked protocol obligations.
    pub fn checked_obligations(
        activation: CheckedActivation,
        captures: alloc::vec::Vec<CheckedCapture>,
        compensations: alloc::vec::Vec<CheckedCompensation>,
    ) -> CheckedObligations {
        CheckedObligations::new(activation, captures, compensations)
    }

    /// Construct an evaluator-readable protocol slot binder.
    pub fn checked_slot_binder(
        name: alloc::string::String,
        value_type: ValueType,
        node: Option<ProtocolNodeId>,
        ranged: bool,
    ) -> CheckedSlotBinder {
        CheckedSlotBinder::new(name, value_type, node, ranged)
    }

    /// Construct protocol slot-scope projections.
    pub fn checked_slot_scopes(
        binders: alloc::vec::Vec<CheckedSlotBinder>,
        readers: alloc::vec::Vec<(alloc::string::String, alloc::vec::Vec<ProtocolNodeId>)>,
        entries: alloc::collections::BTreeMap<ProtocolNodeId, alloc::collections::BTreeSet<usize>>,
        root_out: alloc::collections::BTreeSet<usize>,
    ) -> CheckedSlotScopes {
        CheckedSlotScopes::new(binders, readers, entries, root_out)
    }

    /// Construct a complete evaluator-readable protocol slot projection.
    pub fn checked_slots(
        bodies: alloc::vec::Vec<crate::model::protocol::CheckedNodeBody>,
        choices: alloc::vec::Vec<crate::model::protocol::CheckedChoice>,
        repeats: alloc::vec::Vec<crate::model::protocol::CheckedRepeat>,
        replicated_roles: alloc::vec::Vec<CheckedReplicatedRole>,
        related: alloc::vec::Vec<CheckedRelated>,
        scopes: CheckedSlotScopes,
    ) -> CheckedSlots {
        CheckedSlots::new(bodies, choices, repeats, replicated_roles, related, scopes)
    }

    /// Construct a checked protocol body attached to a node.
    pub fn checked_node_body(
        node: ProtocolNodeId,
        body: CheckedBody,
        slot_names: alloc::vec::Vec<alloc::string::String>,
    ) -> CheckedNodeBody {
        CheckedNodeBody::new(node, body, slot_names)
    }

    /// Construct one checked choice case.
    pub fn checked_case(name: alloc::string::String, guard: CheckedBody) -> CheckedCase {
        CheckedCase::new(name, guard)
    }

    /// Construct a checked choice control.
    pub fn checked_choice(
        node: ProtocolNodeId,
        owner: usize,
        visible: alloc::vec::Vec<CheckedBody>,
        cases: alloc::vec::Vec<CheckedCase>,
    ) -> CheckedChoice {
        CheckedChoice::new(node, owner, visible, cases)
    }

    /// Construct a checked repeat control.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_repeat(
        node: ProtocolNodeId,
        owner: usize,
        visible: alloc::vec::Vec<CheckedBody>,
        maximum: Option<u64>,
        post_test: bool,
        decision_readable: alloc::collections::BTreeSet<usize>,
        decisions_read_body: bool,
        loop_proof: Option<CheckedLoopProof>,
        guard: CheckedBody,
    ) -> CheckedRepeat {
        CheckedRepeat::new(
            node,
            owner,
            visible,
            maximum,
            post_test,
            decision_readable,
            decisions_read_body,
            loop_proof,
            guard,
        )
    }

    /// Construct a checked replicated role projection.
    pub fn checked_replicated_role(
        role: usize,
        population: DeclarationKey,
        max: u64,
        lifetime: CheckedLifetime,
    ) -> CheckedReplicatedRole {
        CheckedReplicatedRole::new(role, population, max, lifetime)
    }

    /// Construct a checked relationship use projection.
    pub fn checked_related(
        node: ProtocolNodeId,
        relationship: usize,
        ends: [CheckedBody; 2],
        canonical_index: Option<usize>,
    ) -> CheckedRelated {
        CheckedRelated::new(node, relationship, ends, canonical_index)
    }

    /// Construct a checked relationship member projection.
    pub fn checked_relationship(
        name: alloc::string::String,
        key: DeclarationKey,
        ends: [ValueType; 2],
        connection: Option<CheckedConnection>,
    ) -> CheckedRelationship {
        CheckedRelationship::new(name, key, ends, connection)
    }

    /// Construct source-free systems connection facts for a protocol relationship.
    pub fn checked_connection(
        ports: [DeclarationKey; 2],
        direction: ConnectionDirection,
        model_selection: alloc::string::String,
        interfaces: [EffectiveId; 2],
    ) -> CheckedConnection {
        CheckedConnection::new(ports, direction, model_selection, interfaces)
    }

    /// Construct a temporal requirement projection.
    pub const fn checked_requirement(temporal: usize) -> CheckedRequirement {
        CheckedRequirement::new(temporal)
    }

    /// Construct a protocol node owner projection.
    pub const fn checked_owner(node: ProtocolNodeId, role: usize) -> CheckedOwner {
        CheckedOwner::new(node, role)
    }

    /// Construct a protocol send/receive channel use projection.
    pub fn checked_via(node: ProtocolNodeId, channel: alloc::string::String) -> CheckedVia {
        CheckedVia::new(node, channel)
    }

    /// Construct compensation operation identity projection.
    pub fn checked_operation_nodes(anchor: NodeKey, frame: NodeKey) -> CheckedOperationNodes {
        CheckedOperationNodes::new(anchor, frame)
    }

    /// Construct a checked retry relation.
    pub fn checked_retry(
        earlier: CheckedBinder,
        later: CheckedBinder,
        relation: CheckedBody,
        slot_names: alloc::vec::Vec<alloc::string::String>,
    ) -> CheckedRetry {
        CheckedRetry::new(earlier, later, relation, slot_names)
    }

    /// Construct a checked recovery predicate.
    pub fn checked_recovery(
        binder: CheckedBinder,
        predicate: CheckedBody,
        slot_names: alloc::vec::Vec<alloc::string::String>,
    ) -> CheckedRecovery {
        CheckedRecovery::new(binder, predicate, slot_names)
    }

    /// Construct a checked compensation template without its declaration span.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_compensation(
        name: alloc::string::String,
        clock: alloc::string::String,
        temporal_profile: Option<crate::model::temporal::TemporalProfile>,
        effect: ProtocolNodeId,
        role: usize,
        operation: ClauseOperation,
        frame_population: Option<PopulationDomain>,
        forward: CheckedBinder,
        registration_captures: alloc::vec::Vec<usize>,
        trigger: CheckedBinder,
        guard: CheckedBody,
        guard_slot_names: alloc::vec::Vec<alloc::string::String>,
        activation_captures: alloc::vec::Vec<usize>,
        within: CheckedDeadline,
        maximum_attempts: u64,
        attempt_type: ValueType,
        retry: CheckedRetry,
        commit: CheckedCommit,
        recover: CheckedRecovery,
    ) -> CheckedCompensation {
        CheckedCompensation::new(
            name,
            clock,
            temporal_profile,
            effect,
            role,
            operation,
            frame_population,
            forward,
            registration_captures,
            trigger,
            guard,
            guard_slot_names,
            activation_captures,
            within,
            maximum_attempts,
            attempt_type,
            retry,
            commit,
            recover,
        )
    }

    /// Construct an evaluator-readable checked protocol.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn checked_protocol(
        name: alloc::string::String,
        resolved_anchors: alloc::vec::Vec<ProtocolNodeId>,
        attempts: alloc::vec::Vec<CheckedAttempt>,
        recommendations: alloc::vec::Vec<CheckedRecommendation>,
        channels: alloc::vec::Vec<CheckedChannel>,
        controls: CheckedControlTree,
        edges: alloc::vec::Vec<CausalEdge>,
        roles: alloc::vec::Vec<CheckedRole>,
        parallels: alloc::vec::Vec<CheckedParallel>,
        awaits: alloc::vec::Vec<CheckedAwait>,
        memory: CheckedMemory,
        terminal: CheckedTerminalMember,
        scheduling: CheckedScheduling,
        obligations: CheckedObligations,
        slots: CheckedSlots,
        compensation_operations: alloc::vec::Vec<CheckedOperationNodes>,
        requirements: alloc::vec::Vec<CheckedRequirement>,
        relationships: alloc::vec::Vec<CheckedRelationship>,
        finish: Option<(ProtocolNodeId, alloc::string::String)>,
        vias: alloc::vec::Vec<CheckedVia>,
        owners: alloc::vec::Vec<CheckedOwner>,
        node: Option<NodeKey>,
    ) -> CheckedProtocol {
        CheckedProtocol::new(
            name,
            resolved_anchors,
            attempts,
            recommendations,
            channels,
            controls,
            edges,
            roles,
            parallels,
            awaits,
            memory,
            terminal,
            scheduling,
            obligations,
            slots,
            compensation_operations,
            requirements,
            relationships,
            finish,
            vias,
            owners,
            node,
        )
    }

    /// Construct the evaluator-readable protocol control tree.
    #[implements("FR-019-AC-3")]
    pub fn checked_control_tree(controls: alloc::vec::Vec<CheckedControl>) -> CheckedControlTree {
        CheckedControlTree::new(controls)
    }

    /// Construct one checked protocol causal edge.
    pub const fn causal_edge(kind: EdgeKind, from: PortRef, to: PortRef) -> CausalEdge {
        CausalEdge::new(kind, from, to)
    }

    /// Construct one control port reference.
    pub const fn protocol_port(node: ProtocolNodeId, port: Port) -> PortRef {
        PortRef::new(node, port)
    }

    /// Construct a checked protocol fairness target.
    pub fn checked_protocol_fairness(
        protocol: alloc::string::String,
        target: CheckedProtocolTarget,
        kind: filament_semantic_value::fairness::FairnessKind,
        granularity: filament_semantic_value::fairness::FairnessGranularity,
    ) -> CheckedProtocolFairness {
        CheckedProtocolFairness::new(protocol, target, kind, granularity)
    }

    /// Construct a checked attempt projection.
    pub fn checked_attempt(
        declaration: usize,
        operation: ClauseOperation,
        receiver: EffectiveId,
        anchor: NodeKey,
        frame: NodeKey,
        contracts: alloc::vec::Vec<NodeKey>,
    ) -> CheckedAttempt {
        CheckedAttempt::new(declaration, operation, receiver, anchor, frame, contracts)
    }

    /// Construct a checked recommendation projection.
    pub fn checked_recommendation(
        declaration: usize,
        role: alloc::string::String,
        operation: ClauseOperation,
        receiver: EffectiveId,
        anchor: NodeKey,
        contracts: alloc::vec::Vec<NodeKey>,
    ) -> CheckedRecommendation {
        CheckedRecommendation::new(declaration, role, operation, receiver, anchor, contracts)
    }

    /// Construct one checked task.
    #[allow(clippy::too_many_arguments)]
    pub fn task(
        name: alloc::string::String,
        arrival: Arrival,
        deadline: filament_exact::Rational,
        bcet: filament_exact::Rational,
        wcet: Wcet,
        priority: Option<u64>,
        criticality: Criticality,
        jitter: filament_exact::Rational,
        blocking: filament_exact::Rational,
    ) -> Task {
        Task::new(
            name,
            arrival,
            deadline,
            bcet,
            wcet,
            priority,
            criticality,
            jitter,
            blocking,
        )
    }

    /// Construct one source-free checked task set.
    pub fn checked_task_set(
        name: alloc::string::String,
        unit: Option<alloc::string::String>,
        unit_node: Option<NodeKey>,
        dimension_node: Option<NodeKey>,
        tasks: alloc::vec::Vec<Task>,
    ) -> CheckedTaskSet {
        CheckedTaskSet::new(name, unit, unit_node, dimension_node, tasks)
    }

    /// Construct a checked schedule claim.
    pub fn checked_schedule_claim(
        name: alloc::string::String,
        task_set: alloc::string::String,
        claim: ScheduleClaim,
        node: Option<NodeKey>,
        occurrence: u64,
    ) -> CheckedScheduleClaim {
        CheckedScheduleClaim::new(name, task_set, claim, node, occurrence)
    }

    /// Construct an operation-to-task release premise.
    pub fn checked_release(
        task_set: alloc::string::String,
        task: alloc::string::String,
        operation: ProbabilisticOperation,
    ) -> CheckedRelease {
        CheckedRelease::new(task_set, task, operation)
    }

    /// Construct an operation criticality-mode switch premise.
    pub fn checked_mode_switch(
        task_set: alloc::string::String,
        operation: ProbabilisticOperation,
    ) -> CheckedModeSwitch {
        CheckedModeSwitch::new(task_set, operation)
    }

    /// Construct the source-free checked task-set collection.
    pub fn checked_task_sets(
        task_sets: alloc::vec::Vec<CheckedTaskSet>,
        claims: alloc::vec::Vec<CheckedScheduleClaim>,
        releases: alloc::vec::Vec<CheckedRelease>,
        mode_switches: alloc::vec::Vec<CheckedModeSwitch>,
    ) -> CheckedTaskSets {
        CheckedTaskSets::new(task_sets, claims, releases, mode_switches)
    }

    /// Construct a checked workload projection.
    pub fn workload(
        declared: usize,
        name: alloc::string::String,
        model: alloc::string::String,
        package: alloc::string::String,
        model_key: Option<DeclarationKey>,
        operations: alloc::vec::Vec<(ProbabilisticOperation, filament_exact::Rational)>,
    ) -> Workload {
        Workload::new(declared, name, model, package, model_key, operations)
    }

    /// Construct a resolved probabilistic operation.
    pub fn probabilistic_operation(
        model: alloc::string::String,
        key: DeclarationKey,
        declaring: EffectiveId,
        declaring_key: Option<DeclarationKey>,
        name: alloc::string::String,
    ) -> ProbabilisticOperation {
        ProbabilisticOperation::new(model, key, declaring, declaring_key, name)
    }

    /// Construct an admitted hyperproperty object parameter.
    pub fn hyper_object_parameter(
        name: alloc::string::String,
        alias: alloc::string::String,
        object: EffectiveId,
    ) -> ObjectParameter {
        ObjectParameter::new(name, alias, object)
    }

    /// Construct one checked hyperproperty quantifier.
    pub fn checked_quantifier(
        kind: QuantifierKind,
        variable: alloc::string::String,
        model_alias: alloc::string::String,
        fairness: alloc::vec::Vec<filament_semantic_value::fairness::FairnessConstraint>,
    ) -> CheckedQuantifier {
        CheckedQuantifier::new(kind, variable, model_alias, fairness)
    }

    /// Construct a source-free checked step argument read.
    pub fn argument_read(
        trace: alloc::string::String,
        operation: crate::model::operation::OperationKey,
        parameter: alloc::string::String,
        index: usize,
        parameter_type: ValueType,
    ) -> ArgumentRead {
        ArgumentRead::new(trace, operation, parameter, index, parameter_type)
    }

    /// Construct a checked copy-swap generator.
    pub fn copy_generator(
        first: usize,
        second: usize,
        atoms: alloc::vec::Vec<usize>,
    ) -> CopyGenerator {
        CopyGenerator::new(first, second, atoms)
    }

    /// Construct the admitted copy-swap groups.
    pub fn copy_group(
        classes: alloc::vec::Vec<alloc::vec::Vec<alloc::string::String>>,
        generators: alloc::vec::Vec<CopyGenerator>,
    ) -> CopyGroup {
        CopyGroup::new(classes, generators)
    }

    /// Construct one checked step predicate with its source-free label reads.
    pub fn checked_step_predicate(
        variables: alloc::vec::Vec<alloc::string::String>,
        reads: alloc::vec::Vec<StepRead>,
        slots: alloc::vec::Vec<StepRead>,
        condition: CheckedBody,
        condition_slots: usize,
    ) -> CheckedStepPredicate {
        CheckedStepPredicate::new(variables, reads, slots, condition, condition_slots)
    }

    /// Construct one slot shared by checked hyperproperty atoms.
    pub const fn atom_slot(trace: usize, parameter: usize) -> AtomSlot {
        AtomSlot::new(trace, parameter)
    }

    /// Construct one checked hyperproperty atom condition.
    pub fn checked_atom_condition(
        body: CheckedBody,
        slots: usize,
        components: alloc::collections::BTreeMap<ExpressionLocation, usize>,
    ) -> CheckedAtomCondition {
        CheckedAtomCondition::new(body, slots, components)
    }

    /// Construct the source-free semantic identity of a hyperproperty.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn hyper_identity(
        aliases: alloc::vec::Vec<alloc::string::String>,
        parameters: alloc::vec::Vec<ObjectParameter>,
        prefix: alloc::vec::Vec<(
            QuantifierKind,
            alloc::string::String,
            alloc::vec::Vec<filament_semantic_value::fairness::FairnessConstraint>,
        )>,
        mu_universal_bytes: alloc::vec::Vec<u8>,
        mu_existential_bytes: alloc::vec::Vec<u8>,
        align_skip: alloc::vec::Vec<crate::model::operation::OperationKey>,
        body: alloc::vec::Vec<u8>,
    ) -> HyperIdentity {
        HyperIdentity::new(
            aliases,
            parameters,
            prefix,
            mu_universal_bytes,
            mu_existential_bytes,
            align_skip,
            body,
        )
    }

    /// Construct one package-form step predicate from a lowered condition node.
    pub fn package_step_predicate(
        variables: alloc::vec::Vec<alloc::string::String>,
        reads: alloc::vec::Vec<StepRead>,
        slots: alloc::vec::Vec<StepRead>,
        condition: NodeKey,
        condition_slots: usize,
    ) -> PackageStepPredicate {
        PackageStepPredicate::new(variables, reads, slots, condition, condition_slots)
    }

    /// Construct a hyperproperty identity that also carries package-form match
    /// conjuncts and align-skip operation anchors.
    #[allow(clippy::too_many_arguments)]
    pub fn hyper_identity_with_package_steps(
        aliases: alloc::vec::Vec<alloc::string::String>,
        parameters: alloc::vec::Vec<ObjectParameter>,
        prefix: alloc::vec::Vec<(
            QuantifierKind,
            alloc::string::String,
            alloc::vec::Vec<filament_semantic_value::fairness::FairnessConstraint>,
        )>,
        mu_universal_bytes: alloc::vec::Vec<u8>,
        mu_existential_bytes: alloc::vec::Vec<u8>,
        align_skip: alloc::vec::Vec<crate::model::operation::OperationKey>,
        body: alloc::vec::Vec<u8>,
        mu_universal: alloc::vec::Vec<PackageStepPredicate>,
        mu_existential: alloc::vec::Vec<PackageStepPredicate>,
        package_align_skip: alloc::vec::Vec<NodeKey>,
    ) -> HyperIdentity {
        HyperIdentity::new(
            aliases,
            parameters,
            prefix,
            mu_universal_bytes,
            mu_existential_bytes,
            align_skip,
            body,
        )
        .with_package_steps(PackageSteps::new(
            mu_universal,
            mu_existential,
            package_align_skip,
        ))
    }

    /// Construct a source-free checked hyperproperty clause.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_hyper_clause(
        name: alloc::string::String,
        profile: crate::model::temporal::TemporalProfile,
        quantifiers: alloc::vec::Vec<CheckedQuantifier>,
        parameters: alloc::vec::Vec<ObjectParameter>,
        align_skip: alloc::vec::Vec<crate::model::operation::OperationKey>,
        formula: crate::model::temporal::CheckedFormula,
        form: Option<HyperForm>,
        copy_group: CopyGroup,
        mu_universal: alloc::vec::Vec<CheckedStepPredicate>,
        mu_existential: alloc::vec::Vec<CheckedStepPredicate>,
        atom_slots: alloc::vec::Vec<AtomSlot>,
        atoms: alloc::collections::BTreeMap<usize, CheckedAtomCondition>,
        package_atoms: alloc::collections::BTreeMap<usize, (NodeKey, usize)>,
        identity: HyperIdentity,
        node: Option<NodeKey>,
        occurrence: Option<filament_semantic_value::provenance::OccurrenceKey>,
        claim: crate::model::temporal::TemporalClaim,
        subject_models: Option<
            alloc::collections::BTreeMap<alloc::string::String, alloc::sync::Arc<str>>,
        >,
        fairness_preserving_copy_group: CopyGroup,
    ) -> CheckedHyperClause {
        CheckedHyperClause::new(
            name,
            profile,
            quantifiers,
            parameters,
            align_skip,
            formula,
            form,
            copy_group,
            atom_slots,
            atoms,
            package_atoms,
            identity,
            node,
            occurrence,
            mu_universal,
            mu_existential,
            claim,
            subject_models,
            fairness_preserving_copy_group,
        )
    }

    /// Construct one checked relation execution.
    pub fn relation_execution(
        alias: alloc::string::String,
        operation: crate::model::operation::OperationKey,
    ) -> RelationExecution {
        RelationExecution::new(alias, operation)
    }

    /// Construct a span-free checked model relation.
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub fn checked_model_relation(
        name: alloc::string::String,
        executions: alloc::vec::Vec<RelationExecution>,
        aliases: alloc::vec::Vec<alloc::string::String>,
        body: CheckedBody,
        parameters: alloc::vec::Vec<(alloc::string::String, ValueType)>,
        component_reads: alloc::collections::BTreeMap<ExpressionLocation, (usize, Observation)>,
        claim: crate::model::temporal::TemporalClaim,
        identity: Option<NodeKey>,
        occurrence: Option<filament_semantic_value::provenance::OccurrenceKey>,
        execution_aliases: alloc::vec::Vec<alloc::string::String>,
    ) -> CheckedModelRelation {
        CheckedModelRelation::new(
            name,
            executions,
            aliases,
            body,
            parameters,
            component_reads,
            claim,
            identity,
            occurrence,
            execution_aliases,
        )
    }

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

    /// Mint the process-local identity of a body about to be built.
    pub fn body_identity() -> BodyIdentity {
        BodyIdentity::mint()
    }

    /// Construct a checked body whose final node is its root, owned by
    /// `identity`. Returns `None` for an empty node arena.
    pub fn checked_body(identity: BodyIdentity, nodes: Vec<Node>) -> Option<CheckedBody> {
        CheckedBody::try_new(identity, nodes)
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
    pub fn occurrence_map<Location: Ord + Clone>(
        records: Vec<(filament_semantic_value::provenance::OccurrenceKey, Location)>,
    ) -> OccurrenceMap<Location> {
        OccurrenceMap::new(records)
    }

    /// Construct what evaluation reads of one semantic graph node.
    pub fn projected_node(
        value_node: bool,
        application: Option<crate::model::semantic_graph::Operator>,
        function_parameters: Option<Vec<NodeKey>>,
    ) -> crate::model::semantic_graph::ProjectedNode {
        crate::model::semantic_graph::ProjectedNode::new(
            value_node,
            application,
            function_parameters,
        )
    }

    /// Construct the semantic-graph projection from every node the checker
    /// holds, each once, in its key order.
    pub fn semantic_graph_projection(
        nodes: Vec<(NodeKey, crate::model::semantic_graph::ProjectedNode)>,
    ) -> crate::model::semantic_graph::SemanticGraphProjection {
        crate::model::semantic_graph::SemanticGraphProjection::new(nodes)
    }

    /// Create an empty model correspondence for the checker to record into.
    pub fn model_correspondence() -> crate::model::correspondence::ModelCorrespondence {
        crate::model::correspondence::ModelCorrespondence::new()
    }

    /// Record the domain declaration of one checked node.
    ///
    /// # Errors
    ///
    /// The recorded and offered pairs when `node` already has another
    /// declaration, or `declaration` another node. The correspondence is then
    /// unchanged.
    pub fn record_correspondence(
        correspondence: &mut crate::model::correspondence::ModelCorrespondence,
        node: NodeKey,
        declaration: DeclarationKey,
    ) -> Result<(), alloc::boxed::Box<crate::model::correspondence::CorrespondenceConflict>> {
        correspondence.record(node, declaration)
    }

    /// Construct the retained expression identities: for each body, its
    /// identity token and one entry per arena node.
    pub fn node_key_table(
        bodies: Vec<(BodyIdentity, Vec<Option<NodeKey>>)>,
    ) -> crate::model::node_keys::NodeKeyTable {
        crate::model::node_keys::NodeKeyTable::new(bodies)
    }

    pub use crate::graph::{CheckedGraphParts, StepBindingParts};

    /// Mint the process-local identity of a checked graph.
    pub fn graph_identity() -> crate::GraphIdentity {
        crate::GraphIdentity::mint()
    }

    /// Construct the checked graph `identity` owns from its checked parts.
    pub fn checked_graph(
        identity: crate::GraphIdentity,
        parts: CheckedGraphParts,
    ) -> crate::CheckedGraph {
        crate::CheckedGraph::new(identity, parts)
    }

    /// The same checked graph with the step relations of another bound
    /// abstraction relation, and what goes with them. Everything else, the
    /// identity token included, is shared.
    pub fn rebind_step_relations(
        graph: &crate::CheckedGraph,
        binding: StepBindingParts,
    ) -> crate::CheckedGraph {
        graph.rebound(binding)
    }

    /// The same checked graph with `temporal_clauses` in place of its own.
    /// Everything else, the identity token included, is shared. A checker
    /// uses it to build the graph of a package no source check produces.
    pub fn replace_temporal_clauses(
        graph: &crate::CheckedGraph,
        temporal_clauses: Vec<crate::model::temporal::CheckedTemporalClauseNode>,
    ) -> crate::CheckedGraph {
        graph.with_temporal_clauses(temporal_clauses)
    }

    /// Construct one admitted import of a scope view: the imported graph,
    /// shared with the importer's checker record, and its exported function
    /// identities. The checker supplies imports once per library, in
    /// qualifier order.
    pub fn imported_graph(
        graph: alloc::sync::Arc<crate::CheckedGraph>,
        exports: Vec<NodeKey>,
    ) -> crate::model::scope::ImportedGraph {
        crate::model::scope::ImportedGraph::new(graph, exports)
    }

    /// Construct a standalone checked expression of the graph `graph`
    /// identifies.
    pub fn expression_record(
        graph: crate::GraphIdentity,
        term: CheckedExpression,
        effective_limits: filament_semantic_value::checking::CheckingLimits,
    ) -> crate::model::expression::ExpressionRecord {
        crate::model::expression::ExpressionRecord::new(graph, term, effective_limits)
    }

    /// Construct the resolved time units: whether the package has a base
    /// `Time` dimension, the owners that declare their own, and each declared
    /// unit's scale, `None` where it is no linear unit of its `Time`.
    pub fn time_unit_table(
        base_time: bool,
        time_owners: alloc::collections::BTreeSet<alloc::string::String>,
        units: alloc::collections::BTreeMap<
            alloc::string::String,
            Option<filament_exact::Rational>,
        >,
    ) -> crate::model::time_unit::TimeUnitTable {
        crate::model::time_unit::TimeUnitTable::new(base_time, time_owners, units)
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
        CheckedStatePredicate::from_package(package)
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

    /// Construct a checked timed collection shape.
    pub const fn clock_collection_shape(
        ordered: bool,
        unique: bool,
        min: u64,
        max: Option<u64>,
        map: bool,
    ) -> crate::model::timed::ClockCollectionShape {
        crate::model::timed::ClockCollectionShape::new(ordered, unique, min, max, map)
    }

    /// Construct one checked clock place.
    pub fn checked_clock_field(
        owner: EffectiveId,
        field: DeclarationKey,
        path: Vec<crate::model::timed::ClockPlaceStep>,
        name: alloc::string::String,
        presence_bit: bool,
    ) -> crate::model::timed::CheckedClockField {
        crate::model::timed::CheckedClockField::new(owner, field, path, name, presence_bit)
    }

    /// Construct one checked clock element binding.
    pub fn clock_element_binding(
        name: alloc::string::String,
        path: Vec<alloc::string::String>,
        slot: crate::model::timed::ClockSlotRef,
    ) -> crate::model::timed::ClockElementBinding {
        crate::model::timed::ClockElementBinding::new(name, path, slot)
    }

    /// Construct a checked clock constraint.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_clock_constraint(
        clock: crate::model::timed::ClockId,
        via: Vec<crate::model::timed::ClockPlaceStep>,
        slots: Vec<crate::model::timed::ClockSlotRef>,
        binding: Option<crate::model::timed::ClockElementBinding>,
        op: crate::model::task::ClockOp,
        bound: filament_exact::Rational,
        parameter: Option<usize>,
    ) -> crate::model::timed::CheckedClockConstraint {
        crate::model::timed::CheckedClockConstraint::new(
            clock, via, slots, binding, op, bound, parameter,
        )
    }

    /// Construct a checked timed predicate.
    pub fn checked_timed_predicate(
        parameters: Vec<(alloc::string::String, ValueType)>,
        body: Option<crate::node::CheckedBody>,
        package: Option<crate::model::state_graph::PackagePredicate>,
        reads_self: bool,
        slots: usize,
    ) -> crate::model::timed::CheckedTimedPredicate {
        crate::model::timed::CheckedTimedPredicate::new(
            parameters, body, package, reads_self, slots,
        )
    }

    /// Construct one checked timed guard part.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_clock_guard_part(
        data: Option<crate::model::timed::CheckedTimedPredicate>,
        presences: Vec<(crate::model::timed::ClockId, bool)>,
        element_presences: Vec<(
            crate::model::timed::ClockId,
            crate::model::timed::ClockElementBinding,
            bool,
        )>,
        elements: Vec<crate::model::timed::ClockElementBinding>,
        binders: Vec<crate::model::timed::ClockElementBinding>,
        empty_collection_branch: bool,
        clocks: Vec<crate::model::timed::CheckedClockConstraint>,
        families: Vec<crate::model::timed::CheckedClockFamily>,
    ) -> crate::model::timed::CheckedClockGuardPart {
        crate::model::timed::CheckedClockGuardPart::new(
            data,
            presences,
            element_presences,
            elements,
            binders,
            empty_collection_branch,
            clocks,
            families,
        )
    }

    /// Construct a checked quantified clock family.
    pub fn checked_clock_family(
        path: Vec<alloc::string::String>,
        each: bool,
        parts: Vec<crate::model::timed::CheckedClockGuardPart>,
    ) -> crate::model::timed::CheckedClockFamily {
        crate::model::timed::CheckedClockFamily::new(path, each, parts)
    }

    /// Construct a checked operation clock-parameter range.
    pub fn checked_clock_parameter_range(
        operation: crate::model::operation::ClauseOperation,
        position: usize,
        range: Vec<crate::model::timed::ClockId>,
        receiver_only: Vec<crate::model::timed::ClockId>,
    ) -> crate::model::timed::CheckedClockParameterRange {
        crate::model::timed::CheckedClockParameterRange::new(
            operation,
            position,
            range,
            receiver_only,
        )
    }

    /// Construct a checked operation guard.
    pub fn checked_clock_guard(
        clause: alloc::string::String,
        operation: crate::model::operation::ClauseOperation,
        parts: Vec<crate::model::timed::CheckedClockGuardPart>,
    ) -> crate::model::timed::CheckedClockGuard {
        crate::model::timed::CheckedClockGuard::new(clause, operation, parts)
    }

    /// Construct a checked reset selection.
    pub fn checked_clock_selection(
        path: Vec<alloc::string::String>,
        name: alloc::string::String,
        binder: alloc::string::String,
        predicate: Option<crate::model::timed::CheckedTimedPredicate>,
        presence_condition: bool,
    ) -> crate::model::timed::CheckedClockSelection {
        crate::model::timed::CheckedClockSelection::new(
            path,
            name,
            binder,
            predicate,
            presence_condition,
        )
    }

    /// Construct one checked clock reset.
    pub fn checked_clock_reset(
        clock: crate::model::timed::ClockId,
        value: filament_exact::Rational,
        selection: Option<crate::model::timed::CheckedClockSelection>,
        parameter: Option<usize>,
        slots: Vec<u64>,
    ) -> crate::model::timed::CheckedClockReset {
        crate::model::timed::CheckedClockReset::new(clock, value, selection, parameter, slots)
    }

    /// Construct one checked collection write.
    pub fn checked_clock_collection_write(
        field: alloc::string::String,
        written: crate::model::timed::CheckedClockWritten,
    ) -> crate::model::timed::CheckedClockCollectionWrite {
        crate::model::timed::CheckedClockCollectionWrite::new(field, written)
    }

    /// Construct one checked operation reset table.
    pub fn checked_clock_resets(
        clause: alloc::string::String,
        operation: crate::model::operation::ClauseOperation,
        resets: Vec<crate::model::timed::CheckedClockReset>,
        writes: Vec<crate::model::timed::CheckedClockCollectionWrite>,
        drops: Vec<crate::model::timed::ClockId>,
        requires: Vec<(crate::model::timed::ClockId, bool)>,
    ) -> crate::model::timed::CheckedClockResets {
        crate::model::timed::CheckedClockResets::new(
            clause, operation, resets, writes, drops, requires,
        )
    }

    /// Construct one checked invariant alternative.
    pub fn checked_clock_alternative(
        presences: Vec<(crate::model::timed::ClockId, bool)>,
        predicate: crate::model::timed::CheckedTimedPredicate,
    ) -> crate::model::timed::CheckedClockAlternative {
        crate::model::timed::CheckedClockAlternative::new(presences, predicate)
    }

    /// Construct a checked time invariant.
    pub fn checked_time_invariant(
        name: alloc::string::String,
        context: EffectiveId,
        alternatives: Vec<crate::model::timed::CheckedClockAlternative>,
        bounds: Vec<crate::model::timed::CheckedClockConstraint>,
        binders: Vec<crate::model::timed::ClockElementBinding>,
        from_bound: bool,
    ) -> crate::model::timed::CheckedTimeInvariant {
        crate::model::timed::CheckedTimeInvariant::new(
            name,
            context,
            alternatives,
            bounds,
            binders,
            from_bound,
        )
    }

    /// Construct a source-free time-source identity.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_time_source_ref(
        model: alloc::string::String,
        model_node: NodeKey,
        source: TimeSourceKind,
        tick_operation_key: Option<DeclarationKey>,
        tick_operation_anchor: Option<NodeKey>,
        unit: alloc::string::String,
        unit_node: NodeKey,
        time_dimension: NodeKey,
    ) -> crate::model::timed::CheckedTimeSourceRef {
        crate::model::timed::CheckedTimeSourceRef::new(
            model,
            model_node,
            source,
            tick_operation_key,
            tick_operation_anchor,
            unit,
            unit_node,
            time_dimension,
        )
    }

    /// Construct a source-free checked timed model.
    #[allow(clippy::too_many_arguments)]
    pub fn checked_timed_model(
        model: alloc::string::String,
        model_node: NodeKey,
        clocks: Vec<crate::model::timed::CheckedClockField>,
        clock_parameters: Vec<crate::model::timed::CheckedClockParameterRange>,
        dimensions: Vec<(EffectiveId, Option<u64>)>,
        guards: Vec<crate::model::timed::CheckedClockGuard>,
        resets: Vec<crate::model::timed::CheckedClockResets>,
        invariants: Vec<crate::model::timed::CheckedTimeInvariant>,
        urgency: Vec<crate::model::timed::CheckedUrgency>,
        place_nodes: Vec<NodeKey>,
    ) -> crate::model::timed::CheckedTimedModel {
        crate::model::timed::CheckedTimedModel::new(
            model,
            model_node,
            clocks,
            clock_parameters,
            dimensions,
            guards,
            resets,
            invariants,
            urgency,
            place_nodes,
        )
    }
}
