// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bounded copies of checked operation tables, dispatch descriptors and
//! formed units (FR-400).
#![cfg(all(feature = "construct", feature = "test-support"))]

mod common;

use std::collections::BTreeMap;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::dispatch::DispatchOperation;
use filament_checked::model::domain_package::OperationEffect;
use filament_checked::model::function::FormedUnits;
use filament_checked::model::operation::OperationTable;
use filament_exact::{
    CancelCause, NodeKey, PhysicalStop, Rational, Stop, StorageBudget, ValueType,
};
use filament_semantic_value::quantity::{IdentifiedUnit, UnitTable};
use filament_semantic_value::semantic_node::IDENTITY_LIMITS;
use filament_semantic_value::unit::{DimensionNode, NominalDeclaration, UnitGraph, UnitNode};
use ix_trace_rs::trace;

fn effective(n: &str) -> filament_exact::EffectiveId {
    common::effective("acme", n)
}

fn key(name: &str) -> DeclarationKey {
    DeclarationKey {
        package: "acme".to_owned(),
        node: name.to_owned(),
    }
}

fn operation(name: &str) -> filament_checked::model::operation::OperationDeclaration {
    let effect = OperationEffect {
        modifies: vec![key("Order.total")],
        creates: vec![key("Line")],
        deletes: vec![],
        receiver_modifies: vec![key("Order.note")],
        deletes_receiver: false,
        deletes_arguments: vec!["gone".to_owned()],
    };
    let declaration = construct::operation_declaration(
        name,
        vec![
            ("amount".to_owned(), ValueType::Integer),
            ("note".to_owned(), ValueType::String),
        ],
        Some(ValueType::Boolean),
        effect,
    );
    let declaration =
        construct::operation_declaration_with_optional_parameters(declaration, &[false, true]);
    construct::operation_declaration_with_clocks(declaration, vec![(0, "at".to_owned())], true)
}

fn table() -> OperationTable {
    let mut table = construct::operation_table();
    construct::declare_operations(
        &mut table,
        effective("Order"),
        vec![operation("place"), operation("cancel")],
    );
    construct::declare_operations(&mut table, effective("Line"), vec![operation("add")]);
    table
}

fn heavy_table(owners: usize) -> OperationTable {
    let mut table = construct::operation_table();
    for index in 0..owners {
        construct::declare_operations(
            &mut table,
            effective(&format!("Owner{index}")),
            vec![operation(&"n".repeat(2000))],
        );
    }
    table
}

fn dispatch() -> DispatchOperation {
    DispatchOperation {
        receiver_type: effective("Order"),
        member: "note".to_owned(),
        parameters: vec![ValueType::Integer, ValueType::String],
        required_arity: 1,
        result: ValueType::Boolean,
        selected_operation_owner: effective("Order"),
        selected_operation: "note".to_owned(),
        table: 3,
    }
}

fn same_dispatch(left: &DispatchOperation, right: &DispatchOperation) -> bool {
    left.receiver_type == right.receiver_type
        && left.member == right.member
        && left.parameters == right.parameters
        && left.required_arity == right.required_arity
        && left.result == right.result
        && left.selected_operation_owner == right.selected_operation_owner
        && left.selected_operation == right.selected_operation
        && left.table == right.table
}

fn node(name: &str) -> NodeKey {
    common::node_key("units", name, 0)
}

fn rational(value: i64) -> Rational {
    common::rational(value)
}

fn second() -> IdentifiedUnit {
    let dimensions = BTreeMap::from([(
        node("time"),
        DimensionNode::checked(vec![], NominalDeclaration::default()).expect("a base dimension"),
    )]);
    let units = BTreeMap::from([(
        node("second"),
        UnitNode::checked(
            node("time"),
            None,
            rational(1),
            rational(0),
            NominalDeclaration::default(),
        )
        .expect("a root unit"),
    )]);
    let graph =
        UnitGraph::from_checked_nodes(&dimensions, &units, &common::bounds(), &common::storage())
            .expect("an admitted graph");
    let unit = UnitTable::declared(&graph, &common::bounds(), &common::storage())
        .expect("a unit table")
        .into_iter()
        .next()
        .expect("the declared unit");
    IdentifiedUnit::new(unit, IDENTITY_LIMITS, &common::bounds(), &common::storage())
        .expect("within bounds")
        .expect("an identified unit")
}

fn units(count: usize) -> FormedUnits {
    construct::formed_units((0..count).map(|_| second()).collect())
}

/// Sweep the storage bound upward: every refusal is a workspace limit that
/// leaves nothing leased, and the bound that finally admits the copy
/// reproduces its source.
fn denied_until_it_fits<T>(
    copy: impl Fn(&StorageBudget) -> Result<T, Stop>,
    same: impl Fn(&T) -> bool,
) -> u64 {
    for bound in 0..1 << 16 {
        let storage = common::storage_of(bound);
        match copy(&storage) {
            Ok(copied) => {
                assert!(bound > 0, "some bound below the need denied the copy");
                assert!(same(&copied));
                assert_eq!(storage.live(), 0);
                return bound;
            }
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => {}
            Err(other) => panic!("expected a workspace limit, got {other:?}"),
        }
        assert_eq!(storage.live(), 0, "a denial retains no bytes");
    }
    panic!("no bound up to 64 KiB admitted the copy");
}

/// The smallest storage bound under which `run` completes, by bisection.
fn admitting_bound<T>(run: impl Fn(&StorageBudget) -> Result<T, Stop>) -> u64 {
    let denied = |bound: u64| {
        let storage = common::storage_of(bound);
        let result = run(&storage);
        assert_eq!(storage.live(), 0, "bound {bound} retains no bytes");
        match result {
            Ok(_) => false,
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => true,
            Err(other) => panic!("expected a workspace limit, got {other:?}"),
        }
    };
    let (mut low, mut high) = (0, 1_u64 << 26);
    assert!(!denied(high), "the operation fits 64 MiB");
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

#[trace("FR-020-AC-8")]
#[test]
fn copies_equal_their_sources() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let source = table();
    assert_eq!(source.checked_copy(&bounds, &storage).unwrap(), source);
    let source = dispatch();
    assert!(same_dispatch(
        &source.checked_copy(&bounds, &storage).unwrap(),
        &source
    ));
    let source = units(2);
    assert_eq!(source.checked_copy(&bounds, &storage).unwrap(), source);
    assert_eq!(storage.live(), 0);
}

#[trace("FR-020-AC-8")]
#[test]
fn storage_denial_retains_no_bytes() {
    let bounds = common::bounds();
    let source = table();
    denied_until_it_fits(
        |s| source.checked_copy(&bounds, s),
        |copied| *copied == source,
    );
    let source = dispatch();
    denied_until_it_fits(
        |s| source.checked_copy(&bounds, s),
        |copied| same_dispatch(copied, &source),
    );
    let source = units(2);
    denied_until_it_fits(
        |s| source.checked_copy(&bounds, s),
        |copied| *copied == source,
    );
}

#[trace("FR-020-AC-8")]
#[test]
fn a_table_copy_holds_every_declaration_at_once() {
    const OWNERS: usize = 16;
    let bounds = common::bounds();
    let source = heavy_table(OWNERS);
    let all = admitting_bound(|s| source.checked_copy(&bounds, s));
    assert!(
        all >= (OWNERS * 2000) as u64,
        "the bound {all} covers the {OWNERS} copied names held together"
    );
}

#[trace("FR-020-AC-8")]
#[test]
fn a_dispatch_copy_holds_its_names_at_once() {
    let bounds = common::bounds();
    let mut source = dispatch();
    source.member = "m".repeat(1500);
    source.selected_operation = "s".repeat(1500);
    let all = admitting_bound(|s| source.checked_copy(&bounds, s));
    assert!(all >= 3000, "the bound {all} covers both copied names");
}

#[trace("FR-020-AC-8")]
#[test]
fn a_cancelled_handle_is_the_observed_cause() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let cancel = filament_exact::Cancel::new();
        cancel.cancel(cause);
        let bounds = common::bounds_with(&cancel);
        let storage = common::storage();
        let stopped = Stop::Cancelled { cause };
        assert_eq!(
            table().checked_copy(&bounds, &storage).unwrap_err(),
            stopped
        );
        assert_eq!(
            dispatch().checked_copy(&bounds, &storage).unwrap_err(),
            stopped
        );
        assert_eq!(
            units(1).checked_copy(&bounds, &storage).unwrap_err(),
            stopped
        );
        assert_eq!(storage.live(), 0);
    }
}

#[trace("FR-020-AC-8")]
#[test]
fn a_units_copy_holds_every_unit_at_once() {
    const COUNT: usize = 16;
    let bounds = common::bounds();
    let single = units(1);
    let one = admitting_bound(|s| single.checked_copy(&bounds, s));
    let many = units(COUNT);
    let all = admitting_bound(|s| many.checked_copy(&bounds, s));
    assert!(
        all >= COUNT as u64 * one,
        "the bound {all} for {COUNT} units covers {COUNT} single-unit bounds of {one}"
    );
}

#[trace("FR-020-AC-8")]
#[test]
fn a_table_copy_reserves_the_map_nodes_it_will_allocate() {
    const OWNERS: usize = 64;
    let bounds = common::bounds();
    let mut source = construct::operation_table();
    for index in 0..OWNERS {
        construct::declare_operations(&mut source, effective(&format!("Owner{index}")), vec![]);
    }
    let slot = std::mem::size_of::<(filament_exact::EffectiveId, Vec<()>)>() as u64;
    let all = admitting_bound(|s| source.checked_copy(&bounds, s));
    assert!(
        all >= 2 * OWNERS as u64 * slot,
        "the bound {all} covers the map's nodes, not one slot of {slot} bytes an entry"
    );
}

/// An operation whose bytes are 14 names of 2,000 bytes: the operation name,
/// parameter names, a clock name and effect keys.
fn long_operation() -> filament_checked::model::operation::OperationDeclaration {
    let long = |tag: &str| format!("{tag}{}", "x".repeat(1999));
    let effect = OperationEffect {
        modifies: vec![DeclarationKey {
            package: long("p"),
            node: long("n"),
        }],
        creates: vec![],
        deletes: vec![],
        receiver_modifies: vec![],
        deletes_receiver: false,
        deletes_arguments: vec![long("a"), long("b")],
    };
    let declaration = construct::operation_declaration(
        long("o"),
        vec![
            (long("c"), ValueType::Integer),
            (long("d"), ValueType::String),
            (long("e"), ValueType::Boolean),
            (long("f"), ValueType::Integer),
            (long("g"), ValueType::String),
            (long("h"), ValueType::Boolean),
            (long("i"), ValueType::Integer),
            (long("j"), ValueType::String),
        ],
        Some(ValueType::Boolean),
        effect,
    );
    construct::operation_declaration_with_clocks(declaration, vec![(0, long("k"))], true)
}

#[trace("FR-020-AC-10")]
#[test]
fn an_operation_copy_equals_its_source_and_denial_retains_nothing() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let declaration = operation("place");
    assert_eq!(
        declaration.checked_copy(&bounds, &storage).unwrap(),
        declaration
    );
    let clause = construct::clause_operation(effective("Order"), operation("place"));
    assert_eq!(clause.checked_copy(&bounds, &storage).unwrap(), clause);
    assert_eq!(storage.live(), 0);
    denied_until_it_fits(
        |s| declaration.checked_copy(&bounds, s),
        |copied| *copied == declaration,
    );
    denied_until_it_fits(
        |s| clause.checked_copy(&bounds, s),
        |copied| *copied == clause,
    );
}

#[trace("FR-020-AC-10")]
#[test]
fn an_operation_copy_holds_every_name_at_once() {
    const NAMES: u64 = 14;
    let bounds = common::bounds();
    let declaration = long_operation();
    let all = admitting_bound(|s| declaration.checked_copy(&bounds, s));
    assert!(
        all >= NAMES * 2000,
        "the bound {all} covers the {NAMES} copied names held together"
    );
    let clause = construct::clause_operation(effective("Order"), long_operation());
    let all = admitting_bound(|s| clause.checked_copy(&bounds, s));
    assert!(
        all >= NAMES * 2000,
        "the bound {all} covers the {NAMES} copied names held together"
    );
}

const SITES: usize = 12;

/// An operation whose twelve name sites are one byte each, except site
/// `long`, which is `len` bytes: the operation name, a parameter name, a clock
/// name, both parts of a key in each of the four effect key lists, and an
/// argument name.
fn operation_with_site(
    long: usize,
    len: usize,
) -> filament_checked::model::operation::OperationDeclaration {
    let name = |site: usize| "x".repeat(if site == long { len } else { 1 });
    let key = |site: usize| DeclarationKey {
        package: name(site),
        node: name(site + 1),
    };
    let effect = OperationEffect {
        modifies: vec![key(3)],
        creates: vec![key(5)],
        deletes: vec![key(7)],
        receiver_modifies: vec![key(9)],
        deletes_receiver: false,
        deletes_arguments: vec![name(11)],
    };
    let declaration = construct::operation_declaration(
        name(0),
        vec![(name(1), ValueType::Boolean)],
        None,
        effect,
    );
    construct::operation_declaration_with_clocks(declaration, vec![(0, name(2))], false)
}

#[trace("FR-020-AC-10")]
#[test]
fn every_added_name_byte_raises_the_admitting_bound() {
    const LEN: usize = 4000;
    let bounds = common::bounds();
    for site in 0..SITES {
        let short = operation_with_site(site, 1);
        let long = operation_with_site(site, LEN);
        let at = |declaration: &filament_checked::model::operation::OperationDeclaration| {
            admitting_bound(|s| declaration.checked_copy(&bounds, s))
        };
        let (one, many) = (at(&short), at(&long));
        assert!(
            many >= one + (LEN - 1) as u64,
            "site {site}: a {LEN}-byte name raises the bound from {one} to {many} by less than its length"
        );
        let clause_one =
            construct::clause_operation(effective("Order"), operation_with_site(site, 1));
        let clause_many =
            construct::clause_operation(effective("Order"), operation_with_site(site, LEN));
        let (one, many) = (
            admitting_bound(|s| clause_one.checked_copy(&bounds, s)),
            admitting_bound(|s| clause_many.checked_copy(&bounds, s)),
        );
        assert!(
            many >= one + (LEN - 1) as u64,
            "clause site {site}: a {LEN}-byte name raises the bound from {one} to {many} by less than its length"
        );
    }
}

#[trace("FR-020-AC-10")]
#[test]
fn a_cancelled_operation_copy_is_the_observed_cause() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let cancel = filament_exact::Cancel::new();
        cancel.cancel(cause);
        let bounds = common::bounds_with(&cancel);
        let storage = common::storage();
        let stopped = Stop::Cancelled { cause };
        assert_eq!(
            operation("place")
                .checked_copy(&bounds, &storage)
                .unwrap_err(),
            stopped
        );
        let clause = construct::clause_operation(effective("Order"), operation("place"));
        assert_eq!(clause.checked_copy(&bounds, &storage).unwrap_err(), stopped);
        assert_eq!(storage.live(), 0);
    }
}
