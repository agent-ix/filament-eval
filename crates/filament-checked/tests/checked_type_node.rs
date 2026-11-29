// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's checked type-node data family.
#![cfg(feature = "construct")]

use filament_checked::construct;
use filament_checked::model::type_node::{CheckedTypeNode, CompositeForm, ScalarShape};
use filament_exact::{Identifier, Integer, IntegerInterval, NodeKey, PathSegment};
use ix_trace_rs::trace;

fn node_key(name: &str) -> NodeKey {
    NodeKey::new(
        "test-package".to_owned(),
        vec![PathSegment::Text(name.to_owned())],
        0,
    )
    .expect("a nonempty structural fixture key")
}

#[trace("FR-400-AC-5")]
#[test]
fn checked_type_node_retains_each_record_form_and_sum_carriers() {
    let scalar_key = node_key("scalar");
    let scalar = construct::checked_type_node_scalar(scalar_key.clone(), ScalarShape::Integer);
    let CheckedTypeNode::Scalar { node, shape, .. } = scalar else {
        panic!("the scalar constructor retains its form")
    };
    assert_eq!(node, scalar_key);
    assert_eq!(shape, ScalarShape::Integer);

    let composite_key = node_key("composite");
    let declaration_key = node_key("declaration");
    let composite = construct::checked_type_node_composite(
        composite_key.clone(),
        declaration_key.clone(),
        CompositeForm::Record,
    );
    let CheckedTypeNode::Composite {
        node,
        declaration,
        form,
        ..
    } = composite
    else {
        panic!("the composite constructor retains its form")
    };
    assert_eq!(node, composite_key);
    assert_eq!(declaration, declaration_key);
    assert_eq!(form, CompositeForm::Record);

    let bound = IntegerInterval::new(Integer::from(0_i64), Integer::from(9_i64))
        .expect("a nonempty interval");
    let bounded = construct::checked_type_node_bounded_domain(node_key("bounded"), bound.clone());
    let CheckedTypeNode::BoundedDomain { bound: actual, .. } = bounded else {
        panic!("the bounded constructor retains its form")
    };
    assert_eq!(actual, bound);

    let variants = construct::sum_variants(
        vec![
            construct::sum_variant(Identifier::new("Alpha").unwrap()),
            construct::sum_variant(Identifier::new("Beta").unwrap()),
        ],
        false,
    );
    let sum_key = node_key("sum");
    let sum = construct::checked_type_node_sum(sum_key.clone(), variants);
    let CheckedTypeNode::Sum { node, variants, .. } = sum else {
        panic!("the sum constructor retains its form")
    };
    assert_eq!(node, sum_key);
    assert!(!variants.is_ordered());
    assert_eq!(
        variants
            .iter()
            .map(|variant| variant.name())
            .collect::<Vec<_>>(),
        ["Alpha", "Beta"]
    );
}
