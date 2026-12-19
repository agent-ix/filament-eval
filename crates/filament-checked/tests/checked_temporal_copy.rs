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
const CLAUSE_SITES: usize = 8;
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

/// How many of each repeated part a clause has.
#[derive(Clone, Copy)]
struct Shape {
    captures: usize,
    nodes: usize,
    path: usize,
    protocols: usize,
    domains: usize,
    counts: usize,
    windows: usize,
    fairness: usize,
    populations: usize,
    claim_fairness: usize,
}

impl Shape {
    const ONE: Self = Self {
        captures: 1,
        nodes: 4,
        path: 1,
        protocols: 1,
        domains: 1,
        counts: 0,
        windows: 0,
        fairness: 1,
        populations: 1,
        claim_fairness: 1,
    };
}

/// Every owned shape of a clause: the formula and both interval kinds, the
/// claim maps, fairness, protocol fairness, aggregates with an exact level and
/// a duration window, and one name at each of the eight sites.
fn clause_shaped(sites: &Sites, shape: &Shape) -> CheckedTemporalClause {
    let Shape {
        captures,
        nodes,
        path,
        protocols,
        domains,
        counts,
        windows,
        fairness,
        populations,
        claim_fairness,
    } = *shape;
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
        (0..domains)
            .map(|index| ((index, vec![7; path]), DomainKind::Integer))
            .collect(),
        true,
        (0..populations)
            .map(|index| construct::population_domain(declaring.clone(), index, Some(3)))
            .collect(),
        [FairnessKind::Weak, FairnessKind::Strong]
            .into_iter()
            .take(claim_fairness)
            .collect::<BTreeSet<_>>(),
        true,
    );
    let window =
        construct::duration_window(common::rational(1), common::rational(2), node_key("unit"));
    let mut aggregates = BTreeMap::from([
        (
            1,
            construct::checked_aggregate(
                AggregateKind::Quantile(common::rational(1)),
                AggregateWindow::Duration(Box::new(window)),
                2,
                ClockOp::Less,
            ),
        ),
        (2, count_aggregate()),
    ]);
    for index in 0..counts {
        aggregates.insert(10 + index, count_aggregate());
    }
    for index in 0..windows {
        let window =
            construct::duration_window(common::rational(1), common::rational(2), node_key("unit"));
        aggregates.insert(
            1000 + index,
            construct::checked_aggregate(
                AggregateKind::Count,
                AggregateWindow::Duration(Box::new(window)),
                1,
                ClockOp::Equal,
            ),
        );
    }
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
        (0..fairness)
            .map(|_| {
                FairnessConstraint::new(
                    FairnessKind::Weak,
                    FairnessOperation::new(declaring.clone(), sites.name(5)),
                    FairnessGranularity::Each,
                )
            })
            .collect(),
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

fn count_aggregate() -> filament_checked::model::temporal::CheckedAggregate {
    construct::checked_aggregate(
        AggregateKind::Count,
        AggregateWindow::Positions { lower: 0, upper: 3 },
        1,
        ClockOp::Equal,
    )
}

fn clause(sites: &Sites) -> CheckedTemporalClause {
    clause_shaped(sites, &Shape::ONE)
}

fn conditions(sites: &Sites, first: usize) -> CheckedAggregateConditions {
    construct::checked_aggregate_conditions(
        Some(slotted(sites, first)),
        Some(slotted(sites, first + 1)),
        Some(slotted(sites, first + 2)),
        slotted(sites, first + 3),
    )
}

fn clause_node_of(
    sites: &Sites,
    conditions_count: usize,
    keys: usize,
    captures: usize,
) -> CheckedTemporalClauseNode {
    construct::checked_temporal_clause_node(
        clause(sites),
        node_key("node"),
        common::origin("claim", 1),
        node_key("over"),
        (0..keys).map(|_| node_key("a")).collect(),
        (0..conditions_count)
            .map(|index| (index, slotted(sites, 0)))
            .collect(),
        BTreeMap::from([(0, conditions(sites, 1))]),
        Some(slotted(sites, 5)),
        (0..captures).map(|_| slotted(sites, 6)).collect(),
    )
}

fn clause_node(sites: &Sites) -> CheckedTemporalClauseNode {
    clause_node_of(sites, 1, 2, 1)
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

/// Every name site of `sites` raises the admitting bound by the bytes it
/// adds: the bound is the sum of what is held at once. The kernel's transient
/// scratch while it copies a value after the last name raises the base bound
/// by up to `TRANSIENT` bytes, far below one unreserved name.
fn each_site_is_charged(sites: std::ops::Range<usize>, bound: impl Fn(&Sites) -> u64) {
    const LEN: usize = 5000;
    const TRANSIENT: u64 = 512;
    let base = bound(&Sites::short());
    for site in sites {
        let raised = bound(&Sites::at(site, LEN));
        assert!(
            raised + TRANSIENT >= base + LEN as u64,
            "site {site} raised the bound from {base} to {raised}, by less than its {LEN} bytes"
        );
    }
}

#[trace("FR-020-AC-11")]
#[test]
fn a_clause_copy_holds_every_name_at_once() {
    each_site_is_charged(0..CLAUSE_SITES, |sites| bound_of_clause(&clause(sites)));
}

#[trace("FR-020-AC-11")]
#[test]
fn a_node_copy_holds_every_name_and_body_at_once() {
    each_site_is_charged(0..NODE_SITES, |sites| bound_of_node(&clause_node(sites)));
}

#[trace("FR-020-AC-11")]
#[test]
fn an_aggregate_copy_holds_every_body_name_at_once() {
    each_site_is_charged(CLAUSE_SITES..CLAUSE_SITES + 4 * BODY_SITES, |sites| {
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
    use filament_checked::model::population::PopulationDomain;
    use filament_checked::model::protocol::CheckedProtocolFairness;
    use filament_checked::model::temporal::{CheckedAggregate, DurationWindow};
    use filament_exact::NodeKey;
    use std::mem::size_of;
    const EXTRA: usize = 32;
    let (long, short) = (Sites::at(4, 2000), Sites::short());
    let shaped = |sites: &Sites, shape: Shape| clause_shaped(sites, &shape);
    growth_is_charged(
        |n| {
            shaped(
                &long,
                Shape {
                    captures: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        (2000 + size_of::<(String, ValueType)>()) as u64,
    );
    growth_is_charged(
        |n| {
            shaped(
                &short,
                Shape {
                    nodes: n + 3,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        size_of::<FormulaNode>() as u64,
    );
    growth_is_charged(
        |n| {
            shaped(
                &short,
                Shape {
                    path: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        size_of::<u32>() as u64,
    );
    // The entries are built in a vector and then moved into a map, so both
    // are held at once.
    growth_is_charged(
        |n| {
            shaped(
                &short,
                Shape {
                    domains: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        2 * size_of::<((usize, Vec<u32>), DomainKind)>() as u64,
    );
    growth_is_charged(
        |n| {
            shaped(
                &short,
                Shape {
                    counts: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        2 * size_of::<(usize, CheckedAggregate)>() as u64,
    );
    growth_is_charged(
        |n| {
            shaped(
                &short,
                Shape {
                    windows: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        (2 * size_of::<(usize, CheckedAggregate)>() + size_of::<DurationWindow>()) as u64,
    );
    let branch = Sites::at(7, 2000);
    growth_is_charged(
        |n| {
            shaped(
                &branch,
                Shape {
                    protocols: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        (2000 + size_of::<CheckedProtocolFairness>()) as u64,
    );
    let fairness = Sites::at(5, 2000);
    growth_is_charged(
        |n| {
            shaped(
                &fairness,
                Shape {
                    fairness: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        (2000 + size_of::<FairnessConstraint>()) as u64,
    );
    growth_is_charged(
        |n| {
            shaped(
                &short,
                Shape {
                    populations: n,
                    ..Shape::ONE
                },
            )
        },
        bound_of_clause,
        EXTRA,
        size_of::<PopulationDomain>() as u64,
    );
    // The claim's fairness set has two possible members; an empty set and a
    // set of one differ by the map node it needs for the member.
    let claim_bound = |claim_fairness: usize| {
        bound_of_clause(&shaped(
            &short,
            Shape {
                claim_fairness,
                ..Shape::ONE
            },
        ))
    };
    assert!(
        claim_bound(1) >= claim_bound(0) + size_of::<FairnessKind>() as u64,
        "a member of the claim's fairness set raises the bound by its slot"
    );
    let body_names = Sites::at(CLAUSE_SITES, 2000);
    growth_is_charged(
        |n| clause_node_of(&body_names, n, 2, 1),
        bound_of_node,
        EXTRA,
        2000,
    );
    growth_is_charged(
        |n| clause_node_of(&short, 1, n, 1),
        bound_of_node,
        EXTRA,
        size_of::<NodeKey>() as u64,
    );
}

/// A body of one node that owns no bytes of its own.
fn minimal_body() -> CheckedBody {
    let node = construct::node(
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
        ValueType::Boolean,
        ExpressionLocation::at(ExpressionOwner::Expression, &[0]),
    );
    construct::checked_body(construct::body_identity(), vec![node]).expect("a root")
}

#[trace("FR-020-AC-11")]
#[test]
fn the_bound_grows_with_each_added_condition() {
    use std::mem::size_of;
    const EXTRA: usize = 32;
    type Entry = (usize, (CheckedBody, usize));
    let node = |n: usize| {
        construct::checked_temporal_clause_node(
            clause(&Sites::short()),
            node_key("node"),
            common::origin("claim", 1),
            node_key("over"),
            vec![],
            (0..n).map(|index| (index, (minimal_body(), 1))).collect(),
            BTreeMap::new(),
            None,
            vec![],
        )
    };
    // Each condition is a vector entry and a map entry held together, and a
    // body of one node.
    growth_is_charged(
        node,
        bound_of_node,
        EXTRA,
        (2 * size_of::<Entry>() + size_of::<filament_checked::node::Node>()) as u64,
    );
    let captures = |n: usize| {
        construct::checked_temporal_clause_node(
            clause(&Sites::short()),
            node_key("node"),
            common::origin("claim", 1),
            node_key("over"),
            vec![],
            BTreeMap::new(),
            BTreeMap::new(),
            None,
            (0..n).map(|_| (minimal_body(), 1)).collect(),
        )
    };
    // Each capture is a vector slot and a body of one node.
    growth_is_charged(
        captures,
        bound_of_node,
        EXTRA,
        (size_of::<(CheckedBody, usize)>() + size_of::<filament_checked::node::Node>()) as u64,
    );
    let aggregates = |n: usize| {
        construct::checked_temporal_clause_node(
            clause(&Sites::short()),
            node_key("node"),
            common::origin("claim", 1),
            node_key("over"),
            vec![],
            BTreeMap::new(),
            (0..n)
                .map(|index| {
                    let body = || (minimal_body(), 1);
                    (
                        index,
                        construct::checked_aggregate_conditions(None, None, None, body()),
                    )
                })
                .collect(),
            None,
            vec![],
        )
    };
    growth_is_charged(
        aggregates,
        bound_of_node,
        EXTRA,
        (2 * size_of::<(usize, CheckedAggregateConditions)>()
            + size_of::<filament_checked::node::Node>()) as u64,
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
