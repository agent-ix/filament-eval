// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bounded copies of a checked body (FR-020-AC-9).
#![cfg(all(feature = "construct", feature = "test-support"))]

mod common;

use filament_checked::key::DeclarationKey;
use filament_checked::node::{CheckedBody, CheckedLiteral, EndSide, NodeId};
use filament_checked::{construct, NodeKind};
use filament_exact::{CancelCause, PhysicalStop, Stop, StorageBudget, Value, ValueType};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

fn at(function: &str) -> ExpressionLocation {
    ExpressionLocation::at(
        ExpressionOwner::Body {
            function: function.to_owned(),
            index: 0,
        },
        &[0, 1],
    )
}

fn body(nodes: Vec<(NodeKind, ValueType, ExpressionLocation)>) -> CheckedBody {
    let nodes = nodes
        .into_iter()
        .map(|(kind, ty, location)| construct::node(kind, ty, location))
        .collect();
    construct::checked_body(construct::body_identity(), nodes).expect("a root")
}

fn literal(location: ExpressionLocation) -> (NodeKind, ValueType, ExpressionLocation) {
    (
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
        ValueType::Boolean,
        location,
    )
}

/// A body of every shape of owned data the copy has to charge.
fn mixed() -> CheckedBody {
    let (zero, one) = (construct::node_id(0), construct::node_id(1));
    body(vec![
        literal(at("f")),
        literal(at("g")),
        (
            NodeKind::Let {
                slot: 0,
                name: "bound".to_owned(),
                value: zero,
                body: one,
            },
            ValueType::Boolean,
            at("f"),
        ),
        (
            NodeKind::Call {
                function: 3,
                arguments: vec![zero, one, zero],
            },
            ValueType::Boolean,
            at("f"),
        ),
        (
            NodeKind::Navigate {
                reference: zero,
                relationship: DeclarationKey {
                    package: "acme".to_owned(),
                    node: "Order.lines".to_owned(),
                },
                role: "lines".to_owned(),
                near: EndSide::Source,
                unique: false,
            },
            ValueType::Boolean,
            at("h"),
        ),
        (
            NodeKind::ReferenceLiteral {
                object_type: common::effective("acme", "Order"),
                identity: b"order-1".to_vec(),
            },
            ValueType::Boolean,
            at("f"),
        ),
    ])
}

fn same(left: &CheckedBody, right: &CheckedBody) -> bool {
    left.identity().ptr_eq(right.identity()) && format!("{left:?}") == format!("{right:?}")
}

/// The smallest storage bound under which `run` completes, by bisection;
/// every bound probed leaves nothing live.
fn admitting_bound<T>(run: impl Fn(&StorageBudget) -> Result<T, Stop>) -> u64 {
    let denied = |bound: u64| {
        let storage = common::storage_of(bound);
        let result = run(&storage);
        let outcome = match &result {
            Ok(_) => Ok(false),
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => Ok(true),
            Err(other) => Err(format!("expected a workspace limit, got {other:?}")),
        };
        drop(result);
        assert_eq!(storage.live(), 0, "bound {bound} retains no bytes");
        outcome.unwrap_or_else(|message| panic!("{message}"))
    };
    let (mut low, mut high) = (0, 1_u64 << 28);
    assert!(!denied(high), "the operation fits 256 MiB");
    while low < high {
        let middle = low + (high - low) / 2;
        if denied(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

#[trace("FR-020-AC-9")]
#[test]
fn a_copy_equals_its_source_and_shares_its_identity() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let source = mixed();
    let copy = source.checked_copy(&bounds, &storage).unwrap();
    assert!(same(&copy, &source));
    assert_eq!(copy.len(), source.len());
    assert_eq!(storage.live(), 0);
}

#[trace("FR-020-AC-9")]
#[test]
fn every_bound_below_the_need_is_denied_and_retains_nothing() {
    let bounds = common::bounds();
    let source = mixed();
    for bound in 0..1 << 14 {
        let storage = common::storage_of(bound);
        match source.checked_copy(&bounds, &storage) {
            Ok(copy) => {
                assert!(bound > 0, "some bound below the need denied the copy");
                assert!(same(&copy, &source));
                assert_eq!(storage.live(), 0);
                return;
            }
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => {}
            Err(other) => panic!("expected a workspace limit, got {other:?}"),
        }
        assert_eq!(storage.live(), 0, "a denial retains no bytes");
    }
    panic!("no bound up to 16 KiB admitted the copy");
}

#[trace("FR-020-AC-9")]
#[test]
fn the_admitting_bound_holds_every_node_name_at_once() {
    const NODES: usize = 16;
    const NAME: usize = 2000;
    let bounds = common::bounds();
    let zero = construct::node_id(0);
    let mut nodes = vec![literal(at("f"))];
    for _ in 0..NODES {
        nodes.push((
            NodeKind::Let {
                slot: 0,
                name: "n".repeat(NAME),
                value: zero,
                body: zero,
            },
            ValueType::Boolean,
            at("f"),
        ));
    }
    let source = body(nodes);
    let all = admitting_bound(|s| source.checked_copy(&bounds, s));
    assert!(
        all >= (NODES * NAME) as u64,
        "the bound {all} covers the {NODES} copied names held together"
    );
}

#[trace("FR-020-AC-9")]
#[test]
fn the_admitting_bound_holds_every_location_owner_at_once() {
    const NODES: usize = 16;
    const OWNER: usize = 2000;
    let bounds = common::bounds();
    let owner = "o".repeat(OWNER);
    let source = body((0..NODES).map(|_| literal(at(&owner))).collect());
    let all = admitting_bound(|s| source.checked_copy(&bounds, s));
    assert!(
        all >= (NODES * OWNER) as u64,
        "the bound {all} covers the {NODES} copied owners held together"
    );
}

#[trace("FR-020-AC-9")]
#[test]
fn the_admitting_bound_grows_with_the_arena_and_the_argument_lists() {
    const NODES: usize = 200;
    const ARGUMENTS: usize = 1000;
    let bounds = common::bounds();
    let source = body((0..NODES).map(|_| literal(at("f"))).collect());
    let arena = admitting_bound(|s| source.checked_copy(&bounds, s));
    assert!(
        arena >= (NODES * std::mem::size_of::<NodeKind>()) as u64,
        "the bound {arena} covers {NODES} copied nodes"
    );
    let zero: NodeId = construct::node_id(0);
    let call = |arguments| {
        body(vec![
            literal(at("f")),
            (
                NodeKind::Call {
                    function: 0,
                    arguments,
                },
                ValueType::Boolean,
                at("f"),
            ),
        ])
    };
    let wide = call(vec![zero; ARGUMENTS]);
    let narrow = call(vec![]);
    let wide_bound = admitting_bound(|s| wide.checked_copy(&bounds, s));
    let narrow_bound = admitting_bound(|s| narrow.checked_copy(&bounds, s));
    assert!(
        wide_bound >= (ARGUMENTS * std::mem::size_of::<NodeId>()) as u64 && wide_bound > narrow_bound,
        "the bound {wide_bound} covers the {ARGUMENTS} copied arguments, over {narrow_bound} without them"
    );
}

#[trace("FR-020-AC-9")]
#[test]
fn a_cancelled_handle_is_the_observed_cause() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let cancel = filament_exact::Cancel::new();
        cancel.cancel(cause);
        let bounds = common::bounds_with(&cancel);
        let storage = common::storage();
        assert_eq!(
            mixed().checked_copy(&bounds, &storage).unwrap_err(),
            Stop::Cancelled { cause }
        );
        assert_eq!(storage.live(), 0);
    }
}

#[trace("FR-020-AC-9")]
#[test]
fn a_large_literal_copy_uses_value_bounds_without_a_storage_lease() {
    const BYTES: usize = 10_000;
    let bounds = common::bounds();
    let text = Value::string(&"t".repeat(BYTES), &bounds, &common::storage()).expect("a string");
    let large = body(vec![(
        NodeKind::Literal(CheckedLiteral(text)),
        ValueType::String,
        at("f"),
    )]);
    let small = body(vec![literal(at("f"))]);
    let storage = common::storage_of(4096);
    let copy = large.checked_copy(&bounds, &storage).expect("body arena fits");
    assert!(same(&copy, &large));
    drop(copy);
    assert_eq!(storage.live(), 0);

    let mut limits = common::limits();
    limits.value_occurrences = 0;
    let narrow = filament_exact::Bounds::new(limits, filament_exact::Cancel::new());
    assert!(matches!(
        large.checked_copy(&narrow, &common::storage()),
        Err(Stop::ValueLimit {
            limit: filament_exact::LimitKind::ValueOccurrences,
            bound: 0,
            ..
        })
    ));

    let small_storage = common::storage_of(4096);
    let small_copy = small.checked_copy(&bounds, &small_storage).expect("small body fits");
    assert!(same(&small_copy, &small));
    drop(small_copy);
    assert_eq!(small_storage.live(), 0);
}
