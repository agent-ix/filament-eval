// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-009 (TC-001): the tuple-projection and collection-index descriptors and
//! their borrowed projections. FSL evaluates the nodes (its FR-680).
//!
mod common;

use filament_checked::node::IndexedKind;
use filament_checked::NodeKind;
use filament_exact::{NodeKey, PathSegment, ValueType};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

#[trace("TC-001", "FR-009-AC-1")]
#[test]
fn tuple_project_read_maps_its_operand_once_and_keeps_its_position() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let declaration = NodeKey::construct(
        "fixture".into(),
        vec![PathSegment::Text("tuple".into())],
        0,
        &bounds,
        &storage,
    )
    .unwrap();
    let stored: NodeKind<usize> = NodeKind::TupleProject {
        operand: 9,
        declaration: declaration.clone(),
        position: 1,
    };
    let mut visited = Vec::new();
    let read = stored
        .map_ref(
            |child| {
                visited.push(*child);
                *child + 20
            },
            |_| unreachable!(),
            &bounds,
            &storage,
        )
        .expect("a read");
    assert_eq!(visited, [9]);
    // The read keeps the operation (not a record field), the mapped operand,
    // the declaration and the position.
    let NodeKind::TupleProject {
        operand,
        declaration: read_declaration,
        position,
    } = &read
    else {
        panic!("tuple projection changed operation")
    };
    assert_eq!(*operand, 29);
    assert_eq!(*read_declaration, declaration);
    assert_eq!(*position, 1);

    let value_type = ValueType::Boolean;
    let location = ExpressionLocation::root(ExpressionOwner::Expression);
    let borrowed = filament_checked::NodeRead {
        operation: read,
        value_type: &value_type,
        location: &location,
    };
    assert!(core::ptr::eq(borrowed.value_type, &value_type));
    assert!(core::ptr::eq(borrowed.location, &location));
}

#[trace("TC-001", "FR-009-AC-2")]
#[test]
fn index_read_maps_collection_then_index_and_keeps_its_kind() {
    let (bounds, storage) = (common::bounds(), common::storage());
    for kind in [
        IndexedKind::Sequence,
        IndexedKind::OrderedSet,
        IndexedKind::Map,
    ] {
        let stored: NodeKind<usize> = NodeKind::Index {
            collection: 9,
            index: 4,
            kind,
        };
        let mut visited = Vec::new();
        let read = stored
            .map_ref(
                |child| {
                    visited.push(*child);
                    *child + 20
                },
                |_| (),
                &bounds,
                &storage,
            )
            .expect("a read");
        assert_eq!(visited, [9, 4]);
        let NodeKind::Index {
            collection,
            index,
            kind: read_kind,
        } = read
        else {
            panic!("index changed operation")
        };
        assert_eq!((collection, index), (29, 24));
        assert_eq!(read_kind, kind);
    }
}
