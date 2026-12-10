// SPDX-License-Identifier: AGPL-3.0-or-later
//! Debug text of the records that write their node keys into the shared node
//! table (FR-400, "What a moved record offers").
#![cfg(all(feature = "construct", feature = "std", feature = "test-support"))]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::protocol::{
    CheckedActivation, CheckedAttempt, CheckedJoinPolicy, CheckedOperationNodes,
    CheckedProtocolBinderKey, CheckedScheduling, CheckedTerminalMember, ProtocolNodeId,
};
use filament_checked::model::temporal::{
    Activation, CaptureSite, CheckedTemporalClause, FormulaNode, FormulaNodeId, TemporalProfile,
    TimeSourceKind,
};
use filament_checked::model::type_invariant::TypeSlot;
use filament_checked::model::type_node::CompositeForm;
use filament_checked::node::CheckedLiteral;
use filament_checked::{CheckedBody, NodeKind};
use filament_exact::{
    EffectiveId, NodeKey, Origin, OriginalDeclarationKey, PathSegment, Role, Value, ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::node_table::{scoped, DebugWith};
use filament_semantic_value::provenance::OccurrenceKey;
use filament_semantic_value::temporal::StateClauseKind;
use ix_trace_rs::trace;

struct Shared<'a>(&'a dyn DebugWith);

impl fmt::Debug for Shared<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        scoped(f, self.0)
    }
}

/// The one key every record under test holds.
fn key() -> NodeKey {
    NodeKey::new("pkg", vec![PathSegment::Text("k".into())], 1).expect("a node key")
}

#[trace("FR-400-AC-57")]
#[test]
fn a_binder_key_writes_its_exact_debug_text() {
    let binder = construct::checked_protocol_binder_key("x".to_owned(), 0, None, key(), key());
    assert_eq!(
        format!("{:?}", Shared(&binder)),
        r#"WithNodes { value: CheckedProtocolBinderKey { name: "x", level: 0, introducing: None, node: #0, semantic_type: #0 }, nodes: {#0: pkg:["k",]:1} }"#
    );
    assert_eq!(
        format!("{binder:?}"),
        r#"CheckedProtocolBinderKey { name: "x", level: 0, introducing: None, node: NodeKey(pkg:["k",]:1), semantic_type: NodeKey(pkg:["k",]:1) }"#
    );
}

/// The pair of `record` with itself writes each of `fields`, in order, as the
/// one table position and no key in full.
fn assert_shared<T: DebugWith>(record: &T, fields: &[&str]) {
    let text = format!("{:?}", Shared(&(record, record)));
    let (value, nodes) = text.rsplit_once(", nodes: ").expect("a node table");
    assert!(!value.contains("NodeKey("), "{value}");
    assert_eq!(nodes, r#"{#0: pkg:["k",]:1} }"#, "{text}");
    let mut rest = value;
    for field in fields {
        let at = rest
            .find(field)
            .unwrap_or_else(|| panic!("`{field}` out of order or absent in {value}"));
        rest = &rest[at + field.len()..];
    }
}

fn declaration() -> DeclarationKey {
    DeclarationKey {
        package: "test/orders".to_owned(),
        node: "Order".to_owned(),
    }
}

fn effective() -> EffectiveId {
    EffectiveId::new(None, OriginalDeclarationKey::new("test/orders", "Order"))
}

fn origin() -> Origin {
    Origin::new(Role::new("claim"), 0)
}

fn body() -> CheckedBody {
    CheckedBody::from_nodes(vec![(
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
        ValueType::Boolean,
    )])
}

fn binder() -> CheckedProtocolBinderKey {
    construct::checked_protocol_binder_key("x".to_owned(), 0, None, key(), key())
}

fn attempt() -> CheckedAttempt {
    construct::checked_attempt(
        0,
        construct::clause_operation(
            effective(),
            construct::operation_declaration("advance", vec![], None, Default::default()),
        ),
        effective(),
        key(),
        key(),
        vec![key()],
    )
}

fn operation_nodes() -> CheckedOperationNodes {
    construct::checked_operation_nodes(key(), key())
}

fn temporal_clause() -> CheckedTemporalClause {
    construct::checked_temporal_clause(
        "c".to_owned(),
        TemporalProfile::InfiniteTrace,
        ("item".to_owned(), ValueType::Integer),
        "clock".to_owned(),
        key(),
        None,
        construct::checked_formula(
            vec![FormulaNode::Constant(true)],
            FormulaNodeId::from_arena_index(0),
        ),
        Activation::Origin,
        None,
        vec![],
        vec![],
        vec![],
        construct::temporal_claim(BTreeMap::new(), true, vec![], Default::default(), true),
        CaptureSite::Never,
        BTreeMap::new(),
        None,
        false,
    )
}

#[trace("FR-400-AC-61")]
#[test]
fn every_table_record_writes_its_keys_as_one_position() {
    assert_shared(&attempt(), &["anchor: #0", "frame: #0", "contracts: [#0]"]);

    let function = || {
        construct::checked_function(
            key(),
            "f".to_owned(),
            vec![],
            ValueType::Boolean,
            body(),
            0,
            construct::formed_units(vec![]),
            true,
            false,
        )
    };
    assert_shared(&function(), &["identity: #0"]);
    assert_shared(
        &construct::checked_functions(vec![function(), function()]),
        &["identity: #0", "identity: #0"],
    );

    let policy = CheckedJoinPolicy::Predicate { function: key() };
    assert_shared(&policy, &["function: #0"]);
    assert_shared(
        &construct::checked_parallel(ProtocolNodeId::new(0), policy, vec![], None),
        &["policy: Predicate { function: #0 }"],
    );

    assert_shared(
        &construct::checked_model_relation(
            "relation".to_owned(),
            vec![],
            vec![],
            body(),
            vec![],
            BTreeMap::new(),
            construct::temporal_claim(BTreeMap::new(), false, vec![], Default::default(), true),
            Some(key()),
            None,
            Vec::new(),
        ),
        &["identity: Some(#0)"],
    );
    assert_shared(
        &construct::checked_operation_frame(
            construct::clause_operation(
                effective(),
                construct::operation_declaration("advance", vec![], None, Default::default()),
            ),
            key(),
            key(),
            origin(),
        ),
        &["anchor: #0", "frame: #0"],
    );
    assert_shared(&operation_nodes(), &["anchor: #0", "frame: #0"]);
    assert_shared(&binder(), &["node: #0", "semantic_type: #0"]);

    let location = ExpressionLocation::root(ExpressionOwner::Expression);
    assert_shared(
        &construct::checked_protocol_node_keys(
            Some(key()),
            BTreeMap::from([(ProtocolNodeId::new(3), key())]),
            BTreeMap::from([("orders".to_owned(), key())]),
            BTreeMap::from([("clerk".to_owned(), key())]),
            BTreeMap::from([(2, key())]),
            Some(key()),
            vec![binder()],
            vec![construct::checked_protocol_expression_bindings(
                location,
                vec![binder()],
            )],
        ),
        &[
            "clause: Some(#0)",
            "nodes: [(",
            ", #0)]",
            "channels: [(\"orders\", #0)]",
            "roles: [(\"clerk\", #0)]",
            "compensations: [(2, #0)]",
            "terminal: Some(#0)",
            "binders: [CheckedProtocolBinderKey",
            "node: #0",
            "expressions: [CheckedProtocolExpressionBindings",
            "semantic_type: #0",
        ],
    );

    let protocol = construct::checked_protocol(
        "protocol".to_owned(),
        vec![],
        vec![attempt()],
        vec![],
        vec![],
        construct::checked_control_tree(vec![]),
        vec![],
        vec![],
        vec![],
        vec![],
        construct::checked_memory(vec![], vec![], vec![]),
        CheckedTerminalMember::Any,
        CheckedScheduling::Adversarial,
        construct::checked_obligations(
            CheckedActivation::OnEach {
                binder: "item".to_owned(),
                record_type: Box::new(ValueType::Integer),
                guard: None,
                guard_slot_names: vec![],
            },
            vec![],
            vec![],
        ),
        construct::checked_slots(
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            construct::checked_slot_scopes(vec![], vec![], BTreeMap::new(), BTreeSet::new()),
        ),
        vec![operation_nodes()],
        vec![],
        vec![],
        None,
        vec![],
        vec![],
        Some(key()),
    );
    assert_shared(
        &protocol,
        &[
            "attempts: [CheckedAttempt",
            "anchor: #0",
            "compensation_operations: [CheckedOperationNodes { anchor: #0",
            "node: Some(#0)",
        ],
    );

    let population =
        || construct::checked_refinement_population(declaration(), key(), declaration());
    assert_shared(&population(), &["order_key: #0"]);
    assert_shared(
        &construct::checked_refinement(
            "r".to_owned(),
            "A".to_owned(),
            "C".to_owned(),
            vec![population()],
            vec![],
            vec![],
            vec![],
            None,
            Some(key()),
            Some(key()),
            Some(key()),
            Some(key()),
            false,
            None,
            vec![],
        ),
        &[
            "populations: [CheckedPopulationRow",
            "order_key: #0",
            "concrete_protocol: Some(#0)",
            "abstract_protocol: Some(#0)",
            "abstract_subject: Some(#0)",
            "concrete_subject: Some(#0)",
        ],
    );

    assert_shared(
        &construct::checked_state_clause(
            "clause".to_owned(),
            StateClauseKind::Postcondition,
            effective(),
            None,
            vec![],
            body(),
            0,
            construct::observations(vec![]),
            key(),
            origin(),
            false,
            vec![],
        ),
        &["identity: #0"],
    );
    assert_shared(&temporal_clause(), &["clock_binding: #0"]);
    assert_shared(
        &construct::checked_temporal_clause_node(
            temporal_clause(),
            key(),
            origin(),
            key(),
            vec![],
            BTreeMap::new(),
            BTreeMap::new(),
            None,
            vec![],
        ),
        &["clock_binding: #0", "identity: #0", "over: #0"],
    );
    assert_shared(
        &construct::checked_type_node_composite(key(), key(), CompositeForm::Record),
        &["node: #0", "declaration: #0"],
    );
    assert_shared(&TypeSlot::Composite(key()), &["Composite(#0)"]);
    assert_shared(
        &construct::checked_type_invariant(
            declaration(),
            declaration(),
            vec![TypeSlot::Composite(key())],
            vec![],
            body(),
            0,
        ),
        &["applies_to: [Composite(#0)]"],
    );

    let task_set =
        || construct::checked_task_set("tasks".to_owned(), None, Some(key()), Some(key()), vec![]);
    assert_shared(
        &task_set(),
        &["unit_node: Some(#0)", "dimension_node: Some(#0)"],
    );
    assert_shared(
        &construct::checked_task_sets(vec![task_set()], vec![], vec![], vec![]),
        &["task_sets: [CheckedTaskSet", "unit_node: Some(#0)"],
    );
    assert_shared(
        &construct::checked_time_source_ref(
            "M".to_owned(),
            key(),
            TimeSourceKind::Dense,
            None,
            None,
            "s".to_owned(),
            key(),
            key(),
        ),
        &["model_node: #0"],
    );
    assert_shared(
        &construct::checked_timed_model(
            "M".to_owned(),
            key(),
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![key()],
        ),
        &["model_node: #0", "place_nodes: [#0]"],
    );
    assert_shared(
        &construct::checked_variant_type(effective(), "V".to_owned(), declaration(), key(), vec![]),
        &["node: #0"],
    );
    assert_shared(
        &construct::occurrence_map(vec![(OccurrenceKey::new(key(), origin()), 7_u8)]),
        &["(#0, "],
    );
}
