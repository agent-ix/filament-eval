// SPDX-License-Identifier: AGPL-3.0-or-later
//! The aggregate terms, property forms and capture reads of a checked
//! temporal clause (FR-400, "What a moved record offers").
#![cfg(all(feature = "construct", feature = "test-support"))]

mod common;

use std::collections::BTreeMap;

use filament_checked::construct;
use filament_checked::model::protocol::ProtocolNodeId;
use filament_checked::model::task::ClockOp;
use filament_checked::model::temporal::{
    Activation, AggregateKind, AggregateWindow, BinaryTemporal, CaptureSite, CheckedAggregate,
    CheckedAggregateConditions, CheckedFormula, CheckedInterval, CheckedTemporalClause,
    CheckedTemporalClauseNode, FormulaNode, FormulaNodeId, TemporalProfile, TimedPropertyForm,
    UnaryTemporal,
};
use filament_checked::model::timed::ClockId;
use filament_checked::node::{CheckedLiteral, NodeId, StepIdentityField};
use filament_checked::{CheckedBody, NodeKind};
use filament_exact::{Integer, NodeKey, Rational, Value, ValueType};
use filament_semantic_value::bound::TimedInterval;
use filament_semantic_value::declaration::{EqualityOperand, EqualityOperator, TypeEnvironment};
use filament_semantic_value::enumeration::EnumMemberIndex;
use filament_semantic_value::fairness::PropertyForm;
use ix_trace_rs::trace;

fn key(name: &str) -> NodeKey {
    common::node_key("temporal", name, 0)
}

fn rational(value: i64) -> Rational {
    Rational::from_parts(
        &Integer::from(value),
        &Integer::from(1_i64),
        &common::bounds(),
        &common::storage(),
    )
    .expect("a rational")
}

struct Clause {
    profile: TemporalProfile,
    formula: Vec<FormulaNode>,
    activation: Activation,
    trigger: bool,
    captures: usize,
    aggregates: BTreeMap<usize, CheckedAggregate>,
    property_form: Option<PropertyForm>,
    time_bound: bool,
}

impl Default for Clause {
    fn default() -> Self {
        Self {
            profile: TemporalProfile::InfiniteTrace,
            formula: vec![FormulaNode::Constant(true)],
            activation: Activation::Each { guarded: false },
            trigger: false,
            captures: 0,
            aggregates: BTreeMap::new(),
            property_form: None,
            time_bound: false,
        }
    }
}

impl Clause {
    fn build(self) -> CheckedTemporalClause {
        let formula: CheckedFormula =
            construct::checked_formula(self.formula, FormulaNodeId::from_arena_index(0));
        construct::checked_temporal_clause(
            "c".to_owned(),
            self.profile,
            ("item".to_owned(), ValueType::Integer),
            "clock".to_owned(),
            key("clock-binding"),
            None,
            formula,
            self.activation,
            self.trigger
                .then(|| ("trigger".to_owned(), ValueType::Boolean)),
            (0..self.captures)
                .map(|index| (format!("capture{index}"), ValueType::Boolean))
                .collect(),
            vec![],
            vec![],
            construct::temporal_claim(BTreeMap::new(), true, vec![], Default::default(), true),
            CaptureSite::Activations,
            self.aggregates,
            self.property_form,
            self.time_bound,
            &common::bounds(),
            &common::storage(),
        )
        .expect("a temporal clause")
    }
}

fn node_of(
    clause: Clause,
    conditions: Vec<(usize, CheckedBody)>,
    aggregates: Vec<(usize, CheckedAggregateConditions)>,
) -> CheckedTemporalClauseNode {
    construct::checked_temporal_clause_node(
        clause.build(),
        key("clause"),
        common::origin("claim", 0),
        key("over"),
        vec![],
        conditions
            .into_iter()
            .map(|(atom, body)| (atom, (body, 4)))
            .collect(),
        aggregates.into_iter().collect(),
        None,
        vec![],
    )
}

fn local(slot: usize) -> CheckedBody {
    CheckedBody::from_nodes(vec![(NodeKind::Local(slot), ValueType::Boolean)])
}

fn constant() -> CheckedBody {
    CheckedBody::from_nodes(vec![(
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
        ValueType::Boolean,
    )])
}

fn step() -> NodeKind<NodeId> {
    construct::step_read(StepIdentityField::Effect, 0, ProtocolNodeId::new(1))
}

/// `left <operator> right` over two leaf operands.
fn compare(
    operator: EqualityOperator,
    left: NodeKind<NodeId>,
    right: NodeKind<NodeId>,
) -> CheckedBody {
    let equality = TypeEnvironment::default()
        .check_equality(
            operator,
            EqualityOperand::typed(ValueType::Boolean),
            EqualityOperand::typed(ValueType::Boolean),
            &EnumMemberIndex::default(),
            &common::bounds(),
            &common::storage(),
        )
        .expect("two Booleans compare");
    CheckedBody::from_nodes(vec![
        (left, ValueType::Boolean),
        (right, ValueType::Boolean),
        (
            NodeKind::Equality(
                operator,
                std::sync::Arc::new(equality),
                CheckedBody::id_at(0),
                CheckedBody::id_at(1),
            ),
            ValueType::Boolean,
        ),
    ])
}

#[trace("FR-400-AC-44")]
#[test]
fn a_temporal_clause_returns_each_aggregate_term() {
    let positions = construct::checked_aggregate(
        AggregateKind::Count,
        AggregateWindow::Positions { lower: 1, upper: 4 },
        2,
        ClockOp::Less,
    );
    let duration = construct::checked_aggregate(
        AggregateKind::Quantile(rational(1)),
        AggregateWindow::Duration(Box::new(construct::duration_window(
            rational(2),
            rational(9),
            key("second"),
        ))),
        1,
        ClockOp::GreaterOrEqual,
    );
    let clause = Clause {
        aggregates: BTreeMap::from([(1, positions), (3, duration)]),
        ..Clause::default()
    }
    .build();
    let [(first, count), (second, quantile)] = clause.aggregates().iter().collect::<Vec<_>>()[..]
    else {
        panic!("two aggregate terms");
    };
    assert_eq!((*first, *second), (1, 3));
    assert_eq!(count.kind(), &AggregateKind::Count);
    assert_eq!(
        count.window(),
        &AggregateWindow::Positions { lower: 1, upper: 4 }
    );
    assert_eq!(count.min_count(), 2);
    assert_eq!(count.comparison(), ClockOp::Less);
    assert_eq!(quantile.kind(), &AggregateKind::Quantile(rational(1)));
    assert_eq!(quantile.min_count(), 1);
    assert_eq!(quantile.comparison(), ClockOp::GreaterOrEqual);
    let AggregateWindow::Duration(window) = quantile.window() else {
        panic!("a duration window");
    };
    assert_eq!(window.lower(), &rational(2));
    assert_eq!(window.upper(), &rational(9));
    assert_eq!(window.unit(), &key("second"));
}

#[trace("FR-400-AC-45")]
#[test]
fn a_temporal_clause_returns_its_property_form() {
    for form in [
        Some(PropertyForm::Safety),
        Some(PropertyForm::Liveness),
        None,
    ] {
        let clause = Clause {
            property_form: form,
            ..Clause::default()
        }
        .build();
        assert_eq!(clause.property_form(), form);
    }
}

fn within(upper: i64) -> Option<CheckedInterval> {
    Some(CheckedInterval::Timed(
        TimedInterval::new(
            rational(0),
            true,
            rational(upper),
            true,
            &common::bounds(),
            &common::storage(),
        )
        .expect("an interval"),
    ))
}

fn unary(
    operator: UnaryTemporal,
    interval: Option<CheckedInterval>,
    operand: usize,
) -> FormulaNode {
    FormulaNode::Unary {
        operator,
        interval,
        operand: FormulaNodeId::from_arena_index(operand),
    }
}

#[trace("FR-400-AC-46")]
#[test]
fn a_timed_clause_returns_the_form_of_its_formula_and_activation() {
    let at = FormulaNodeId::from_arena_index;
    let invariant = || vec![unary(UnaryTemporal::Always, None, 1), FormulaNode::Holds];
    let windows = || {
        vec![
            FormulaNode::Binary {
                operator: BinaryTemporal::Until,
                interval: within(2),
                left: at(1),
                right: at(2),
            },
            FormulaNode::Holds,
            unary(UnaryTemporal::Eventually, within(3), 3),
            FormulaNode::Holds,
        ]
    };
    let safety = || {
        vec![
            unary(UnaryTemporal::Always, None, 1),
            FormulaNode::Not(at(2)),
            FormulaNode::Holds,
        ]
    };
    let liveness = || {
        vec![
            unary(UnaryTemporal::Eventually, None, 1),
            FormulaNode::Holds,
        ]
    };
    let clause = |formula: Vec<FormulaNode>, activation, time_bound| {
        Clause {
            profile: TemporalProfile::Timed,
            formula,
            activation,
            time_bound,
            ..Clause::default()
        }
        .build()
    };
    let each = Activation::Each { guarded: false };
    assert_eq!(
        clause(invariant(), each, true).timed_form(),
        Some(&TimedPropertyForm::TimedInvariant)
    );
    assert_eq!(
        clause(windows(), Activation::Origin, true).timed_form(),
        Some(&TimedPropertyForm::BoundedWindow {
            horizon: rational(5)
        })
    );
    // Off the origin the same bounded formula is classified by fragment.
    assert_eq!(
        clause(windows(), each, true).timed_form(),
        Some(&TimedPropertyForm::TimedSafety)
    );
    assert_eq!(
        clause(safety(), each, true).timed_form(),
        Some(&TimedPropertyForm::TimedSafety)
    );
    assert_eq!(
        clause(liveness(), each, true).timed_form(),
        Some(&TimedPropertyForm::TimedLiveness)
    );
    assert_eq!(clause(invariant(), each, false).timed_form(), None);
}

#[trace("FR-400-AC-47")]
#[test]
fn clock_constraints_and_window_aggregates_carry_one_comparison() {
    for op in [
        ClockOp::Less,
        ClockOp::LessOrEqual,
        ClockOp::Equal,
        ClockOp::GreaterOrEqual,
        ClockOp::Greater,
    ] {
        let constraint = construct::checked_clock_constraint(
            ClockId::from_index(0),
            vec![],
            vec![],
            None,
            op,
            rational(1),
            None,
        );
        let aggregate = construct::checked_aggregate(
            AggregateKind::Count,
            AggregateWindow::Positions { lower: 0, upper: 1 },
            1,
            constraint.op(),
        );
        assert_eq!(aggregate.comparison(), op);
    }
}

fn aggregate_reading(part: usize, slot: usize) -> CheckedAggregateConditions {
    let body = |index| {
        if index == part {
            local(slot)
        } else {
            constant()
        }
    };
    construct::checked_aggregate_conditions(
        Some((body(0), 4)),
        Some((body(1), 4)),
        Some((body(2), 4)),
        (body(3), 4),
    )
}

#[trace("FR-400-AC-48")]
#[test]
fn an_atom_reads_captures_through_its_condition_or_aggregate_expressions() {
    let atom = FormulaNodeId::from_arena_index;
    // With a trigger binder the two captures take slots 2 and 3.
    let node = node_of(
        Clause {
            trigger: true,
            captures: 2,
            ..Clause::default()
        },
        vec![(0, local(2)), (1, local(1)), (2, local(4))],
        (0..4)
            .map(|part| (3 + part, aggregate_reading(part, 3)))
            .chain([(7, aggregate_reading(0, 1))])
            .collect(),
    );
    let reading: Vec<bool> = (0..9)
        .map(|index| node.atom_reads_captures(atom(index)))
        .collect();
    assert_eq!(
        reading,
        [true, false, false, true, true, true, true, false, false]
    );
    // Without one, the first capture takes slot 1.
    let node = node_of(
        Clause {
            captures: 1,
            ..Clause::default()
        },
        vec![(0, local(1)), (1, local(0))],
        vec![],
    );
    assert!(node.atom_reads_captures(atom(0)));
    assert!(!node.atom_reads_captures(atom(1)));
}

#[trace("FR-400-AC-49")]
#[test]
fn captured_reads_are_the_captures_the_holds_conditions_read() {
    let clause = || Clause {
        trigger: true,
        captures: 3,
        ..Clause::default()
    };
    let node = node_of(
        clause(),
        vec![(0, local(4)), (1, local(3)), (2, local(4)), (3, local(1))],
        vec![(4, aggregate_reading(0, 2))],
    );
    assert_eq!(node.captured_reads(), [1, 2]);
    assert_eq!(node.captured_read(), Some(1));
    let node = node_of(clause(), vec![(0, local(0))], vec![]);
    assert!(node.captured_reads().is_empty());
    assert_eq!(node.captured_read(), None);
}

#[trace("FR-400-AC-50")]
#[test]
fn a_capture_compared_only_with_step_identities_is_dead() {
    use EqualityOperator::{Equal, NotEqual};
    let dead = |conditions: Vec<CheckedBody>| {
        node_of(
            Clause {
                captures: 2,
                ..Clause::default()
            },
            conditions.into_iter().enumerate().collect(),
            vec![],
        )
        .dead_capture_reads()
    };
    let first = || NodeKind::Local(1);
    let second = || NodeKind::Local(2);
    assert_eq!(
        dead(vec![
            compare(Equal, first(), step()),
            compare(NotEqual, step(), second()),
        ]),
        [0, 1]
    );
    // One other read keeps a capture out.
    assert_eq!(
        dead(vec![
            compare(Equal, first(), step()),
            compare(Equal, second(), step()),
            local(1),
        ]),
        [1]
    );
    // Two captures compared with each other, and a comparison with a value
    // that reads no step identity.
    assert!(dead(vec![compare(Equal, first(), second())]).is_empty());
    assert!(dead(vec![compare(
        Equal,
        first(),
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true)))
    )])
    .is_empty());
}
