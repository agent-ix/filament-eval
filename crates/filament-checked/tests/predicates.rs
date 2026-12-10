// SPDX-License-Identifier: AGPL-3.0-or-later
//! The probabilistic claim predicate and the records read as a
//! `StatePredicate` (FR-400, "What a moved record offers").
#![cfg(all(feature = "construct", feature = "test-support"))]

use std::fmt::Write as _;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::probabilistic::CheckedPredicate;
use filament_checked::model::state_graph::{PackagePredicate, StatePredicate};
use filament_checked::model::task::ClockOp;
use filament_checked::model::timed::{CheckedClockConstraint, ClockId};
use filament_checked::node::CheckedLiteral;
use filament_checked::{CheckedBody, NodeKind};
use filament_exact::{
    EffectiveId, Integer, NodeKey, OriginalDeclarationKey, PathSegment, Rational, Value, ValueType,
};
use filament_semantic_value::location::OperationClauseKind;
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::trace;

fn node(name: &str) -> NodeKey {
    NodeKey::new("predicates", vec![PathSegment::Text(name.into())], 0).expect("a node key")
}

fn claim() -> OccurrenceKey {
    OccurrenceKey::new(
        node("claim"),
        filament_exact::Origin::new(filament_exact::Role::new("claim"), 0),
    )
}

fn body() -> CheckedBody {
    CheckedBody::from_nodes(vec![(
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
        ValueType::Boolean,
    )])
}

fn constraint(bound: u64) -> CheckedClockConstraint {
    construct::checked_clock_constraint(
        ClockId::from_index(0),
        vec![],
        vec![],
        None,
        ClockOp::LessOrEqual,
        Rational::from_integer(Integer::from(bound)),
        None,
    )
}

fn source(slots: usize) -> CheckedPredicate {
    construct::checked_probabilistic_predicate(Some(body()), None, slots)
}

fn package() -> CheckedPredicate {
    construct::checked_probabilistic_predicate(None, Some((claim(), node("predicate"))), 3)
}

fn clocked() -> CheckedPredicate {
    construct::checked_clocked_predicate(
        2,
        vec![
            construct::claim_clock_part(Some(source(1)), vec![constraint(1), constraint(2)]),
            construct::claim_clock_part(None, vec![]),
            construct::claim_clock_part(Some(package()), vec![constraint(3)]),
        ],
    )
}

#[trace("FR-400-AC-36")]
#[test]
fn only_a_package_predicate_returns_a_claim_occurrence() {
    assert_eq!(package().package_claim(), Some(&claim()));
    assert_eq!(source(1).package_claim(), None);
    assert_eq!(clocked().package_claim(), None);
}

#[trace("FR-400-AC-37")]
#[test]
fn a_clock_reading_predicate_returns_its_parts_in_order() {
    let predicate = clocked();
    assert!(predicate.reads_clock());
    assert!(predicate.body().is_none());
    assert!(predicate.package_node().is_none());
    let [first, second, third] = predicate.clock_parts().expect("clock parts") else {
        panic!("three parts");
    };
    assert_eq!(first.data(), Some(&source(1)));
    assert_eq!(first.clocks(), [constraint(1), constraint(2)]);
    assert_eq!(second.data(), None);
    assert!(second.clocks().is_empty());
    assert_eq!(third.data(), Some(&package()));
    assert_eq!(third.clocks(), [constraint(3)]);
    assert!(source(1).clock_parts().is_none());
    assert!(!package().reads_clock());
    // A clone holds each data predicate in its own part.
    assert_eq!(predicate.clone(), predicate);
}

/// The nest's records with derived `Debug`, as the independent oracle.
mod derived {
    use super::*;

    #[derive(Debug)]
    #[allow(dead_code)]
    pub struct CheckedPredicate {
        pub body: Option<CheckedBody>,
        pub package_claim: Option<OccurrenceKey>,
        pub package_node: Option<NodeKey>,
        pub slots: usize,
        pub clock: Option<Vec<ClaimClockPart>>,
    }

    #[derive(Debug)]
    #[allow(dead_code)]
    pub struct ClaimClockPart {
        pub data: Option<Box<CheckedPredicate>>,
        pub clocks: Vec<CheckedClockConstraint>,
    }

    pub fn of(predicate: &super::CheckedPredicate) -> CheckedPredicate {
        CheckedPredicate {
            body: predicate.body().cloned(),
            package_claim: predicate.package_claim().cloned(),
            package_node: predicate.package_node().cloned(),
            slots: predicate.slots(),
            clock: predicate.clock_parts().map(|parts| {
                parts
                    .iter()
                    .map(|part| ClaimClockPart {
                        data: part.data().map(|data| Box::new(of(data))),
                        clocks: part.clocks().to_vec(),
                    })
                    .collect()
            }),
        }
    }
}

#[trace("FR-400-AC-38")]
#[test]
fn predicate_debug_text_is_the_derived_text() {
    let nested = construct::checked_clocked_predicate(
        4,
        vec![construct::claim_clock_part(Some(clocked()), vec![])],
    );
    let empty = construct::checked_clocked_predicate(0, vec![]);
    for predicate in [source(1), package(), empty, clocked(), nested] {
        let oracle = derived::of(&predicate);
        assert_eq!(format!("{predicate:?}"), format!("{oracle:?}"));
        assert_eq!(format!("{predicate:#?}"), format!("{oracle:#?}"));
    }
}

/// A nest of `depth` clock-reading predicates over a source predicate with
/// `deepest` slots.
fn nest(depth: usize, deepest: usize) -> CheckedPredicate {
    (0..depth).fold(source(deepest), |inner, level| {
        let data = construct::claim_clock_part(Some(inner), vec![]);
        let empty = construct::claim_clock_part(None, vec![]);
        let parts = if level % 2 == 0 {
            vec![empty, data]
        } else {
            vec![data, empty]
        };
        construct::checked_clocked_predicate(2, parts)
    })
}

struct Count(usize);

impl std::fmt::Write for Count {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0 += usize::from(text == "CheckedPredicate");
        Ok(())
    }
}

#[trace("FR-400-AC-38")]
#[test]
fn a_deep_predicate_nest_clones_compares_formats_and_drops() {
    const DEPTH: usize = 100_000;
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let predicate = nest(DEPTH, 1);
            let copy = predicate.clone();
            assert!(predicate == copy);
            assert!(predicate != nest(DEPTH, 9));
            let mut count = Count(0);
            write!(count, "{copy:?}").expect("a counting sink");
            assert_eq!(count.0, DEPTH + 1);
            drop((predicate, copy));
        })
        .expect("a thread")
        .join()
        .expect("the nest is walked from the heap");
}

#[trace("FR-400-AC-41")]
#[test]
fn a_claim_predicate_answers_as_a_state_predicate() {
    let package = package();
    let read: &dyn StatePredicate = &package;
    assert!(read.body().is_none());
    assert_eq!(read.package_claim(), Some(&claim()));
    assert_eq!(read.package_predicate_node(), Some(&node("predicate")));
    assert_eq!(read.slots(), 3);
    let source = source(5);
    let read: &dyn StatePredicate = &source;
    assert!(matches!(
        read.body().map(|root| root.kind()),
        Some(NodeKind::Literal(_))
    ));
    assert_eq!(read.package_claim(), None);
    assert_eq!(read.package_predicate_node(), None);
    assert_eq!(read.slots(), 5);
}

#[trace("FR-400-AC-42")]
#[test]
fn an_operation_clause_answers_as_a_state_predicate() {
    let clause = construct::checked_operation_clause(
        DeclarationKey {
            package: "test/orders".to_owned(),
            node: "advance".to_owned(),
        },
        EffectiveId::new(None, OriginalDeclarationKey::new("test/orders", "Order")),
        "advance".to_owned(),
        OperationClauseKind::Requires,
        0,
        vec![],
        body(),
        construct::observations(vec![]),
        6,
        false,
    );
    let read: &dyn StatePredicate = &clause;
    assert!(read.body().is_some());
    assert_eq!(read.slots(), 6);
    assert_eq!(read.package_claim(), None);
    assert_eq!(read.package_predicate_node(), None);
    assert!(read.package_expression().is_none());
}

#[trace("FR-400-AC-43")]
#[test]
fn a_timed_predicate_answers_as_a_state_predicate() {
    let expression: PackagePredicate =
        construct::package_predicate(node("guard"), 2, vec![node("binder")], None, None);
    let package =
        construct::checked_timed_predicate(vec![], None, Some(expression.clone()), false, 2);
    let read: &dyn StatePredicate = &package;
    assert!(read.body().is_none());
    assert_eq!(
        read.package_expression().map(PackagePredicate::node),
        Some(expression.node())
    );
    assert_eq!(read.slots(), 2);
    let source = construct::checked_timed_predicate(vec![], Some(body()), None, true, 4);
    let read: &dyn StatePredicate = &source;
    assert!(read.body().is_some());
    assert!(read.package_expression().is_none());
    assert_eq!(read.slots(), 4);
}

#[derive(Debug)]
#[allow(dead_code, reason = "read by the derived Debug oracle")]
struct PriorCheckedPredicate<'a> {
    body: Option<&'a CheckedBody>,
    package_claim: Option<&'a OccurrenceKey>,
    package_node: Option<&'a NodeKey>,
    slots: usize,
    clock: Option<Vec<PriorClaimClockPart<'a>>>,
}

#[derive(Debug)]
#[allow(dead_code, reason = "read by the derived Debug oracle")]
struct PriorClaimClockPart<'a> {
    data: Option<Box<PriorCheckedPredicate<'a>>>,
    clocks: &'a [CheckedClockConstraint],
}

fn prior(predicate: &CheckedPredicate) -> PriorCheckedPredicate<'_> {
    PriorCheckedPredicate {
        body: predicate.body(),
        package_claim: predicate.package_claim(),
        package_node: predicate.package_node(),
        slots: predicate.slots(),
        clock: predicate.clock_parts().map(|parts| {
            parts
                .iter()
                .map(|part| PriorClaimClockPart {
                    data: part.data().map(|data| Box::new(prior(data))),
                    clocks: part.clocks(),
                })
                .collect()
        }),
    }
}

#[trace("FR-400-AC-38")]
#[test]
fn a_shallow_predicate_formats_as_derive_does() {
    for predicate in [
        source(26),
        package(),
        nest(3, 26),
        construct::checked_clocked_predicate(2, vec![]),
    ] {
        let prior = prior(&predicate);
        let expected = |text: String| text.replace("Prior", "");
        assert_eq!(format!("{predicate:?}"), expected(format!("{prior:?}")));
        assert_eq!(format!("{predicate:#?}"), expected(format!("{prior:#?}")));
        assert_eq!(format!("{predicate:#x?}"), expected(format!("{prior:#x?}")));
        assert_eq!(format!("{predicate:#X?}"), expected(format!("{prior:#X?}")));
    }
}
