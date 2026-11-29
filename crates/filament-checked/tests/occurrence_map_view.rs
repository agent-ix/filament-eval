// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400's occurrence read view preserves evaluation-visible keys and locations.

use filament_checked::construct;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::provenance::OccurrenceKey;
use filament_exact::{NodeKey, Origin, PathSegment, Role};
use ix_trace_rs::trace;

fn node(name: &str) -> NodeKey {
    NodeKey::new(
        "test-package".to_owned(),
        vec![PathSegment::Text(name.to_owned())],
        0,
    )
    .expect("a nonempty structural fixture key")
}

fn location(index: usize) -> ExpressionLocation {
    ExpressionLocation::root(ExpressionOwner::Body {
        function: "f".to_owned(),
        index,
    })
}

#[trace("FR-400-AC-8")]
#[test]
fn occurrence_read_view_preserves_keys_and_locations() {
    let node = node("body");
    let first_key = OccurrenceKey::new(
        node.clone(),
        Origin::new(Role::new("expression"), 0),
    );
    let second_key = OccurrenceKey::new(
        node,
        Origin::new(Role::new("expression"), 1),
    );
    let first_location = location(0);
    let second_location = location(1);
    let occurrences = construct::occurrence_map(vec![
        (first_key.clone(), first_location.clone()),
        (second_key.clone(), second_location.clone()),
    ]);

    let read: Vec<_> = occurrences
        .iter_role(&Role::new("expression"))
        .collect();
    assert_eq!(
        read,
        vec![
            (&first_key, &first_location),
            (&second_key, &second_location),
        ]
    );
}
