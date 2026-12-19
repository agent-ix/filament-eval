// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bounded copies of checked temporal clauses (FR-020-AC-11).
#![cfg(all(feature = "construct", feature = "test-support"))]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use filament_checked::construct;
use filament_checked::model::protocol::{CheckedProtocolTarget, ProtocolNodeId};
use filament_checked::model::task::ClockOp;
use filament_checked::model::temporal::{
    Activation, AggregateKind, AggregateWindow, CaptureSite, CheckedAggregateConditions,
    CheckedInterval, CheckedTemporalClause, CheckedTemporalClauseNode, FormulaNode, FormulaNodeId,
    TemporalProfile, UnaryTemporal,
};
use filament_checked::node::{CheckedBody, CheckedLiteral};
use filament_checked::NodeKind;
use filament_exact::{CancelCause, Stop, Value, ValueType};
use filament_semantic_value::bound::{DomainKind, TemporalInterval, TemporalUpper, TimedInterval};
use filament_semantic_value::fairness::{
    FairnessConstraint, FairnessGranularity, FairnessKind, FairnessOperation,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

/// A name of one byte, or of `len` bytes at the site under test.
struct Sites {
    long: Option<usize>,
    len: usize,
}

impl Sites {
    fn short() -> Self {
        Self { long: None, len: 1 }
    }

    fn at(site: usize, len: usize) -> Self {
        Self {
            long: Some(site),
            len,
        }
    }

    fn name(&self, site: usize) -> String {
        "x".repeat(if self.long == Some(site) { self.len } else { 1 })
    }
}

/// The name sites of a clause.
const CLAUSE_SITES: usize = 9;
/// Two sites a body holds: a let name and a location owner.
const BODY_SITES: usize = 2;
/// Bodies of a clause node: one condition, four aggregate expressions, the
/// guard and one capture.
const BODIES: usize = 7;

fn node_key(name: &str) -> filament_exact::NodeKey {
    common::node_key("temporal", name, 0)
}

fn body(sites: &Sites, first: usize) -> CheckedBody {
    let (zero, one) = (construct::node_id(0), construct::node_id(1));
    let location = |function: String| {
        ExpressionLocation::at(ExpressionOwner::Body { function, index: 0 }, &[0, 1])
    };
    let literal = || NodeKind::Literal(CheckedLiteral(Value::Boolean(true)));
    let nodes = vec![
        construct::node(literal(), ValueType::Boolean, location("f".to_owned())),
        construct::node(literal(), ValueType::Boolean, location("g".to_owned())),
        construct::node(
            NodeKind::Let {
                slot: 0,
                name: sites.name(first),
                value: zero,
                body: one,
            },
            ValueType::Boolean,
            location(sites.name(first + 1)),
        ),
    ];
    construct::checked_body(construct::body_identity(), nodes).expect("a root")
}

fn slotted(sites: &Sites, index: usize) -> (CheckedBody, usize) {
    (body(sites, CLAUSE_SITES + index * BODY_SITES), index + 1)
}

fn timed(lower: i64, upper: Option<i64>) -> CheckedInterval {
    let (bounds, storage) = (common::bounds(), common::storage());
    CheckedInterval::Timed(
        match upper {
            Some(upper) => TimedInterval::new(
                common::rational(lower),
                true,
                common::rational(upper),
                false,
                &bounds,
                &storage,
            ),
            None => TimedInterval::unbounded(common::rational(lower), true, &bounds),
        }
        .expect("an interval"),
    )
}

/// Every owned shape of a clause: the formula and both interval kinds, the
/// claim maps, fairness, protocol fairness, aggregates with an exact level and
/// a duration window, and one name at each of the nine sites.
fn clause_of(
    sites: &Sites,
    captures: usize,
    nodes: usize,
    path: usize,
    protocols: usize,
) -> CheckedTemporalClause {
    let steps = TemporalInterval::new(1, TemporalUpper::Finite(4)).expect("an interval");
    let mut formula_nodes = vec![
        FormulaNode::Holds,
        FormulaNode::Unary {
            operator: UnaryTemporal::Always,
            interval: Some(CheckedInterval::Steps(steps)),
            operand: FormulaNodeId::from_arena_index(0),
        },
        FormulaNode::Unary {
            operator: UnaryTemporal::Eventually,
            interval: Some(timed(1, Some(9))),
            operand: FormulaNodeId::from_arena_index(1),
        },
        FormulaNode::Unary {
            operator: UnaryTemporal::Eventually,
            interval: Some(timed(2, None)),
            operand: FormulaNodeId::from_arena_index(2),
        },
    ];
    while formula_nodes.len() < nodes.max(4) {
        let operand = FormulaNodeId::from_arena_index(formula_nodes.len() - 1);
        formula_nodes.push(FormulaNode::Not(operand));
    }
    let root = FormulaNodeId::from_arena_index(formula_nodes.len() - 1);
    let arena = construct::checked_formula(formula_nodes, root);
    let declaring = common::effective("acme", "Model");
    let claim = construct::temporal_claim(
        BTreeMap::from([((0, vec![7; path]), DomainKind::Integer)]),
        true,
        vec![construct::population_domain(declaring.clone(), 1, Some(3))],
        BTreeSet::from([FairnessKind::Strong]),
        true,
    );
    let window =
        construct::duration_window(common::rational(1), common::rational(2), node_key("unit"));
    let aggregates = BTreeMap::from([
        (
            1,
            construct::checked_aggregate(
                AggregateKind::Quantile(common::rational(1)),
                AggregateWindow::Duration(Box::new(window)),
                2,
                ClockOp::Less,
            ),
        ),
        (
            2,
            construct::checked_aggregate(
                AggregateKind::Count,
                AggregateWindow::Positions { lower: 0, upper: 3 },
                1,
                ClockOp::Equal,
            ),
        ),
    ]);
    construct::checked_temporal_clause(
        sites.name(0),
        TemporalProfile::Timed,
        (sites.name(1), ValueType::Integer),
        sites.name(2),
        node_key("clock"),
        Some(5),
        arena,
        Activation::Each { guarded: true },
        Some((sites.name(3), ValueType::Boolean)),
        (0..captures)
            .map(|_| (sites.name(4), ValueType::Integer))
            .collect(),
        vec![FairnessConstraint::new(
            FairnessKind::Weak,
            FairnessOperation::new(declaring, sites.name(5)),
            FairnessGranularity::Each,
        )],
        (0..protocols)
            .map(|_| {
                construct::checked_protocol_fairness(
                    sites.name(6),
                    CheckedProtocolTarget::Branch {
                        parallel: ProtocolNodeId::new(0),
                        branch: sites.name(7),
                    },
                    FairnessKind::Strong,
                    FairnessGranularity::Whole,
                )
            })
            .collect(),
        claim,
        CaptureSite::Activations,
        aggregates,
        None,
        true,
        &common::bounds(),
        &common::storage(),
    )
    .expect("a temporal clause")
}

fn clause(sites: &Sites) -> CheckedTemporalClause {
    clause_of(sites, 1, 4, 1, 1)
}

fn conditions(sites: &Sites, first: usize) -> CheckedAggregateConditions {
    construct::checked_aggregate_conditions(
        Some(slotted(sites, first)),
        Some(slotted(sites, first + 1)),
        Some(slotted(sites, first + 2)),
        slotted(sites, first + 3),
    )
}

fn clause_node_of(sites: &Sites, conditions_count: usize) -> CheckedTemporalClauseNode {
    construct::checked_temporal_clause_node(
        clause(sites),
        node_key("node"),
        common::origin("claim", 1),
        node_key("over"),
        vec![node_key("a"), node_key("b")],
        (0..conditions_count)
            .map(|index| (index, slotted(sites, 0)))
            .collect(),
        BTreeMap::from([(0, conditions(sites, 1))]),
        Some(slotted(sites, 5)),
        vec![slotted(sites, 6)],
    )
}

fn clause_node(sites: &Sites) -> CheckedTemporalClauseNode {
    clause_node_of(sites, 1)
}

/// The sites of a clause node: the clause's and each body's.
const NODE_SITES: usize = CLAUSE_SITES + BODIES * BODY_SITES;

fn same_conditions(left: &CheckedAggregateConditions, right: &CheckedAggregateConditions) -> bool {
    format!("{left:?}") == format!("{right:?}")
}

fn same_node(left: &CheckedTemporalClauseNode, right: &CheckedTemporalClauseNode) -> bool {
    format!("{left:?}") == format!("{right:?}")
}

fn bound_of_clause(clause: &CheckedTemporalClause) -> u64 {
    let bounds = common::bounds();
    common::admitting_bound(|s| clause.checked_copy(&bounds, s))
}

fn bound_of_node(node: &CheckedTemporalClauseNode) -> u64 {
    let bounds = common::bounds();
    common::admitting_bound(|s| node.checked_copy(&bounds, s))
}

fn bound_of_conditions(conditions: &CheckedAggregateConditions) -> u64 {
    let bounds = common::bounds();
    common::admitting_bound(|s| conditions.checked_copy(&bounds, s))
}

#[trace("FR-020-AC-11")]
#[test]
fn copies_equal_their_sources_and_denial_retains_nothing() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let source = clause(&Sites::short());
    assert_eq!(source.checked_copy(&bounds, &storage).unwrap(), source);
    let aggregate = conditions(&Sites::short(), 0);
    assert!(same_conditions(
        &aggregate.checked_copy(&bounds, &storage).unwrap(),
        &aggregate
    ));
    let node = clause_node(&Sites::short());
    assert!(same_node(
        &node.checked_copy(&bounds, &storage).unwrap(),
        &node
    ));
    assert_eq!(storage.live(), 0);
    common::denied_until_it_fits(
        |s| source.checked_copy(&bounds, s),
        |copied| *copied == source,
    );
    common::denied_until_it_fits(
        |s| aggregate.checked_copy(&bounds, s),
        |copied| same_conditions(copied, &aggregate),
    );
    common::denied_until_it_fits(
        |s| node.checked_copy(&bounds, s),
        |copied| same_node(copied, &node),
    );
}

#[trace("FR-020-AC-11")]
#[test]
fn a_copy_keeps_its_kernel_numbers_after_the_call() {
    let bounds = common::bounds();
    let source = clause(&Sites::short());
    let storage = common::storage();
    let copied = source.checked_copy(&bounds, &storage).unwrap();
    assert!(
        storage.live() > 0,
        "the copied exact numbers keep their own leases while the copy lives"
    );
    drop(copied);
    assert_eq!(storage.live(), 0);
}

/// Every name site of `sites` raises the admitting bound by the bytes it
/// adds: the bound is the sum of what is held at once.
fn each_site_is_charged(sites: usize, bound: impl Fn(&Sites) -> u64) {
    const LEN: usize = 5000;
    let base = bound(&Sites::short());
    for site in 0..sites {
        let raised = bound(&Sites::at(site, LEN));
        assert!(
            raised >= base + (LEN as u64 - 1),
            "site {site} raised the bound from {base} to {raised}, by less than its {LEN} bytes"
        );
    }
}

#[trace("FR-020-AC-11")]
#[test]
fn a_clause_copy_holds_every_name_at_once() {
    each_site_is_charged(CLAUSE_SITES - 1, |sites| bound_of_clause(&clause(sites)));
}

#[trace("FR-020-AC-11")]
#[test]
fn a_node_copy_holds_every_name_and_body_at_once() {
    each_site_is_charged(NODE_SITES, |sites| bound_of_node(&clause_node(sites)));
}

#[trace("FR-020-AC-11")]
#[test]
fn an_aggregate_copy_holds_every_body_name_at_once() {
    each_site_is_charged(4 * BODY_SITES + CLAUSE_SITES, |sites| {
        bound_of_conditions(&conditions(sites, 0))
    });
}

/// `grown` adds `extra` elements to what `base` builds; the bound rises by at
/// least `each` bytes for every one.
fn growth_is_charged<T>(
    build: impl Fn(usize) -> T,
    bound: impl Fn(&T) -> u64,
    extra: usize,
    each: u64,
) {
    let (one, many) = (bound(&build(1)), bound(&build(1 + extra)));
    assert!(
        many >= one + extra as u64 * each,
        "{extra} more elements raised the bound from {one} to {many}, by less than {each} each"
    );
}

#[trace("FR-020-AC-11")]
#[test]
fn the_bound_grows_with_each_added_element() {
    const EXTRA: usize = 32;
    let long = Sites::at(4, 2000);
    growth_is_charged(
        |n| clause_of(&long, n, 4, 1, 1),
        bound_of_clause,
        EXTRA,
        2000,
    );
    let short = Sites::short();
    growth_is_charged(
        |n| clause_of(&short, 1, n + 3, 1, 1),
        bound_of_clause,
        EXTRA,
        std::mem::size_of::<FormulaNode>() as u64,
    );
    growth_is_charged(
        |n| clause_of(&short, 1, 4, n, 1),
        bound_of_clause,
        EXTRA,
        std::mem::size_of::<u32>() as u64,
    );
    let branch = Sites::at(7, 2000);
    growth_is_charged(
        |n| clause_of(&branch, 1, 4, 1, n),
        bound_of_clause,
        EXTRA,
        2000,
    );
    let body_names = Sites::at(CLAUSE_SITES, 2000);
    growth_is_charged(
        |n| clause_node_of(&body_names, n),
        bound_of_node,
        EXTRA,
        2000,
    );
}

#[trace("FR-020-AC-11")]
#[test]
fn a_cancelled_handle_is_the_observed_cause() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let cancel = filament_exact::Cancel::new();
        cancel.cancel(cause);
        let bounds = common::bounds_with(&cancel);
        let storage = common::storage();
        let stopped = Stop::Cancelled { cause };
        let short = Sites::short();
        assert_eq!(
            clause(&short).checked_copy(&bounds, &storage).unwrap_err(),
            stopped
        );
        assert_eq!(
            conditions(&short, 0)
                .checked_copy(&bounds, &storage)
                .unwrap_err(),
            stopped
        );
        assert_eq!(
            clause_node(&short)
                .checked_copy(&bounds, &storage)
                .unwrap_err(),
            stopped
        );
        assert_eq!(storage.live(), 0);
    }
}
