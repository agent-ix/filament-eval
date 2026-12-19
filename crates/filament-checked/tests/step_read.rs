// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-828 source-side typed step-identity read term: construction and the
//! accessors a consumer uses to derive a clause's step read sets.
#![cfg(feature = "construct")]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use filament_checked::construct;
use filament_checked::model::temporal::{
    Activation, CaptureSite, CheckedAggregateConditions, CheckedTemporalClauseNode, FormulaNode,
    FormulaNodeId, TemporalProfile,
};
use filament_checked::node::{
    CheckedBody, StepIdentityField, StepIdentityMember, StepIdentityRead,
};
use filament_checked::NodeKind;
use filament_exact::{NodeKey, ValueType};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

fn key(name: &str) -> NodeKey {
    common::node_key("fixture", name, 0)
}

fn location() -> ExpressionLocation {
    ExpressionLocation::root(ExpressionOwner::Expression)
}

fn read(field: StepIdentityField, protocol: usize, node: usize) -> StepIdentityRead {
    StepIdentityRead {
        field,
        protocol,
        node: filament_checked::model::protocol::ProtocolNodeId::new(node),
    }
}

/// A body whose single node is the given step read, typed `Option<Integer>`.
fn read_body(step: StepIdentityRead) -> CheckedBody {
    let kind = construct::step_read(step.field, step.protocol, step.node);
    construct::checked_body(
        construct::body_identity(),
        vec![construct::node(
            kind,
            ValueType::option(ValueType::Integer, &common::bounds(), &common::storage()).unwrap(),
            location(),
        )],
    )
    .unwrap()
}

fn literal_body() -> CheckedBody {
    construct::checked_body(
        construct::body_identity(),
        vec![construct::node(
            NodeKind::Literal(filament_checked::node::CheckedLiteral(
                filament_exact::Value::Boolean(true),
            )),
            ValueType::Boolean,
            location(),
        )],
    )
    .unwrap()
}

fn clause_node(
    conditions: BTreeMap<usize, (CheckedBody, usize)>,
    guard: Option<(CheckedBody, usize)>,
    captures: Vec<(CheckedBody, usize)>,
) -> CheckedTemporalClauseNode {
    clause_node_with_aggregates(conditions, BTreeMap::new(), guard, captures)
}

fn clause_node_with_aggregates(
    conditions: BTreeMap<usize, (CheckedBody, usize)>,
    aggregates: BTreeMap<usize, CheckedAggregateConditions>,
    guard: Option<(CheckedBody, usize)>,
    captures: Vec<(CheckedBody, usize)>,
) -> CheckedTemporalClauseNode {
    let formula = construct::checked_formula(
        vec![FormulaNode::Constant(true)],
        FormulaNodeId::from_arena_index(0),
    );
    let claim = construct::temporal_claim(BTreeMap::new(), true, vec![], Default::default(), true);
    let clause = construct::checked_temporal_clause(
        "c".to_owned(),
        TemporalProfile::InfiniteTrace,
        ("item".to_owned(), ValueType::Integer),
        "clock".to_owned(),
        key("clock-binding"),
        None,
        formula,
        Activation::Each { guarded: true },
        None,
        vec![],
        vec![],
        vec![],
        claim,
        CaptureSite::Activations,
        BTreeMap::new(),
        None,
        false,
        &common::bounds(),
        &common::storage(),
    )
    .unwrap();
    construct::checked_temporal_clause_node(
        clause,
        key("clause"),
        common::origin("claim", 0),
        key("over"),
        vec![],
        conditions,
        aggregates,
        guard,
        captures,
    )
}

#[trace("FR-205-AC-17")]
#[test]
fn a_step_read_node_keeps_its_field_protocol_and_target() {
    let step = read(StepIdentityField::Effect, 3, 5);
    let body = read_body(step);
    match body.root().kind() {
        NodeKind::StepRead {
            field,
            protocol,
            node,
        } => {
            assert_eq!(*field, StepIdentityField::Effect);
            assert_eq!(*protocol, 3);
            assert_eq!(
                *node,
                filament_checked::model::protocol::ProtocolNodeId::new(5)
            );
        }
        other => panic!("not a step read: {other:?}"),
    }
    assert!(body.root().children().is_empty());
    assert_eq!(body.step_reads(), BTreeSet::from([step]));
}

#[trace("FR-205-AC-17")]
#[test]
fn a_clause_enumerates_the_effect_target_its_holds_guard_and_capture_read() {
    let held = read(StepIdentityField::Effect, 0, 4);
    let guarded = read(StepIdentityField::Delivery, 0, 2);
    let captured = read(StepIdentityField::Message, 1, 7);
    let clause = clause_node(
        BTreeMap::from([(0, (read_body(held), 0)), (1, (literal_body(), 0))]),
        Some((read_body(guarded), 0)),
        vec![(read_body(captured), 0)],
    );

    assert_eq!(
        clause.step_reads(),
        BTreeSet::from([held, guarded, captured])
    );
    let effects: Vec<_> = clause
        .step_reads()
        .into_iter()
        .filter(|step| step.field == StepIdentityField::Effect)
        .collect();
    assert_eq!(effects, vec![held]);
}

#[trace("FR-205-AC-17")]
#[test]
fn a_clause_without_step_reads_yields_none() {
    let clause = clause_node(
        BTreeMap::from([(0, (literal_body(), 0))]),
        Some((literal_body(), 0)),
        vec![(literal_body(), 0)],
    );
    assert!(clause.step_reads().is_empty());
    assert!(clause_node(BTreeMap::new(), None, vec![])
        .step_reads()
        .is_empty());
}

#[trace("FR-205-AC-17")]
#[test]
fn reads_differing_in_field_or_target_are_distinct() {
    let one = read(StepIdentityField::Delivery, 0, 2);
    let other_field = read(StepIdentityField::Message, 0, 2);
    let other_node = read(StepIdentityField::Delivery, 0, 3);
    let clause = clause_node(
        BTreeMap::from([
            (0, (read_body(one), 0)),
            (1, (read_body(one), 0)),
            (2, (read_body(other_field), 0)),
            (3, (read_body(other_node), 0)),
        ]),
        None,
        vec![],
    );
    assert_eq!(
        clause.step_reads(),
        BTreeSet::from([one, other_field, other_node])
    );
}

#[trace("FR-205-AC-17")]
#[test]
fn a_clause_enumerates_the_read_in_each_aggregate_body() {
    let value = read(StepIdentityField::Effect, 0, 1);
    let filter = read(StepIdentityField::Effect, 0, 2);
    let predicate = read(StepIdentityField::Delivery, 0, 3);
    let threshold = read(StepIdentityField::Message, 0, 4);
    let all = construct::checked_aggregate_conditions(
        Some((read_body(value), 0)),
        Some((read_body(filter), 0)),
        Some((read_body(predicate), 0)),
        (read_body(threshold), 0),
    );
    let clause =
        clause_node_with_aggregates(BTreeMap::new(), BTreeMap::from([(0, all)]), None, vec![]);
    assert_eq!(
        clause.step_reads(),
        BTreeSet::from([value, filter, predicate, threshold])
    );

    let only_threshold =
        construct::checked_aggregate_conditions(None, None, None, (read_body(threshold), 0));
    let clause = clause_node_with_aggregates(
        BTreeMap::new(),
        BTreeMap::from([(0, only_threshold)]),
        None,
        vec![],
    );
    assert_eq!(clause.step_reads(), BTreeSet::from([threshold]));
}

/// `d.index` and `d.message` over a delivery read: the projection holds its
/// operand as its one child and its member, and holds no step read itself.
#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn a_step_identity_projection_keeps_its_operand_and_member() {
    for member in [StepIdentityMember::Index, StepIdentityMember::Message] {
        let operand = construct::node_id(0);
        let body = construct::checked_body(
            construct::body_identity(),
            vec![
                construct::node(
                    construct::step_read(
                        StepIdentityField::Delivery,
                        0,
                        filament_checked::model::protocol::ProtocolNodeId::new(1),
                    ),
                    ValueType::Boolean,
                    location(),
                ),
                construct::node(
                    construct::step_identity_project(operand, member),
                    ValueType::Integer,
                    location(),
                ),
            ],
        )
        .unwrap();
        match body.root().kind() {
            NodeKind::StepIdentityProject {
                operand: child,
                member: kept,
            } => {
                assert_eq!(*child, operand);
                assert_eq!(*kept, member);
            }
            other => panic!("not a projection: {other:?}"),
        }
        assert_eq!(body.root().children().len(), 1);
        assert_eq!(
            body.step_reads(),
            BTreeSet::from([read(StepIdentityField::Delivery, 0, 1)])
        );
    }
}
