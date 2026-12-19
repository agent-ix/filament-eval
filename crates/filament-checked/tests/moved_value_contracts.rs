// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400 source-free checked values retain evaluator-readable data.
#![cfg(feature = "construct")]

mod common;

use std::collections::BTreeMap;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::capability::Capability;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::function::CheckedFunctions;
use filament_checked::model::hyper::{
    CheckedHyperClause, CheckedModelRelation, HyperForm, HyperIdentity, QuantifierKind, StepRead,
};
use filament_checked::model::observation::Observation;
use filament_checked::model::operation::OperationKey;
use filament_checked::model::operation_clause::CheckedOperationClause;
use filament_checked::model::plan::PlanShape;
use filament_checked::model::probabilistic::{Bound, ProbForm, ProbScheduler, ReachTarget};
use filament_checked::model::protocol::{CheckedOrdering, ProtocolNodeId};
use filament_checked::model::refinement::RefinementEmissionFailure;
use filament_checked::model::scope::CheckedScopeView;
use filament_checked::model::state_graph::StateGraphFormView;
use filament_checked::model::task::ClockOp;
use filament_checked::model::task::{Arrival, Criticality, ScheduleClaim, SchedulingPolicy, Wcet};
use filament_checked::model::temporal::TimeSourceKind;
use filament_checked::model::temporal::{CaptureSite, FormulaNode, FormulaNodeId, TemporalProfile};
use filament_checked::model::timed::{
    CheckedTimedModel, CheckedUrgency, ClockPlaceStep, ClockSlotRef,
};
use filament_checked::node::{CheckedLiteral, NodeKind};
use filament_exact::{NodeKey, PathSegment, Rational, Value};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner, OperationClauseKind};
use filament_semantic_value::protocol::{ChannelCapacity, ChannelDelivery, ChannelOverflow};
use ix_trace_rs::trace;

#[trace("FR-019-AC-3")]
#[test]
fn protocol_node_identity_keeps_downstream_const_patterns() {
    const ROOT: ProtocolNodeId = ProtocolNodeId::new(7);
    assert!(matches!(ProtocolNodeId::new(7), ROOT));
    assert!(!matches!(ProtocolNodeId::new(8), ROOT));
}

fn node(name: &str) -> NodeKey {
    common::node_key("fixture", name, 0)
}

fn key(name: &str) -> DeclarationKey {
    DeclarationKey {
        package: "fixture".to_owned(),
        node: name.to_owned(),
    }
}

fn operation(name: &str) -> OperationKey {
    OperationKey {
        declaring: key("Counter"),
        operation: common::identifier(name),
    }
}

fn rational(value: i64) -> Rational {
    common::rational(value)
}

fn boolean_body(owner: &str) -> (filament_checked::node::CheckedBody, ExpressionLocation) {
    let location = ExpressionLocation::root(ExpressionOwner::Expression);
    let body = construct::checked_body(
        construct::body_identity(),
        vec![construct::node(
            NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
            filament_exact::ValueType::Boolean,
            location.clone(),
        )],
    )
    .unwrap_or_else(|| panic!("fixture body `{owner}` has a root"));
    (body, location)
}

fn occurrence(name: &str) -> filament_semantic_value::provenance::OccurrenceKey {
    filament_semantic_value::provenance::OccurrenceKey::new(node(name), common::origin("claim", 0))
}

fn subject() -> filament_checked::model::probabilistic::ModelSubjectRef {
    filament_checked::model::probabilistic::ModelSubjectRef {
        alias: "model".to_owned(),
        package: filament_checked::model::domain_package::DomainPackageRef {
            identity: "test/orders".to_owned(),
        },
    }
}

#[trace("FR-400-AC-8")]
#[test]
fn expression_construct_preserves_parameter_order_body_and_slots() {
    let (body, _) = boolean_body("expression");
    let expression: CheckedExpression = construct::checked_expression(
        vec![
            ("first".to_owned(), filament_exact::ValueType::Integer),
            ("second".to_owned(), filament_exact::ValueType::Boolean),
        ],
        body,
        2,
        construct::formed_units(vec![]),
    );

    assert_eq!(
        expression.parameters(),
        &[
            ("first".to_owned(), filament_exact::ValueType::Integer),
            ("second".to_owned(), filament_exact::ValueType::Boolean),
        ]
    );
    assert_eq!(expression.slots(), 2);
    assert!(matches!(
        expression.body().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
}

#[trace("FR-400-AC-8")]
#[test]
fn operation_clause_construct_preserves_position_observations_and_result_flag() {
    let (body, location) = boolean_body("operation clause");
    let observations = construct::observations(vec![(location.clone(), Observation::Post)]);
    let declaring = common::effective("fixture", "Counter");
    let clause: CheckedOperationClause = construct::checked_operation_clause(
        key("increment"),
        declaring.clone(),
        "increment".to_owned(),
        OperationClauseKind::Ensures,
        2,
        vec![("result".to_owned(), filament_exact::ValueType::Integer)],
        body,
        observations,
        1,
        true,
    );

    assert_eq!(clause.operation(), &key("increment"));
    assert_eq!(clause.declaring(), &declaring);
    assert_eq!(clause.operation_name(), "increment");
    assert_eq!(clause.kind(), OperationClauseKind::Ensures);
    assert_eq!(clause.position(), 2);
    assert_eq!(
        clause.parameters(),
        &[("result".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(
        clause.reads().collect::<Vec<_>>(),
        vec![(&location, Observation::Post)]
    );
    assert_eq!(clause.slots(), 1);
    assert!(clause.has_result());
    assert!(matches!(
        clause.body().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
}

#[trace("FR-400-AC-8")]
#[test]
fn plan_construct_preserves_identity_declarations_and_order() {
    let object = common::effective("fixture", "Counter");
    let operation = construct::plan_operation(
        object.clone(),
        "advance".to_owned(),
        vec![("amount".to_owned(), filament_exact::ValueType::Integer)],
    );
    let population = construct::plan_population("items".to_owned(), key("items"), object.clone());
    let object_node = node("counter-type");
    let shape: PlanShape = construct::plan_shape(
        node("plan"),
        node("state"),
        node("step"),
        node("arguments"),
        Some(filament_exact::ValueType::Integer),
        Some(node("receiver-union")),
        vec![(object.clone(), "CounterCase".to_owned())],
        object.clone(),
        vec!["status".to_owned(), "count".to_owned()],
        BTreeMap::from([(object.clone(), object_node.clone())]),
        vec![population],
        vec![operation],
        vec![("limit".to_owned(), filament_exact::ValueType::Integer)],
    );
    let plan = construct::checked_plan(shape);

    assert_eq!(plan.shape().plan(), &node("plan"));
    assert_eq!(plan.shape().state(), &node("state"));
    assert_eq!(plan.shape().step(), &node("step"));
    assert_eq!(plan.shape().arguments(), &node("arguments"));
    assert_eq!(
        plan.shape().receiver_type(),
        Some(&filament_exact::ValueType::Integer)
    );
    assert_eq!(plan.shape().receiver_union(), Some(&node("receiver-union")));
    assert_eq!(
        plan.shape().receiver_cases(),
        &[(object.clone(), "CounterCase".to_owned())]
    );
    assert_eq!(plan.shape().grammar(), &object);
    assert_eq!(plan.shape().inline(), ["status", "count"]);
    assert_eq!(
        plan.shape().objects(),
        &BTreeMap::from([(object.clone(), object_node)])
    );
    assert_eq!(plan.shape().populations().len(), 1);
    assert_eq!(plan.shape().populations()[0].field(), "items");
    assert_eq!(plan.shape().populations()[0].key(), &key("items"));
    assert_eq!(plan.shape().populations()[0].object(), &object);
    assert_eq!(plan.shape().operations().len(), 1);
    assert_eq!(plan.shape().operations()[0].declaring(), &object);
    assert_eq!(plan.shape().operations()[0].name(), "advance");
    assert_eq!(
        plan.shape().operations()[0].parameters(),
        &[("amount".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(
        plan.shape().argument_fields(),
        &[("limit".to_owned(), filament_exact::ValueType::Integer)]
    );
}

#[trace("FR-400-AC-8")]
#[test]
fn task_construct_preserves_timing_variants_and_checked_set_identity() {
    let periodic = construct::task(
        "fast".to_owned(),
        Arrival::Periodic {
            period: rational(5),
        },
        rational(9),
        rational(1),
        Wcet::Dual {
            lo: rational(2),
            hi: rational(4),
        },
        Some(3),
        Criticality::Hi,
        rational(1),
        rational(2),
    );
    let sporadic = construct::task(
        "slow".to_owned(),
        Arrival::Sporadic {
            min_interarrival: rational(11),
        },
        rational(15),
        rational(2),
        Wcet::Single(rational(6)),
        None,
        Criticality::Lo,
        rational(0),
        rational(1),
    );
    let set = construct::checked_task_set(
        "tasks".to_owned(),
        Some("ms".to_owned()),
        Some(node("unit")),
        Some(node("dimension")),
        vec![periodic, sporadic],
    );

    assert_eq!(set.name(), "tasks");
    assert_eq!(set.unit(), Some("ms"));
    assert_eq!(set.unit_node(), Some(&node("unit")));
    assert_eq!(set.dimension_node(), Some(&node("dimension")));
    assert_eq!(set.tasks().len(), 2);
    let fast = &set.tasks()[0];
    assert_eq!(fast.name(), "fast");
    assert_eq!(
        fast.arrival(),
        &Arrival::Periodic {
            period: rational(5)
        }
    );
    assert_eq!(fast.deadline(), &rational(9));
    assert_eq!(fast.bcet(), &rational(1));
    assert_eq!(
        fast.wcet(),
        &Wcet::Dual {
            lo: rational(2),
            hi: rational(4)
        }
    );
    assert_eq!(fast.priority(), Some(3));
    assert_eq!(fast.criticality(), Criticality::Hi);
    assert_eq!(fast.jitter(), &rational(1));
    assert_eq!(fast.blocking(), &rational(2));
    let slow = &set.tasks()[1];
    assert_eq!(slow.name(), "slow");
    assert_eq!(
        slow.arrival(),
        &Arrival::Sporadic {
            min_interarrival: rational(11)
        }
    );
    assert_eq!(slow.wcet(), &Wcet::Single(rational(6)));
    assert_eq!(slow.priority(), None);
    assert_eq!(slow.criticality(), Criticality::Lo);
}

#[trace("FR-400-AC-8")]
#[test]
fn protocol_channel_construct_preserves_each_evaluator_premise() {
    let channel = construct::checked_channel(
        "events".to_owned(),
        "producer".to_owned(),
        "consumer".to_owned(),
        filament_exact::ValueType::Integer,
        Some(key("connection")),
        CheckedOrdering::Unordered,
        ChannelDelivery::AtMostOnce,
        ChannelCapacity::Literal(4),
        ChannelOverflow::Block,
    );

    assert_eq!(channel.name(), "events");
    assert_eq!(channel.from(), "producer");
    assert_eq!(channel.to(), "consumer");
    assert_eq!(channel.carries(), &filament_exact::ValueType::Integer);
    assert_eq!(channel.connection(), Some(&key("connection")));
    assert!(matches!(channel.ordering(), CheckedOrdering::Unordered));
    assert_eq!(channel.delivery(), ChannelDelivery::AtMostOnce);
    assert_eq!(channel.capacity(), &ChannelCapacity::Literal(4));
    assert_eq!(channel.overflow(), ChannelOverflow::Block);
}

#[trace("FR-400-AC-8")]
#[test]
fn protocol_loop_proof_and_control_body_keep_bodies_and_slot_order() {
    let (invariant, _) = boolean_body("invariant");
    let (variant, _) = boolean_body("variant");
    let proof = construct::checked_loop_proof(invariant, variant);
    assert!(matches!(
        proof.invariant().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
    assert!(matches!(
        proof.variant().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));

    let id = filament_checked::model::protocol::ProtocolNodeId::new(7);
    let (body, _) = boolean_body("control");
    let node_body =
        construct::checked_node_body(id, body, vec!["owner".to_owned(), "amount".to_owned()]);
    assert_eq!(node_body.node(), id);
    assert_eq!(node_body.slot_names(), &["owner", "amount"]);
    assert!(matches!(
        node_body.body().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
    let tree = construct::checked_control_tree(vec![construct::checked_control(
        id,
        filament_semantic_value::protocol::ProtocolNodeKind::Finish,
        "advance".to_owned(),
        vec![],
        vec![],
        false,
    )]);
    assert_eq!(tree.root().map(|control| control.node()), Some(id));
    assert_eq!(
        tree.control(id).map(|control| control.name()),
        Some("advance")
    );
    assert_eq!(tree.controls().len(), 1);
}

#[trace("FR-400-AC-8")]
#[test]
fn checked_protocol_construct_preserves_subrecord_order_and_node_identities() {
    use filament_checked::model::protocol::{
        CheckedActivation, CheckedProtocol, CheckedScheduling, CheckedTerminalMember,
    };

    let first = filament_checked::model::protocol::ProtocolNodeId::new(2);
    let second = filament_checked::model::protocol::ProtocolNodeId::new(5);
    let channel_a = construct::checked_channel(
        "first".to_owned(),
        "left".to_owned(),
        "right".to_owned(),
        filament_exact::ValueType::Integer,
        None,
        CheckedOrdering::Unordered,
        ChannelDelivery::Unknown,
        ChannelCapacity::Literal(1),
        ChannelOverflow::Reject,
    );
    let channel_b = construct::checked_channel(
        "second".to_owned(),
        "right".to_owned(),
        "left".to_owned(),
        filament_exact::ValueType::Boolean,
        Some(key("connection")),
        CheckedOrdering::Unordered,
        ChannelDelivery::AtMostOnce,
        ChannelCapacity::Literal(3),
        ChannelOverflow::Block,
    );
    let control = construct::checked_control(
        first,
        filament_semantic_value::protocol::ProtocolNodeKind::Finish,
        "done".to_owned(),
        vec!["root".to_owned()],
        vec![second],
        true,
    );
    let scopes = construct::checked_slot_scopes(
        vec![construct::checked_slot_binder(
            "item".to_owned(),
            filament_exact::ValueType::Integer,
            Some(first),
            true,
        )],
        vec![("item".to_owned(), vec![first, second])],
        BTreeMap::from([(first, std::collections::BTreeSet::from([0]))]),
        std::collections::BTreeSet::from([0]),
    );
    let obligations = construct::checked_obligations(
        CheckedActivation::OnEach {
            binder: "item".to_owned(),
            record_type: Box::new(filament_exact::ValueType::Integer),
            guard: None,
            guard_slot_names: vec![],
        },
        vec![],
        vec![],
    );
    let protocol: CheckedProtocol = construct::checked_protocol(
        "protocol".to_owned(),
        vec![second, first],
        vec![],
        vec![],
        vec![channel_a, channel_b],
        construct::checked_control_tree(vec![control]),
        vec![],
        vec![construct::checked_role(
            "left".to_owned(),
            None,
            None,
            None,
            false,
            false,
        )],
        vec![],
        vec![],
        construct::checked_memory(vec![], vec![], vec![]),
        CheckedTerminalMember::Any,
        CheckedScheduling::Adversarial,
        obligations,
        construct::checked_slots(vec![], vec![], vec![], vec![], vec![], scopes),
        vec![],
        vec![],
        vec![],
        Some((second, "done".to_owned())),
        vec![],
        vec![],
        Some(node("protocol")),
    );

    assert_eq!(protocol.name(), "protocol");
    assert_eq!(protocol.resolved_anchors(), &[second, first]);
    assert!(protocol.attempts().is_empty());
    assert!(protocol.recommendations().is_empty());
    assert_eq!(
        protocol
            .channels()
            .iter()
            .map(|channel| channel.name())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(
        protocol.controls().root().map(|control| control.node()),
        Some(first)
    );
    assert!(protocol.edges().is_empty());
    assert_eq!(protocol.roles().len(), 1);
    assert!(protocol.parallels().is_empty());
    assert!(protocol.awaits().is_empty());
    assert!(protocol.memory().parallels().is_empty());
    assert!(protocol.memory().fences().is_empty());
    assert!(protocol.memory().accesses().is_empty());
    assert!(matches!(protocol.terminal(), CheckedTerminalMember::Any));
    assert_eq!(protocol.scheduling(), CheckedScheduling::Adversarial);
    assert!(
        matches!(protocol.obligations().activation(), CheckedActivation::OnEach { binder, .. } if binder == "item")
    );
    assert_eq!(protocol.slots().scopes().binders()[0].node(), Some(first));
    assert!(protocol.compensation_operations().is_empty());
    assert!(protocol.requirements().is_empty());
    assert!(protocol.relationships().is_empty());
    assert_eq!(protocol.finish(), Some((second, "done")));
    assert!(protocol.vias().is_empty());
    assert!(protocol.owners().is_empty());
    assert_eq!(protocol.node(), Some(&node("protocol")));
}

#[trace("FR-400-AC-8")]
#[test]
fn protocol_node_key_projection_preserves_only_evaluator_identities() {
    use filament_checked::model::protocol::CheckedProtocolNodeKeys;

    let binder_a = construct::checked_protocol_binder_key(
        "item".to_owned(),
        0,
        Some(filament_checked::model::protocol::ProtocolNodeId::new(3)),
        node("binder"),
        node("integer-type"),
    );
    let binder_b = construct::checked_protocol_binder_key(
        "enabled".to_owned(),
        1,
        None,
        node("enabled"),
        node("boolean-type"),
    );
    let keys: CheckedProtocolNodeKeys = construct::checked_protocol_node_keys(
        Some(node("clause")),
        BTreeMap::new(),
        BTreeMap::new(),
        BTreeMap::new(),
        BTreeMap::from([(2, node("compensation-2")), (5, node("compensation-5"))]),
        None,
        vec![binder_a, binder_b],
        vec![],
    );

    assert_eq!(keys.clause(), Some(&node("clause")));
    assert_eq!(keys.binders().len(), 2);
    assert_eq!(keys.binders()[0].name(), "item");
    assert_eq!(keys.binders()[0].level(), 0);
    assert_eq!(
        keys.binders()[0].introducing(),
        Some(filament_checked::model::protocol::ProtocolNodeId::new(3))
    );
    assert_eq!(keys.binders()[0].node(), &node("binder"));
    assert_eq!(keys.binders()[0].semantic_type(), &node("integer-type"));
    assert_eq!(keys.binders()[1].name(), "enabled");
    assert_eq!(keys.binders()[1].introducing(), None);
    assert_eq!(
        keys.compensations(),
        &BTreeMap::from([(2, node("compensation-2")), (5, node("compensation-5")),])
    );
}

#[trace("FR-400-AC-8")]
#[test]
fn dispatch_table_projection_preserves_candidate_indices_and_receiver_order() {
    use filament_checked::model::dispatch::DispatchTable;

    let first = common::effective("fixture", "Base");
    let second = common::effective("fixture", "Derived");
    let table: DispatchTable = construct::dispatch_table(
        vec![
            (
                first.clone(),
                construct::dispatch_candidate(7, Some(8), vec![8, 9]),
            ),
            (
                second.clone(),
                construct::dispatch_candidate(10, None, vec![11]),
            ),
        ],
        3,
    );

    assert_eq!(table.candidate_count(), 3);
    assert_eq!(table.entries().len(), 2);
    assert_eq!(table.entries()[0].0, first);
    assert_eq!(table.entries()[0].1.body(), 7);
    assert_eq!(table.entries()[0].1.precondition(), Some(8));
    assert_eq!(table.entries()[0].1.precondition_clauses(), &[8, 9]);
    assert_eq!(table.entries()[1].0, second);
    assert_eq!(table.entries()[1].1.body(), 10);
    assert_eq!(table.entries()[1].1.precondition(), None);
    assert_eq!(table.entries()[1].1.precondition_clauses(), &[11]);
    assert_eq!(
        table.linked_for(&second).map(|candidate| candidate.body()),
        Some(10)
    );
}

#[trace("FR-400-AC-8")]
#[test]
fn function_collection_preserves_index_identity_body_and_callable_filtering() {
    let (first_body, _) = boolean_body("first function");
    let (second_body, _) = boolean_body("second function");
    let functions: CheckedFunctions = construct::checked_functions(vec![
        construct::checked_function(
            node("first-function"),
            "visible".to_owned(),
            vec![("value".to_owned(), filament_exact::ValueType::Integer)],
            filament_exact::ValueType::Boolean,
            first_body,
            1,
            construct::formed_units(vec![]),
            true,
            true,
        ),
        construct::checked_function(
            node("second-function"),
            "internal".to_owned(),
            vec![],
            filament_exact::ValueType::Integer,
            second_body,
            0,
            construct::formed_units(vec![]),
            false,
            false,
        ),
    ]);

    assert_eq!(functions.functions().len(), 2);
    assert_eq!(
        functions.function_identity_at(0),
        Some(&node("first-function"))
    );
    assert_eq!(
        functions.function_identity_at(1),
        Some(&node("second-function"))
    );
    assert_eq!(
        functions.function_identity("visible"),
        Some(&node("first-function"))
    );
    assert_eq!(functions.function_identity("absent"), None);
    let state = functions.function_state(0).expect("indexed function state");
    assert_eq!(state.name(), "visible");
    assert_eq!(
        state.parameters(),
        &[("value".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(state.slots(), 1);
    assert!(state.formed_units().units().is_empty());
    assert!(matches!(
        state.body().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
    let callable = functions
        .callable("visible")
        .expect("name-callable function");
    assert_eq!(callable.identity(), &node("first-function"));
    assert_eq!(
        callable.parameters(),
        &[("value".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(callable.result(), &filament_exact::ValueType::Boolean);
    assert!(callable.is_importable());
    assert!(functions.callable("internal").is_none());
    assert!(functions
        .callable_by_identity(&node("first-function"))
        .is_some());
    assert!(functions
        .callable_by_identity(&node("second-function"))
        .is_none());
}

#[trace("FR-400-AC-8")]
#[test]
fn checked_task_sets_preserve_claim_release_and_mode_switch_order() {
    use filament_checked::model::task::CheckedTaskSets;

    let first = construct::checked_task_set(
        "first".to_owned(),
        None,
        None,
        None,
        vec![construct::task(
            "alpha".to_owned(),
            Arrival::Periodic {
                period: rational(4),
            },
            rational(8),
            rational(1),
            Wcet::Single(rational(2)),
            Some(1),
            Criticality::Lo,
            rational(0),
            rational(0),
        )],
    );
    let second = construct::checked_task_set("second".to_owned(), None, None, None, vec![]);
    let operation_a = construct::probabilistic_operation(
        "model".to_owned(),
        key("advance"),
        common::effective("fixture", "Counter"),
        None,
        "advance".to_owned(),
    );
    let operation_b = construct::probabilistic_operation(
        "model".to_owned(),
        key("finish"),
        common::effective("fixture", "Counter"),
        None,
        "finish".to_owned(),
    );
    let claim = construct::checked_schedule_claim(
        "schedulable".to_owned(),
        "first".to_owned(),
        ScheduleClaim::Schedulable(SchedulingPolicy::Edf),
        Some(node("claim")),
        4,
    );
    let sets: CheckedTaskSets = construct::checked_task_sets(
        vec![first, second],
        vec![claim],
        vec![
            construct::checked_release("first".to_owned(), "alpha".to_owned(), operation_a.clone()),
            construct::checked_release("first".to_owned(), "alpha".to_owned(), operation_b.clone()),
        ],
        vec![construct::checked_mode_switch(
            "first".to_owned(),
            operation_b.clone(),
        )],
    );

    assert_eq!(
        sets.task_sets()
            .iter()
            .map(|set| set.name())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(sets.claims().len(), 1);
    assert_eq!(sets.claims()[0].name(), "schedulable");
    assert_eq!(sets.claims()[0].task_set(), "first");
    assert_eq!(
        sets.claims()[0].claim(),
        &ScheduleClaim::Schedulable(SchedulingPolicy::Edf)
    );
    assert_eq!(sets.claims()[0].node(), Some(&node("claim")));
    assert_eq!(sets.claims()[0].occurrence(), 4);
    assert_eq!(
        sets.releases()
            .iter()
            .map(|release| release.operation().name())
            .collect::<Vec<_>>(),
        ["advance", "finish"]
    );
    assert_eq!(sets.released_by(&key("advance")).count(), 1);
    assert_eq!(sets.releases()[0].task_set(), "first");
    assert_eq!(sets.releases()[0].task(), "alpha");
    assert_eq!(sets.mode_switches().len(), 1);
    assert_eq!(sets.mode_switches()[0].task_set(), "first");
    assert_eq!(sets.mode_switches()[0].operation(), &operation_b);
    assert_eq!(
        sets.task_set_of(&sets.claims()[0]).map(|set| set.name()),
        Some("first")
    );
}

#[trace("FR-400-AC-8")]
#[test]
fn probabilistic_model_preserves_values_and_declaration_order_without_sites() {
    use filament_checked::model::probabilistic::{CheckedProbabilisticModel, DelayDistribution};

    let operation = construct::probabilistic_operation(
        "model".to_owned(),
        key("advance"),
        common::effective("fixture", "Counter"),
        None,
        "advance".to_owned(),
    );
    let random = construct::checked_random_parameter(
        2,
        operation.clone(),
        "amount".to_owned(),
        1,
        filament_exact::ValueType::Integer,
        vec![construct::support_value(
            CheckedLiteral(Value::Integer(filament_exact::Integer::from(7_i64))),
            rational(3),
            rational(1),
        )],
    );
    let (reward_body, _) = boolean_body("reward");
    let reward = construct::checked_reward(
        3,
        "score".to_owned(),
        operation.clone(),
        vec![("amount".to_owned(), filament_exact::ValueType::Integer)],
        filament_exact::ValueType::Integer,
        reward_body,
        1,
        vec!["amount".to_owned()],
        Some(node("reward-function")),
        Some(PathSegment::Text("reward-expression".to_owned())),
        Some(node("Counter")),
        Some(filament_semantic_value::checking::CheckMode::Linked),
    );
    let read_reward = construct::checked_read_reward(
        4,
        "read_score".to_owned(),
        operation.clone(),
        vec![("amount".to_owned(), filament_exact::ValueType::Integer)],
        node("reward-type"),
        node("read-reward-function"),
    );
    let workload = construct::workload(
        5,
        "weights".to_owned(),
        "model".to_owned(),
        "test/orders".to_owned(),
        Some(key("model")),
        vec![(operation.clone(), rational(8))],
    );
    let delay = construct::checked_delay(
        6,
        operation.clone(),
        DelayDistribution::UniformRange {
            lower: rational(2),
            upper: rational(9),
        },
    );
    let model: CheckedProbabilisticModel = construct::checked_probabilistic_model(
        vec![random],
        vec![reward],
        vec![read_reward],
        vec![workload],
        vec![delay],
        vec![],
    );

    assert_eq!(model.random_parameters().len(), 1);
    assert_eq!(model.random_parameters()[0].declared(), 2);
    assert_eq!(model.random_parameters()[0].operation(), &operation);
    assert_eq!(model.random_parameters()[0].parameter(), "amount");
    assert_eq!(model.random_parameters()[0].position(), 1);
    assert_eq!(
        model.random_parameters()[0].value_type(),
        &filament_exact::ValueType::Integer
    );
    assert!(model.random_parameters()[0].support()[0]
        .value()
        .equals(
            &CheckedLiteral(Value::Integer(filament_exact::Integer::from(7_i64))),
            &common::bounds(),
            &common::storage()
        )
        .expect("a comparison"));
    assert_eq!(
        model.random_parameters()[0].support()[0].weight(),
        &rational(3)
    );
    assert_eq!(
        model.random_parameters()[0].support()[0].probability(),
        &rational(1)
    );
    assert_eq!(
        model
            .random_parameter(&key("advance"), "amount")
            .map(|item| item.declared()),
        Some(2)
    );
    assert_eq!(model.rewards().len(), 1);
    assert_eq!(model.rewards()[0].declared(), 3);
    assert_eq!(model.rewards()[0].name(), "score");
    assert_eq!(model.rewards()[0].operation(), &operation);
    assert_eq!(
        model.rewards()[0].parameters(),
        &[("amount".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(
        model.rewards()[0].value_type(),
        &filament_exact::ValueType::Integer
    );
    assert_eq!(model.rewards()[0].slots(), 1);
    assert_eq!(model.rewards()[0].slot_names(), &["amount"]);
    assert_eq!(
        model.rewards()[0].function(),
        Some(&node("reward-function"))
    );
    assert_eq!(
        model.rewards()[0].expression_operand(),
        Some(&PathSegment::Text("reward-expression".to_owned()))
    );
    assert_eq!(model.rewards()[0].declaring_node(), Some(&node("Counter")));
    assert_eq!(
        model.rewards()[0].function_mode(),
        Some(filament_semantic_value::checking::CheckMode::Linked)
    );
    assert!(matches!(
        model.rewards()[0].body().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
    assert_eq!(model.read_rewards().len(), 1);
    assert_eq!(model.read_rewards()[0].declared(), 4);
    assert_eq!(model.read_rewards()[0].name(), "read_score");
    assert_eq!(model.read_rewards()[0].operation(), &operation);
    assert_eq!(
        model.read_rewards()[0].parameters(),
        &[("amount".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(model.read_rewards()[0].value_type(), &node("reward-type"));
    assert_eq!(
        model.read_rewards()[0].function(),
        &node("read-reward-function")
    );
    assert_eq!(model.workloads()[0].declared(), 5);
    assert_eq!(model.workloads()[0].name(), "weights");
    assert_eq!(model.workloads()[0].model(), "model");
    assert_eq!(model.workloads()[0].model_key(), Some(&key("model")));
    assert_eq!(
        model.workloads()[0].operations(),
        &[(operation.clone(), rational(8))]
    );
    assert_eq!(
        model.workload("weights").map(|item| item.declared()),
        Some(5)
    );
    assert_eq!(model.delays()[0].declared(), 6);
    assert_eq!(model.delays()[0].operation(), &operation);
    assert_eq!(
        model.delays()[0].distribution(),
        &DelayDistribution::UniformRange {
            lower: rational(2),
            upper: rational(9)
        }
    );
    assert_eq!(
        model.delay(&key("advance")),
        Some(&DelayDistribution::UniformRange {
            lower: rational(2),
            upper: rational(9)
        })
    );
    assert!(model.claims().is_empty());
}

#[trace("FR-400-AC-8")]
#[test]
fn temporal_aggregate_construct_preserves_each_optional_expression_and_slots() {
    let (value, _) = boolean_body("aggregate value");
    let (filter, _) = boolean_body("aggregate filter");
    let (predicate, _) = boolean_body("aggregate predicate");
    let (threshold, _) = boolean_body("aggregate threshold");
    let aggregate = construct::checked_aggregate_conditions(
        Some((value, 1)),
        Some((filter, 2)),
        Some((predicate, 3)),
        (threshold, 4),
    );

    assert_eq!(aggregate.value().map(|(_, slots)| slots), Some(1));
    assert_eq!(aggregate.filter().map(|(_, slots)| slots), Some(2));
    assert_eq!(aggregate.predicate().map(|(_, slots)| slots), Some(3));
    assert_eq!(aggregate.threshold().1, 4);
    let read = aggregate.read();
    assert_eq!(read.value.map(|(_, slots)| slots), Some(1));
    assert_eq!(read.filter.map(|(_, slots)| slots), Some(2));
    assert_eq!(read.predicate.map(|(_, slots)| slots), Some(3));
    assert_eq!(read.threshold.1, 4);
    assert!(matches!(
        read.threshold.0.kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
}

#[trace("FR-400-AC-8")]
#[test]
fn temporal_clause_construct_preserves_claim_formula_and_activation_projection() {
    let formula = || {
        construct::checked_formula(
            vec![
                FormulaNode::Constant(false),
                FormulaNode::Not(FormulaNodeId::from_arena_index(0)),
            ],
            FormulaNodeId::from_arena_index(1),
        )
    };
    let claim = construct::temporal_claim(BTreeMap::new(), true, vec![], Default::default(), true);
    let clause = construct::checked_temporal_clause(
        "eventually".to_owned(),
        TemporalProfile::InfiniteTrace,
        ("item".to_owned(), filament_exact::ValueType::Integer),
        "clock".to_owned(),
        node("clock-binding"),
        None,
        formula(),
        filament_checked::model::temporal::Activation::Each { guarded: true },
        Some(("enabled".to_owned(), filament_exact::ValueType::Boolean)),
        vec![("saved".to_owned(), filament_exact::ValueType::Integer)],
        vec![],
        vec![],
        claim.clone(),
        CaptureSite::Activations,
        BTreeMap::new(),
        None,
        false,
        &common::bounds(),
        &common::storage(),
    )
    .expect("a temporal clause");

    assert_eq!(clause.name(), "eventually");
    assert_eq!(clause.profile(), TemporalProfile::InfiniteTrace);
    assert_eq!(
        clause.over(),
        &("item".to_owned(), filament_exact::ValueType::Integer)
    );
    assert_eq!(clause.clock(), "clock");
    assert_eq!(clause.clock_binding(), &node("clock-binding"));
    assert_eq!(clause.horizon(), None);
    assert_eq!(clause.formula().nodes(), formula().nodes());
    assert_eq!(
        clause.activation(),
        filament_checked::model::temporal::Activation::Each { guarded: true }
    );
    assert_eq!(
        clause.trigger(),
        Some(&("enabled".to_owned(), filament_exact::ValueType::Boolean))
    );
    assert_eq!(
        clause.captures(),
        &[("saved".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert!(clause.fairness().is_empty());
    assert!(clause.protocol_fairness().is_empty());
    assert_eq!(clause.claim(), &claim);
    assert_eq!(clause.capture_site(), CaptureSite::Activations);
}

#[trace("FR-400-AC-8")]
#[test]
fn refinement_construct_preserves_subject_identity_and_emission_outcome() {
    let refinement = construct::checked_refinement(
        "r".to_owned(),
        "Abstract".to_owned(),
        "Concrete".to_owned(),
        vec![],
        vec![],
        vec![],
        vec![],
        Some(node("refinement")),
        Some(node("abstract-protocol")),
        Some(node("concrete-protocol")),
        Some(node("abstract-subject")),
        Some(node("concrete-subject")),
        true,
        None,
        vec![],
    );

    assert_eq!(refinement.name(), "r");
    assert_eq!(refinement.abstract_model(), "Abstract");
    assert_eq!(refinement.concrete_model(), "Concrete");
    assert!(refinement.populations().is_empty());
    assert!(refinement.objects().is_empty());
    assert!(refinement.steps().is_empty());
    assert!(refinement.history().is_empty());
    assert_eq!(refinement.identity(), Some(&node("refinement")));
    assert_eq!(
        refinement.abstract_protocol(),
        Some(&node("abstract-protocol"))
    );
    assert_eq!(
        refinement.concrete_protocol(),
        Some(&node("concrete-protocol"))
    );
    assert_eq!(
        refinement.abstract_subject(),
        Some(&node("abstract-subject"))
    );
    assert_eq!(
        refinement.concrete_subject(),
        Some(&node("concrete-subject"))
    );
    let emission = refinement.emission().expect("identity is emitted");
    assert_eq!(emission.identity(), &node("refinement"));
    assert!(emission.proof_eligible());

    let missing_subject = construct::checked_refinement(
        "missing".to_owned(),
        "A".to_owned(),
        "C".to_owned(),
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        None,
        None,
        None,
        None,
        false,
        Some(RefinementEmissionFailure::MissingSubject),
        vec![],
    );
    assert_eq!(
        missing_subject.emission(),
        Err(RefinementEmissionFailure::MissingSubject)
    );
}

#[trace("FR-400-AC-8")]
#[test]
fn probabilistic_claim_construct_preserves_form_activation_and_identity() {
    let predicate = construct::checked_probabilistic_predicate(
        None,
        Some((occurrence("claim"), node("predicate"))),
        2,
    );
    let activation = construct::claim_activation(
        Some("item".to_owned()),
        Some(Box::new(filament_exact::ValueType::Integer)),
        None,
    );
    let claim = construct::checked_probabilistic_claim(
        "eventually_empty".to_owned(),
        subject(),
        filament_checked::model::temporal::TemporalProfile::InfiniteTrace,
        ProbScheduler::Every,
        vec![],
        activation,
        ProbForm::Reach {
            bound: Bound::AtLeast(rational(3)),
            target: ReachTarget::Always(predicate),
        },
        Some(construct::confidence(rational(1), rational(2), rational(3))),
        Some((
            "item".to_owned(),
            filament_exact::ValueType::Integer,
            Some(node("item")),
        )),
        None,
    );

    assert_eq!(claim.name(), "eventually_empty");
    assert_eq!(claim.subject(), &subject());
    assert_eq!(
        claim.profile(),
        filament_checked::model::temporal::TemporalProfile::InfiniteTrace
    );
    assert_eq!(claim.scheduler(), &ProbScheduler::Every);
    assert!(claim.fairness().is_empty());
    assert!(claim.activation().is_each());
    assert_eq!(claim.activation().binder(), Some("item"));
    assert_eq!(
        claim.activation().value_type(),
        Some(&filament_exact::ValueType::Integer)
    );
    assert!(matches!(
        claim.form(),
        ProbForm::Reach {
            bound: Bound::AtLeast(value),
            target: ReachTarget::Always(predicate),
        } if value == &rational(3)
            && predicate.package_node() == Some(&node("predicate"))
            && predicate.slots() == 2
    ));
    assert_eq!(
        claim
            .confidence()
            .map(|c| (c.alpha(), c.beta(), c.indifference())),
        Some((&rational(1), &rational(2), &rational(3)))
    );
    assert_eq!(
        claim.over(),
        Some((
            "item",
            &filament_exact::ValueType::Integer,
            Some(&node("item"))
        ))
    );
}

#[trace("FR-186-AC-8")]
#[test]
fn probabilistic_claim_activation_preserves_absent_guard() {
    let activation = construct::claim_activation(
        Some("item".to_owned()),
        Some(Box::new(filament_exact::ValueType::Integer)),
        None,
    );

    assert!(activation.guard().is_none());
    assert_eq!(activation.guard_slots(), 0);
}

#[trace("FR-186-AC-8")]
#[test]
fn probabilistic_claim_activation_preserves_package_guard_and_slots() {
    let guard = construct::checked_probabilistic_predicate(
        None,
        Some((occurrence("claim"), node("activation_guard"))),
        3,
    );
    let activation = construct::claim_activation(
        Some("item".to_owned()),
        Some(Box::new(filament_exact::ValueType::Integer)),
        Some(guard),
    );

    assert_eq!(activation.binder(), Some("item"));
    assert_eq!(
        activation
            .guard()
            .and_then(|predicate| predicate.package_node()),
        Some(&node("activation_guard"))
    );
    assert_eq!(activation.guard_slots(), 3);
}

#[trace("FR-186-AC-8")]
#[test]
fn probabilistic_claim_activation_preserves_source_guard_body_and_slots() {
    let (guard_body, _) = boolean_body("activation_guard");
    let (expected_body, _) = boolean_body("activation_guard");
    let guard = construct::checked_probabilistic_predicate(Some(guard_body), None, 4);
    let activation = construct::claim_activation(
        Some("item".to_owned()),
        Some(Box::new(filament_exact::ValueType::Integer)),
        Some(guard),
    );

    assert_eq!(
        format!(
            "{:?}",
            activation.guard().and_then(|predicate| predicate.body())
        ),
        format!("{:?}", Some(&expected_body))
    );
    assert_eq!(activation.guard_slots(), 4);
}

#[trace("FR-400-AC-8")]
#[test]
fn state_graph_claim_construct_preserves_form_variant_and_outer_claim() {
    let object = common::effective("fixture", "Counter");
    let target = construct::checked_state_predicate_package(construct::package_predicate(
        node("target"),
        2,
        vec![node("binder-a"), node("binder-b")],
        Some(("invariant".to_owned(), 1)),
        Some("Counter".to_owned()),
    ));
    let claim = construct::checked_state_graph_claim(
        "possible_target".to_owned(),
        Some(construct::over_parameter("item".to_owned(), object.clone())),
        construct::state_graph_form_possible(target),
        construct::state_graph_claim(Capability::ValueValidity),
        None,
    );

    assert_eq!(claim.name(), "possible_target");
    assert_eq!(
        claim.over().map(|over| (over.name(), over.object())),
        Some(("item", &object))
    );
    assert_eq!(claim.claim().kind(), Capability::ValueValidity);
    assert!(claim.occurrence().is_none());
    let StateGraphFormView::Possible { target } = claim.form().view() else {
        panic!("the checked possible form is preserved");
    };
    let target = match target.view() {
        filament_checked::model::state_graph::CheckedStatePredicateView::Package(package) => {
            package
        }
        other => panic!("package predicate variant is preserved: {other:?}"),
    };
    assert_eq!(target.node(), &node("target"));
    assert_eq!(target.slots(), 2);
    assert_eq!(target.binders(), &[node("binder-a"), node("binder-b")]);
    assert_eq!(target.state_clause_owner(), Some(("invariant", 1)));
    assert_eq!(target.type_declaration_owner(), Some("Counter"));
}

#[trace("FR-400-AC-8", "FR-400-AC-69")]
#[test]
fn hyper_clause_construct_preserves_formula_identity_and_evaluator_order() {
    let parameter = construct::hyper_object_parameter(
        "left".to_owned(),
        "left".to_owned(),
        common::effective("fixture", "Counter"),
    );
    let quantifier = construct::checked_quantifier(
        QuantifierKind::Forall,
        "x".to_owned(),
        "left".to_owned(),
        vec![],
    );
    let formula = || {
        construct::checked_formula(
            vec![filament_checked::model::temporal::FormulaNode::Constant(
                true,
            )],
            filament_checked::model::temporal::FormulaNodeId::from_arena_index(0),
        )
    };
    let identity = || -> HyperIdentity {
        construct::hyper_identity(
            vec!["left".to_owned()],
            vec![parameter.clone()],
            vec![(QuantifierKind::Forall, "left".to_owned(), vec![])],
            vec![],
            vec![],
            vec![operation("advance")],
            vec![1, 3, 5],
        )
    };
    let claim = construct::temporal_claim(BTreeMap::new(), false, vec![], Default::default(), true);
    let clause: CheckedHyperClause = construct::checked_hyper_clause(
        "same_step".to_owned(),
        filament_checked::model::temporal::TemporalProfile::EventPositionFalseExtension,
        vec![quantifier],
        vec![parameter.clone()],
        vec![operation("advance")],
        formula(),
        Some(HyperForm::Universal),
        construct::copy_group(vec![vec!["left".to_owned(), "right".to_owned()]], vec![]),
        vec![],
        vec![],
        vec![],
        BTreeMap::new(),
        BTreeMap::from([(2, (node("package-atom"), 1))]),
        identity(),
        Some(node("hyper")),
        None,
        claim.clone(),
        Some(BTreeMap::from([(
            "m".to_owned(),
            std::sync::Arc::from("test/orders"),
        )])),
        construct::copy_group(vec![vec!["left".to_owned()]], vec![]),
    );

    assert_eq!(
        clause.fairness_preserving_copy_group(),
        &construct::copy_group(vec![vec!["left".to_owned()]], vec![])
    );
    assert_eq!(
        clause.package_subject_models().map(|models| &*models["m"]),
        Some("test/orders")
    );
    assert_eq!(clause.name(), "same_step");
    assert_eq!(
        clause.profile(),
        filament_checked::model::temporal::TemporalProfile::EventPositionFalseExtension
    );
    assert_eq!(clause.quantifiers().len(), 1);
    assert_eq!(clause.parameters(), std::slice::from_ref(&parameter));
    assert_eq!(clause.align_skip(), &[operation("advance")]);
    assert_eq!(clause.formula().nodes(), formula().nodes());
    assert_eq!(clause.form(), Some(HyperForm::Universal));
    assert_eq!(
        clause.copy_group().classes(),
        &[vec!["left".to_owned(), "right".to_owned()]]
    );
    assert!(clause.mu_universal().is_empty());
    assert!(clause.mu_existential().is_empty());
    assert!(clause.atom_slots().is_empty());
    assert_eq!(
        clause.package_atoms(),
        &BTreeMap::from([(2, (node("package-atom"), 1))])
    );
    let expected = identity();
    assert_eq!(clause.identity().aliases(), expected.aliases());
    assert_eq!(clause.identity().parameters(), expected.parameters());
    assert_eq!(clause.identity().prefix(), expected.prefix());
    assert_eq!(clause.identity().align_skip(), expected.align_skip());
    assert_eq!(clause.identity().body(), [1, 3, 5]);
    assert_eq!(clause.node(), Some(&node("hyper")));
    assert!(clause.occurrence().is_none());
    assert_eq!(clause.claim(), &claim);
}

#[test]
fn package_step_predicates_and_align_skip_build_read_and_affect_identity_equality() {
    let build = |skip: &str| {
        let op = || StepRead::Operation {
            trace: "left".to_owned(),
        };
        let predicate = construct::package_step_predicate(
            vec!["left".to_owned()],
            vec![op(), StepRead::Stutter],
            vec![op(), StepRead::Stutter],
            node("mu-condition"),
            2,
        );
        construct::hyper_identity_with_package_steps(
            vec!["left".to_owned()],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![1],
            vec![predicate],
            vec![],
            vec![node(skip)],
        )
    };
    let identity = build("advance");
    let steps = identity.package_steps();
    assert_eq!(steps.mu_universal().len(), 1);
    assert!(steps.mu_existential().is_empty());
    let predicate = &steps.mu_universal()[0];
    assert_eq!(predicate.variables(), ["left".to_owned()]);
    assert_eq!(predicate.reads().len(), 2);
    assert_eq!(predicate.slots().len(), 2);
    assert!(predicate
        .slots()
        .iter()
        .all(|s| predicate.reads().contains(s)));
    assert_eq!(predicate.condition(), (&node("mu-condition"), 2));
    assert_eq!(steps.align_skip(), [node("advance")]);
    let clause = construct::checked_hyper_clause(
        "pkg".to_owned(),
        TemporalProfile::EventPositionFalseExtension,
        vec![],
        vec![],
        vec![],
        construct::checked_formula(
            vec![FormulaNode::Constant(true)],
            FormulaNodeId::from_arena_index(0),
        ),
        Some(HyperForm::Universal),
        construct::copy_group(vec![], vec![]),
        vec![],
        vec![],
        vec![],
        BTreeMap::new(),
        BTreeMap::new(),
        build("advance"),
        None,
        None,
        construct::temporal_claim(BTreeMap::new(), false, vec![], Default::default(), true),
        None,
        construct::copy_group(Vec::new(), Vec::new()),
    );
    assert_eq!(clause.package_steps(), identity.package_steps());
    assert_eq!(clause.package_steps().align_skip(), [node("advance")]);
    assert_eq!(identity, build("advance"));
    assert_ne!(identity, build("other"));
    let plain = construct::hyper_identity(
        vec!["left".to_owned()],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![1],
    );
    assert_ne!(identity, plain);
    assert!(plain.package_steps().mu_universal().is_empty());
}

#[trace("FR-400-AC-8")]
#[test]
fn boxed_hyper_argument_and_fifo_ordering_preserve_payloads() {
    let argument = construct::argument_read(
        "left".to_owned(),
        operation("advance"),
        "amount".to_owned(),
        1,
        filament_exact::ValueType::Integer,
    );
    let read = StepRead::Argument(Box::new(argument));
    let StepRead::Argument(argument) = &read else {
        panic!("argument reads retain their variant");
    };
    assert_eq!(argument.trace(), "left");
    assert_eq!(argument.operation(), &operation("advance"));
    assert_eq!(argument.parameter(), "amount");
    assert_eq!(argument.index(), 1);
    assert_eq!(
        argument.parameter_type(),
        &filament_exact::ValueType::Integer
    );

    let (key_body, _) = boolean_body("fifo key");
    let fifo = construct::checked_fifo_ordering(
        "message".to_owned(),
        filament_exact::ValueType::Boolean,
        key_body,
        2,
    );
    let ordering = CheckedOrdering::Fifo(Box::new(fifo));
    let CheckedOrdering::Fifo(fifo) = &ordering else {
        panic!("FIFO ordering retains its variant");
    };
    assert_eq!(fifo.binder(), "message");
    assert_eq!(fifo.value_type(), &filament_exact::ValueType::Boolean);
    assert_eq!(fifo.slots(), 2);
    assert!(matches!(
        fifo.key().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
}

#[trace("FR-400-AC-8")]
#[test]
fn model_relation_construct_preserves_execution_aliases_and_identity() {
    let (body, _) = boolean_body("relation");
    let claim = construct::temporal_claim(BTreeMap::new(), false, vec![], Default::default(), true);
    let relation: CheckedModelRelation = construct::checked_model_relation(
        "invariant".to_owned(),
        vec![
            construct::relation_execution("left".to_owned(), operation("advance")),
            construct::relation_execution("right".to_owned(), operation("advance")),
        ],
        vec!["left".to_owned(), "right".to_owned()],
        body,
        vec![("x".to_owned(), filament_exact::ValueType::Integer)],
        BTreeMap::new(),
        claim.clone(),
        Some(node("relation")),
        None,
        Vec::new(),
    );

    assert_eq!(relation.name(), "invariant");
    assert_eq!(relation.executions().len(), 2);
    assert_eq!(relation.executions()[0].alias(), "left");
    assert_eq!(relation.executions()[0].operation(), &operation("advance"));
    assert_eq!(relation.executions()[1].alias(), "right");
    assert_eq!(relation.executions()[1].operation(), &operation("advance"));
    assert_eq!(relation.aliases(), &["left", "right"]);
    assert_eq!(
        relation.parameters(),
        &[("x".to_owned(), filament_exact::ValueType::Integer)]
    );
    assert_eq!(relation.claim(), &claim);
    assert_eq!(relation.identity(), Some(&node("relation")));
    assert!(relation.occurrence().is_none());
    assert!(matches!(
        relation.body().root().kind(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    ));
}

#[trace("FR-400-AC-8")]
#[test]
fn scope_projection_preserves_field_identity_and_slot_order() {
    let record = node("Record");
    let owner = common::effective("fixture", "Record");
    let first = filament_checked::node::RecordField::new(record.clone(), "first");
    let second = filament_checked::node::RecordField::new(record.clone(), "second");
    let declaration = filament_semantic_value::enumeration::EnumDeclaration::new(
        node("Status"),
        true,
        vec!["Ready".to_owned(), "Done".to_owned()],
        &common::bounds(),
        &common::storage(),
    )
    .expect("within bounds")
    .expect("fixture enum is admitted");
    let ready = declaration
        .member(
            "Ready",
            node("Status/Ready"),
            &common::bounds(),
            &common::storage(),
        )
        .expect("within bounds")
        .expect("member is declared");
    let done = declaration
        .member(
            "Done",
            node("Status/Done"),
            &common::bounds(),
            &common::storage(),
        )
        .expect("within bounds")
        .expect("member is declared");
    let enum_binding = construct::checked_enum_binding(
        "Status".to_owned(),
        node("Status"),
        true,
        vec![ready.clone(), done.clone()],
    );
    let variant_id = filament_exact::VariantId::construct(
        node("State"),
        "Ready".to_owned(),
        &common::bounds(),
        &common::storage(),
    )
    .expect("fixture variant has a nonempty case name");
    let variant_case =
        construct::checked_variant_case(owner.clone(), "Ready".to_owned(), variant_id.clone());
    let variant_type = construct::checked_variant_type(
        owner.clone(),
        "State".to_owned(),
        key("State"),
        node("State"),
        vec![variant_case],
    );
    let declaration_op = construct::operation_declaration(
        "advance",
        vec![("by".to_owned(), filament_exact::ValueType::Integer)],
        None,
        Default::default(),
    );
    let mut operations = construct::operation_table();
    construct::declare_operations(&mut operations, owner.clone(), vec![declaration_op]);
    let selected_owner = common::effective("fixture", "Base");
    let dispatch = filament_checked::model::dispatch::DispatchOperation {
        receiver_type: owner.clone(),
        member: "advance".to_owned(),
        parameters: vec![filament_exact::ValueType::Integer],
        required_arity: 1,
        result: filament_exact::ValueType::Boolean,
        selected_operation_owner: selected_owner.clone(),
        selected_operation: "advance".to_owned(),
        table: 2,
    };
    let scope: CheckedScopeView = construct::checked_scope_view(
        filament_semantic_value::declaration::TypeEnvironment::default(),
        vec![variant_type],
        vec![enum_binding],
        operations,
        BTreeMap::from([
            ((record.clone(), first.clone()), 0),
            ((record.clone(), second.clone()), 1),
        ]),
        true,
        filament_semantic_value::enumeration::EnumMemberIndex::default(),
        vec![dispatch],
        Vec::new(),
    );

    assert_eq!(scope.record_slot(&record, &first), Some(0));
    assert_eq!(scope.record_slot(&record, &second), Some(1));
    assert_eq!(scope.record_slot(&node("Other"), &first), None);
    assert!(scope.has_ieee_profile());
    assert_eq!(scope.enums()[0].name(), "Status");
    assert_eq!(scope.enums()[0].declaration(), &node("Status"));
    assert!(scope.enums()[0].ordered());
    assert_eq!(scope.enums()[0].members(), &[ready, done]);
    assert_eq!(scope.variant_types()[0].key(), &owner);
    assert_eq!(scope.variant_types()[0].name(), "State");
    assert_eq!(scope.variant_types()[0].declaration(), &key("State"));
    assert_eq!(scope.variant_types()[0].node(), &node("State"));
    assert_eq!(scope.variant_types()[0].cases()[0].name(), "Ready");
    assert_eq!(scope.variant_types()[0].cases()[0].variant(), &variant_id);
    assert_eq!(
        scope.operations().declared_by(owner.clone())[0].name(),
        "advance"
    );
    assert_eq!(scope.dispatch_operations()[0].receiver_type, owner);
    assert_eq!(
        scope.dispatch_operations()[0].selected_operation_owner,
        selected_owner
    );
    assert_eq!(scope.dispatch_operations()[0].table, 2);
}

#[trace("FR-400-AC-8")]
#[test]
fn timed_model_projection_preserves_nested_clock_semantics_and_order() {
    use filament_checked::model::timed::{CheckedClockField, CheckedClockWritten as Written};

    let owner = common::effective("fixture", "Timer");
    let first_id = filament_checked::model::timed::ClockId::from_index(0);
    let second_id = filament_checked::model::timed::ClockId::from_index(1);
    let shape = construct::clock_collection_shape(true, false, 0, Some(3), false);
    let first_clock: CheckedClockField = construct::checked_clock_field(
        owner.clone(),
        key("direct"),
        vec![ClockPlaceStep::Field("direct".to_owned())],
        "direct".to_owned(),
        true,
    );
    let second_clock: CheckedClockField = construct::checked_clock_field(
        owner.clone(),
        key("items"),
        vec![
            ClockPlaceStep::Field("items".to_owned()),
            ClockPlaceStep::Slot(shape),
        ],
        "items.[slot]".to_owned(),
        false,
    );
    let binding = construct::clock_element_binding(
        "item".to_owned(),
        vec!["items".to_owned()],
        ClockSlotRef::Family,
    );
    let constraint = || {
        construct::checked_clock_constraint(
            second_id,
            vec![ClockPlaceStep::Field("peer".to_owned())],
            vec![ClockSlotRef::Family],
            Some(binding.clone()),
            ClockOp::LessOrEqual,
            rational(8),
            Some(2),
        )
    };
    let predicate = construct::checked_timed_predicate(
        vec![
            ("self".to_owned(), filament_exact::ValueType::Boolean),
            ("item".to_owned(), filament_exact::ValueType::Integer),
        ],
        Some(
            construct::checked_body(
                construct::body_identity(),
                vec![construct::node(
                    NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
                    filament_exact::ValueType::Boolean,
                    ExpressionLocation::root(ExpressionOwner::Expression),
                )],
            )
            .unwrap(),
        ),
        Some(construct::package_predicate(
            node("package-predicate"),
            2,
            vec![node("self"), node("item")],
            Some(("before".to_owned(), 3)),
            None,
        )),
        true,
        2,
    );
    let family_part = construct::checked_clock_guard_part(
        Some(construct::checked_timed_predicate(
            vec![],
            None,
            None,
            false,
            0,
        )),
        vec![],
        vec![],
        vec![],
        vec![binding.clone()],
        false,
        vec![constraint()],
        vec![],
    );
    let family = construct::checked_clock_family(vec!["items".to_owned()], true, vec![family_part]);
    let part = construct::checked_clock_guard_part(
        Some(predicate),
        vec![(first_id, true)],
        vec![(second_id, binding.clone(), false)],
        vec![binding.clone()],
        vec![binding.clone()],
        true,
        vec![constraint()],
        vec![family],
    );
    let operation = || {
        construct::clause_operation(
            owner.clone(),
            construct::operation_declaration("advance", vec![], None, Default::default()),
        )
    };
    let guard = construct::checked_clock_guard("before".to_owned(), operation(), vec![part]);
    let selection = construct::checked_clock_selection(
        vec!["items".to_owned()],
        "item".to_owned(),
        "item".to_owned(),
        Some(construct::checked_timed_predicate(
            vec![],
            None,
            None,
            true,
            1,
        )),
        true,
    );
    let reset = construct::checked_clock_reset(
        second_id,
        rational(0),
        Some(selection),
        Some(2),
        vec![1, 2],
    );
    let written = || Written::Map {
        source: Box::new(Written::Field {
            field: "items".to_owned(),
            pre: true,
        }),
        body: Box::new(Written::Fresh(vec![(first_id, rational(4))])),
    };
    let write = construct::checked_clock_collection_write("items".to_owned(), written());
    let resets = construct::checked_clock_resets(
        "after".to_owned(),
        operation(),
        vec![reset],
        vec![write],
        vec![first_id],
        vec![(second_id, true)],
    );
    let alternative = construct::checked_clock_alternative(
        vec![(first_id, false)],
        construct::checked_timed_predicate(vec![], None, None, false, 0),
    );
    let invariant = construct::checked_time_invariant(
        "deadline".to_owned(),
        owner.clone(),
        vec![alternative],
        vec![constraint()],
        vec![binding],
        true,
    );
    let timed: CheckedTimedModel = construct::checked_timed_model(
        "Timer".to_owned(),
        node("model"),
        vec![first_clock, second_clock],
        vec![construct::checked_clock_parameter_range(
            operation(),
            2,
            vec![second_id],
            vec![first_id],
        )],
        vec![(owner.clone(), Some(3))],
        vec![guard],
        vec![resets],
        vec![invariant],
        vec![
            CheckedUrgency::When {
                name: "hot".to_owned(),
                context: owner.clone(),
                alternatives: vec![construct::checked_clock_alternative(
                    vec![],
                    construct::checked_timed_predicate(vec![], None, None, true, 1),
                )],
            },
            CheckedUrgency::Operation {
                name: "busy".to_owned(),
                operation: key("advance"),
                operation_name: "advance".to_owned(),
            },
        ],
        vec![node("place-0"), node("place-1")],
    );
    let source = construct::checked_time_source_ref(
        "Timer".to_owned(),
        node("model"),
        TimeSourceKind::Dense,
        None,
        None,
        "s".to_owned(),
        node("unit"),
        node("time"),
    );

    assert_eq!(timed.model(), "Timer");
    assert_eq!(timed.model_node(), &node("model"));
    assert!(timed.is_timed_by(&source));
    assert!(!timed.is_timed_by(&construct::checked_time_source_ref(
        "Other".to_owned(),
        node("model"),
        TimeSourceKind::Dense,
        None,
        None,
        "s".to_owned(),
        node("unit"),
        node("time")
    )));
    assert_eq!(
        timed
            .clock_fields()
            .map(|(id, field)| (id.index(), field.name()))
            .collect::<Vec<_>>(),
        vec![(0, "direct"), (1, "items.[slot]")]
    );
    assert_eq!(timed.clock(first_id).unwrap().bound(), Some(1));
    assert_eq!(timed.clock(second_id).unwrap().bound(), Some(3));
    assert_eq!(
        timed
            .clock(second_id)
            .unwrap()
            .slots()
            .copied()
            .collect::<Vec<_>>(),
        vec![shape]
    );
    assert!(timed.clock(first_id).unwrap().presence_bit());
    assert_eq!(timed.dimension(&owner), Some(3));
    assert_eq!(timed.clock_parameters()[0].position(), 2);
    assert_eq!(timed.clock_parameters()[0].range(), &[second_id]);
    assert_eq!(timed.clock_parameters()[0].receiver_only(), &[first_id]);
    let guard = &timed.guards()[0];
    assert_eq!(guard.clause(), "before");
    let part = &guard.parts()[0];
    assert_eq!(part.data().unwrap().parameters()[1].0, "item");
    assert!(part.data().unwrap().reads_self());
    assert_eq!(part.data().unwrap().slots(), 2);
    assert_eq!(
        part.data().unwrap().package_expression().unwrap().node(),
        &node("package-predicate")
    );
    assert_eq!(
        part.data().unwrap().package_expression().unwrap().binders(),
        &[node("self"), node("item")]
    );
    assert_eq!(part.presences(), &[(first_id, true)]);
    assert_eq!(part.element_presences()[0].0, second_id);
    assert_eq!(part.elements()[0].name(), "item");
    assert_eq!(part.binders()[0].slot(), ClockSlotRef::Family);
    assert!(part.empty_collection_branch());
    assert_eq!(part.clocks()[0].parameter(), Some(2));
    assert_eq!(part.clocks()[0].op(), ClockOp::LessOrEqual);
    assert_eq!(part.clocks()[0].bound(), &rational(8));
    assert_eq!(
        part.clocks()[0].via(),
        &[ClockPlaceStep::Field("peer".to_owned())]
    );
    assert_eq!(part.families()[0].path(), &["items".to_owned()]);
    assert!(part.families()[0].each());
    assert_eq!(part.families()[0].parts()[0].clocks().len(), 1);
    let resets = &timed.resets()[0];
    assert_eq!(resets.clause(), "after");
    assert_eq!(resets.resets()[0].slots(), &[1, 2]);
    assert_eq!(resets.resets()[0].selection().unwrap().binder(), "item");
    assert!(resets.resets()[0].selection().unwrap().presence_condition());
    assert_eq!(
        format!("{:?}", resets.writes()[0].written()),
        format!("{:?}", written())
    );
    assert_eq!(resets.drops(), &[first_id]);
    assert_eq!(resets.requires(), &[(second_id, true)]);
    assert_eq!(timed.invariants()[0].name(), "deadline");
    assert_eq!(timed.invariants()[0].context(), &owner);
    assert_eq!(
        timed.invariants()[0].alternatives()[0].presences(),
        &[(first_id, false)]
    );
    assert!(timed.invariants()[0].from_bound());
    assert!(matches!(timed.urgency()[0], CheckedUrgency::When { .. }));
    assert!(matches!(
        timed.urgency()[1],
        CheckedUrgency::Operation { .. }
    ));
    assert_eq!(timed.place_nodes(), &[node("place-0"), node("place-1")]);
}
