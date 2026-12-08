// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400's evaluator-facing checked state clause record.
#![cfg(feature = "construct")]

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::domain_package::OperationEffect;
use filament_checked::model::observation::{Observation, Observations};
use filament_checked::model::operation::ClauseOperation;
use filament_checked::model::state_clause::CheckedStateClause;
use filament_checked::node::{AuthoredBound, CheckedLiteral, NodeKind};
use filament_exact::{
    EffectiveId, NodeKey, Origin, OriginalDeclarationKey, PathSegment, Role, Value, ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::temporal::StateClauseKind;
use ix_trace_rs::trace;

fn node_key(name: &str) -> NodeKey {
    NodeKey::new("fixture", vec![PathSegment::Text(name.to_owned())], 0)
        .expect("fixture node identity")
}

#[trace("FR-400-AC-8")]
#[test]
fn checked_state_clause_preserves_evaluator_data_without_source_spans() {
    let context = EffectiveId::new(None, OriginalDeclarationKey::new("fixture", "counter"));
    let operation_declaration = construct::operation_declaration(
        "increment",
        vec![("delta".to_owned(), ValueType::Integer)],
        Some(ValueType::Integer),
        OperationEffect::default(),
    );
    let operation: ClauseOperation =
        construct::clause_operation(context.clone(), operation_declaration);
    let owner = ExpressionOwner::StateClause {
        clause: "post_increment".to_owned(),
        index: 0,
    };
    let body_location = ExpressionLocation::root(owner);
    let body = construct::checked_body(
        construct::body_identity(),
        vec![construct::node(
            NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
            ValueType::Boolean,
            body_location.clone(),
        )],
    )
    .expect("checked state clause has a body root");
    let observations: Observations =
        construct::observations(vec![(body_location.clone(), Observation::Post)]);
    let identity = node_key("post_increment");
    let claim = Origin::new(Role::new("claim"), 0);
    let parameters = vec![
        ("self".to_owned(), ValueType::Reference(context.clone())),
        ("result".to_owned(), ValueType::Integer),
        ("delta".to_owned(), ValueType::Integer),
    ];
    let bounds = vec![AuthoredBound {
        maximum: 9,
        label: "small_counter".to_owned(),
        population: DeclarationKey {
            package: "fixture".to_owned(),
            node: "SmallCounter".to_owned(),
        },
    }];

    let clause: CheckedStateClause = construct::checked_state_clause(
        "post_increment".to_owned(),
        StateClauseKind::Postcondition,
        context.clone(),
        Some(operation),
        parameters.clone(),
        body,
        3,
        observations,
        identity.clone(),
        claim.clone(),
        true,
        bounds.clone(),
    );

    assert_eq!(clause.name(), "post_increment");
    assert_eq!(clause.kind(), StateClauseKind::Postcondition);
    assert_eq!(clause.observation(), Observation::Post);
    assert!(!clause.is_invariant());
    assert_eq!(clause.context(), &context);
    assert_eq!(
        clause.operation().unwrap().declaration().name(),
        "increment"
    );
    assert_eq!(clause.parameters(), parameters);
    assert_eq!(clause.body().len(), 1);
    assert_eq!(clause.body().root().value_type(), &ValueType::Boolean);
    assert_eq!(
        clause.reads().collect::<Vec<_>>(),
        [(&body_location, Observation::Post)]
    );
    assert_eq!(clause.identity(), &identity);
    assert_eq!(clause.claim(), &claim);
    assert!(clause.binds_result());
    assert_eq!(clause.population_bounds(), bounds);
}

#[trace("FR-104-AC-1", "FR-146-AC-3")]
#[test]
fn checked_state_clause_kind_selects_its_observation_and_invariant_role() {
    let context = EffectiveId::new(None, OriginalDeclarationKey::new("fixture", "counter"));
    for (index, (kind, observation, invariant)) in [
        (StateClauseKind::Invariant, Observation::Current, true),
        (StateClauseKind::Constraint, Observation::Current, false),
        (StateClauseKind::Precondition, Observation::Pre, false),
        (StateClauseKind::Postcondition, Observation::Post, false),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("clause_{index}");
        let location = ExpressionLocation::root(ExpressionOwner::StateClause {
            clause: name.clone(),
            index,
        });
        let body = construct::checked_body(
            construct::body_identity(),
            vec![construct::node(
                NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
                ValueType::Boolean,
                location,
            )],
        )
        .expect("checked body has a root");
        let clause: CheckedStateClause = construct::checked_state_clause(
            name.clone(),
            kind,
            context.clone(),
            None,
            vec![("self".to_owned(), ValueType::Reference(context.clone()))],
            body,
            1,
            construct::observations(Vec::new()),
            node_key(&name),
            Origin::new(Role::new("claim"), index as u64),
            false,
            Vec::new(),
        );

        assert_eq!(clause.observation(), observation);
        assert_eq!(clause.is_invariant(), invariant);
    }
}
