// SPDX-License-Identifier: AGPL-3.0-or-later
//! Stable-ID lookup's existing result and visible tree contracts.

use super::{CheckedControl, CheckedControlTree as Tree, ProtocolNodeId};
use alloc::{format, vec};
use filament_semantic_value::protocol::ProtocolNodeKind;
use ix_trace_rs::trace;

fn control(id: usize, name: &str) -> CheckedControl {
    CheckedControl::new(
        ProtocolNodeId::new(id),
        ProtocolNodeKind::Check,
        name.into(),
        vec![],
        vec![],
        false,
    )
}

#[trace("FR-019-AC-1")]
#[test]
fn stable_control_lookup_keeps_sparse_order_first_duplicate_and_absence() {
    let controls = vec![
        control(7, "first"),
        control(2, "middle"),
        control(7, "later"),
    ];
    let tree = Tree::new(controls.clone());
    assert_eq!(tree.controls(), controls.as_slice());
    assert_eq!(tree.root().map(CheckedControl::name), Some("first"));
    assert_eq!(
        tree.control(ProtocolNodeId::new(7))
            .map(CheckedControl::name),
        Some("first")
    );
    assert_eq!(
        tree.control(ProtocolNodeId::new(2))
            .map(CheckedControl::name),
        Some("middle")
    );
    assert!(tree.control(ProtocolNodeId::new(0)).is_none());
    assert!(tree.control(ProtocolNodeId::new(99)).is_none());
}

#[trace("FR-019-AC-1")]
#[test]
fn control_tree_clone_default_equality_and_debug_keep_the_control_sequence() {
    // The original derived Debug form is the independent formatting oracle.
    #[derive(Debug)]
    struct CheckedControlTree<'a> {
        controls: &'a [CheckedControl],
    }

    let controls = vec![control(8, "first"), control(3, "second")];
    let tree = Tree::new(controls.clone());
    let cloned = tree.clone();
    assert_eq!(cloned, tree);
    assert_eq!(
        cloned
            .control(ProtocolNodeId::new(3))
            .map(CheckedControl::name),
        Some("second")
    );
    assert_ne!(tree, Tree::new(vec![control(8, "different")]));
    let prior = CheckedControlTree {
        controls: &controls,
    };
    assert_eq!(cloned.controls(), prior.controls);
    assert_eq!(format!("{tree:?}"), format!("{prior:?}"));
    assert_eq!(format!("{tree:#?}"), format!("{prior:#?}"));
    let empty = Tree::default();
    assert!(empty.root().is_none());
    assert!(empty.control(ProtocolNodeId::new(8)).is_none());
    assert!(empty.controls().is_empty());
    assert_eq!(format!("{empty:?}"), "CheckedControlTree { controls: [] }");
}
