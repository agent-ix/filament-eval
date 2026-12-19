// SPDX-License-Identifier: AGPL-3.0-or-later
//! Body identity and arena traversal of `CheckedBody` (FR-400).
#![cfg(all(feature = "construct", feature = "test-support"))]

use std::collections::BTreeMap;

use filament_checked::node::{CheckedBody, NodeId};
use filament_checked::{construct, BodyIdentity, BodyLookupKey, NodeKind};
use filament_exact::ValueType;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

fn location(owner: ExpressionOwner) -> ExpressionLocation {
    ExpressionLocation::root(owner)
}

fn negation(identity: BodyIdentity, owner: ExpressionOwner) -> CheckedBody {
    let nodes = vec![
        construct::node(
            NodeKind::Local(0),
            ValueType::Integer,
            location(owner.clone()),
        ),
        construct::node(
            NodeKind::Negate(construct::node_id(0)),
            ValueType::Integer,
            location(owner),
        ),
    ];
    construct::checked_body(identity, nodes).expect("the arena has a root")
}

#[trace("FR-400-AC-24")]
#[test]
fn a_body_keeps_the_identity_token_it_was_built_with() {
    // A body has no copy operation; the token it carries is the one it was
    // built with, and a second body built with the token shares it.
    let identity = construct::body_identity();
    let body = negation(identity.clone(), ExpressionOwner::Expression);
    let sibling = negation(identity.clone(), ExpressionOwner::Expression);
    assert!(body.identity().ptr_eq(&identity));
    assert!(sibling.identity().ptr_eq(body.identity()));
    assert!(sibling.identity().lookup_key() == body.identity().lookup_key());
}

#[trace("FR-400-AC-25")]
#[test]
fn separately_minted_identities_differ_and_stay_out_of_equality_and_debug() {
    let first = negation(construct::body_identity(), ExpressionOwner::Expression);
    let second = negation(construct::body_identity(), ExpressionOwner::Expression);
    assert_eq!(format!("{first:?}"), format!("{second:?}"));
    assert_eq!(format!("{first:#?}"), format!("{second:#?}"));
    assert!(!format!("{first:?}").contains("identity"));
    assert!(!first.identity().ptr_eq(second.identity()));
    assert!(first.identity().lookup_key() != second.identity().lookup_key());
}

#[trace("FR-400-AC-28")]
#[test]
fn a_relocated_copy_answers_facts_recorded_before_relocation() {
    let identity = construct::body_identity();
    let original = negation(identity.clone(), ExpressionOwner::Expression);
    let relocated = negation(
        identity.clone(),
        ExpressionOwner::TypeDeclaration {
            name: "moved".to_owned(),
        },
    );
    assert_ne!(original.root().location(), relocated.root().location());

    let facts: BTreeMap<(BodyLookupKey, NodeId), &str> = BTreeMap::from([(
        (original.identity().lookup_key(), original.root().id()),
        "negation",
    )]);
    for body in [&original, &relocated] {
        assert!(body.identity().ptr_eq(&identity));
        assert_eq!(
            facts.get(&(body.identity().lookup_key(), body.root().id())),
            Some(&"negation")
        );
    }
}

/// Node 1 is reached by no path from the root.
fn body_with_unreachable_node() -> CheckedBody {
    CheckedBody::from_nodes(vec![
        (NodeKind::Local(0), ValueType::Integer),
        (NodeKind::Local(1), ValueType::Integer),
        (NodeKind::Negate(CheckedBody::id_at(0)), ValueType::Integer),
    ])
}

#[derive(Debug, PartialEq)]
enum Step {
    Work(u64),
    Visit(usize),
}

/// Run one traversal, refusing the work call numbered `refused`.
fn trace_traversal(
    refused: Option<usize>,
    locations: bool,
) -> (Vec<Step>, Result<(), &'static str>) {
    let body = body_with_unreachable_node();
    let steps = std::cell::RefCell::new(Vec::new());
    let mut calls = 0;
    let mut work = |units| {
        if refused == Some(calls) {
            return Err("refused");
        }
        calls += 1;
        steps.borrow_mut().push(Step::Work(units));
        Ok(())
    };
    let result = if locations {
        let mut index = 0;
        body.try_for_each_location_with_work(&mut work, &mut |location| {
            assert!(std::ptr::eq(
                location,
                body.node(CheckedBody::id_at(index)).location()
            ));
            steps.borrow_mut().push(Step::Visit(index));
            index += 1;
            Ok(())
        })
    } else {
        body.try_for_each_node_with_work(&mut work, &mut |node| {
            steps.borrow_mut().push(Step::Visit(node.id().index()));
            Ok(())
        })
    };
    (steps.into_inner(), result)
}

#[trace("FR-400-AC-30")]
#[test]
fn arena_traversals_charge_len_plus_two_and_stop_at_a_refusal() {
    use Step::{Visit, Work};
    let complete = [
        Work(1),
        Work(1),
        Visit(0),
        Work(1),
        Visit(1),
        Work(1),
        Visit(2),
        Work(1),
    ];
    // The length of `complete` that precedes each of the five work calls.
    let before_call = [0, 1, 3, 5, 7];
    for locations in [true, false] {
        let (steps, result) = trace_traversal(None, locations);
        assert_eq!(steps, complete);
        assert_eq!(result, Ok(()));
        for (call, prefix) in before_call.into_iter().enumerate() {
            let (steps, result) = trace_traversal(Some(call), locations);
            assert_eq!(steps, complete[..prefix]);
            assert_eq!(result, Err("refused"));
        }
    }
}

#[trace("FR-400-AC-58", "FR-400-AC-59")]
#[test]
fn the_token_and_its_key_print_only_their_names() {
    let token = construct::body_identity();
    assert_eq!(format!("{token:?}"), "BodyIdentity");
    assert_eq!(format!("{:?}", token.lookup_key()), "BodyLookupKey");
}
