// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-088-AC-2's checked model-correspondence lookup.
#![cfg(feature = "construct")]

use std::collections::BTreeMap;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::identity::ModelCorrespondence;
use filament_exact::{NodeKey, PathSegment};
use ix_trace_rs::trace;

fn node(name: &str) -> NodeKey {
    NodeKey::new(
        "test-package".to_owned(),
        vec![PathSegment::Text(name.to_owned())],
        0,
    )
    .expect("a nonempty structural fixture key")
}

#[trace("FR-088-AC-2")]
#[test]
fn resolve_reads_only_the_recorded_correspondence() {
    let recorded_node = node("model");
    let second_node = node("model-second");
    let absent_node = node("absent");
    let declaration = DeclarationKey {
        package: "test/orders".to_owned(),
        node: "Order".to_owned(),
    };
    let second_declaration = DeclarationKey {
        package: "test/orders".to_owned(),
        node: "Invoice".to_owned(),
    };
    let correspondence = construct::model_correspondence(
        BTreeMap::from([
            (recorded_node.clone(), declaration.clone()),
            (second_node.clone(), second_declaration.clone()),
        ]),
        BTreeMap::from([
            (declaration.clone(), recorded_node.clone()),
            (second_declaration.clone(), second_node.clone()),
        ]),
    );

    assert_eq!(correspondence.resolve(recorded_node), Some(&declaration));
    assert_eq!(
        correspondence.resolve(second_node),
        Some(&second_declaration)
    );
    assert_eq!(correspondence.resolve(absent_node), None);
    let copied = correspondence.clone();
    assert_eq!(correspondence, copied);
}
