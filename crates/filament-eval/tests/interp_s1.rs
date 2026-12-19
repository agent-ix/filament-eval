// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! The S1 node set through the scheduler: depth, evaluation order, short
//! circuit, live occurrences and stop locations.

#[path = "support/term.rs"]
mod term;

use std::num::NonZeroU64;

use filament_checked::node::{Arithmetic, Connective, IntegerDivisionOperator};
use filament_eval::{FamilyOutcome, StopAtStep};
use filament_exact::{
    Cancel, CancelCause, DivisionProfile, Outcome, SemanticStop, Stop, Value, ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{
    bounds, bounds_with, call, call_with, completed_int, count_function, exec, function, int, key,
    on_small_stack, Body, Package,
};

/// `count(100000)` on a 512 KiB thread completes with 100000, and a stop
/// injected part-way through the run stops it as cancelled. No depth bound
/// exists to refuse it.
#[test]
#[trace("FR-015-AC-2")]
fn count_100000_on_512kib_completes_and_stops_when_cancelled() {
    on_small_stack(|| {
        let package = Package::new(vec![count_function(key(1), 1_000_000)]);
        let result = call(&package, &key(1), vec![int(100_000)]);
        let evaluation = result.expect("count(100000) runs");
        assert_eq!(completed_int(&evaluation), Some(term::big(100_000)));

        let b = bounds();
        let mut e = exec(&b).stopping_at(StopAtStep {
            step: NonZeroU64::new(50_000).unwrap(),
            cause: CancelCause::Requested,
        });
        let result = call_with(&package, &key(1), vec![int(100_000)], &mut e);
        let evaluation = result.expect("a stop is a result");
        assert!(
            matches!(
                &evaluation.outcome,
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled {
                    cause: CancelCause::Requested
                }))
            ),
            "expected a cancelled stop, got {evaluation:?}"
        );
    });
}

/// A run whose cancellation handle is tripped before it starts stops as
/// cancelled.
#[test]
#[trace("FR-015-AC-2")]
fn a_cancelled_run_stops_cancelled() {
    let package = Package::new(vec![count_function(key(1), 10)]);
    let cancel = Cancel::new();
    let b = bounds_with(cancel.clone());
    cancel.cancel(CancelCause::Requested);
    let mut e = exec(&b);
    let result = call_with(&package, &key(1), vec![int(5)], &mut e);
    match result {
        Ok(evaluation) => assert!(
            matches!(
                &evaluation.outcome,
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { .. }))
            ),
            "expected a cancelled stop, got {evaluation:?}"
        ),
        Err(filament_eval::CallFailure::Cancelled(CancelCause::Requested)) => {}
        Err(other) => panic!("expected cancellation, got {other:?}"),
    }
}

/// `pair(first, second)` is applied to `(7 div 2, -3)`: the arguments are
/// evaluated and bound in order, so `3 - (-3) = 6`.
fn two_argument_call_value() {
    let mut pair = Body::new();
    let a = pair.local(0, ValueType::Integer);
    let b = pair.local(1, ValueType::Integer);
    pair.arithmetic(Arithmetic::Subtract, a, b);
    let pair = function(
        key(2),
        "pair",
        vec![ValueType::Integer, ValueType::Integer],
        ValueType::Integer,
        pair.finish(),
    );
    let mut root = Body::new();
    let seven = root.int(7);
    let two = root.int(2);
    let quotient = root.division(
        IntegerDivisionOperator::Div,
        DivisionProfile::Truncating,
        seven,
        two,
    );
    let three = root.int(3);
    let negated = root.negate(three);
    root.call(1, vec![quotient, negated]);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    let package = Package::new(vec![root, pair]);
    let result = call(&package, &key(1), Vec::new());
    // 7 div 2 = 3; -3; 3 - (-3) = 6.
    assert_eq!(completed_int(&result.expect("runs")), Some(term::big(6)));
}

/// `1 div 0`, which is undefined if it is ever evaluated.
fn undefined_division(body: &mut Body) -> filament_checked::node::NodeId {
    let one = body.int(1);
    let zero = body.int(0);
    body.division(
        IntegerDivisionOperator::Div,
        DivisionProfile::Truncating,
        one,
        zero,
    )
}

fn short_circuit_skips_right_operand() {
    // `false and (1 div 0 = 0)`: the right operand is undefined, so it is
    // skipped when the result is decided.
    let mut root = Body::new();
    let left = root.boolean(false);
    let divided = undefined_division(&mut root);
    let zero = root.int(0);
    let right = root.equal(divided, zero);
    root.connective(Connective::And, left, right);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Boolean,
        root.finish(),
    );
    let package = Package::new(vec![root]);
    let result = call(&package, &key(1), Vec::new());
    assert!(matches!(
        result.expect("runs").outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(false)))
    ));

    // `if true then 1 else 1 div 0`: the untaken branch is not evaluated.
    let mut root = Body::new();
    let condition = root.boolean(true);
    let then = root.int(1);
    let otherwise = undefined_division(&mut root);
    root.if_(condition, then, otherwise);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    let package = Package::new(vec![root]);
    let result = call(&package, &key(1), Vec::new());
    assert_eq!(completed_int(&result.expect("runs")), Some(term::big(1)));

    // A true left operand of `and` still evaluates the right.
    let mut root = Body::new();
    let left = root.boolean(true);
    let right = root.boolean(true);
    root.connective(Connective::And, left, right);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Boolean,
        root.finish(),
    );
    let package = Package::new(vec![root]);
    let result = call(&package, &key(1), Vec::new());
    assert!(matches!(
        result.expect("runs").outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));

    // A true left operand evaluates the right even when it is undefined.
    let mut root = Body::new();
    let left = root.boolean(true);
    let divided = undefined_division(&mut root);
    let zero = root.int(0);
    let right = root.equal(divided, zero);
    root.connective(Connective::And, left, right);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Boolean,
        root.finish(),
    );
    let package = Package::new(vec![root]);
    let result = call(&package, &key(1), Vec::new());
    assert!(matches!(
        result.expect("runs").outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(_))))
    ));
}

/// A chain `top() -> mid() -> leaf() = 1` holds three frames of one
/// occurrence each (no arguments) at its deepest, so its peak is 3.
fn nested_call_peak_live_occurrences() {
    let chain = |name: &str, identity, callee: Option<usize>| {
        let mut body = Body::new();
        match callee {
            Some(function) => {
                body.call(function, Vec::new());
            }
            None => {
                body.int(1);
            }
        }
        function(
            identity,
            name,
            Vec::new(),
            ValueType::Integer,
            body.finish(),
        )
    };
    let package = Package::new(vec![
        chain("top", key(1), Some(1)),
        chain("mid", key(2), Some(2)),
        chain("leaf", key(3), None),
    ]);
    let result = call(&package, &key(1), Vec::new());
    let evaluation = result.expect("runs");
    assert_eq!(completed_int(&evaluation), Some(term::big(1)));
    assert_eq!(evaluation.peak_live_occurrences, 3);
}

/// `top -> mid -> leaf`, where `leaf` is `1 div 0`: the undefined result is
/// located at the division node in `leaf`'s body, with two callers above it.
fn child_stop_location_and_depth() {
    let mut leaf = Body::new();
    let one = leaf.int(1);
    let zero = leaf.int(0);
    let division = leaf.division(
        IntegerDivisionOperator::Div,
        DivisionProfile::Truncating,
        one,
        zero,
    );
    let division_index = division.index();
    let leaf = function(
        key(3),
        "leaf",
        Vec::new(),
        ValueType::Integer,
        leaf.finish(),
    );
    let caller = |identity, name: &str, callee| {
        let mut body = Body::new();
        body.call(callee, Vec::new());
        function(
            identity,
            name,
            Vec::new(),
            ValueType::Integer,
            body.finish(),
        )
    };
    let package = Package::new(vec![
        caller(key(1), "top", 1),
        caller(key(2), "mid", 2),
        leaf,
    ]);
    let result = call(&package, &key(1), Vec::new());
    let evaluation = result.expect("an undefined result is an evaluation");
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(_))))
    ));
    assert_eq!(
        evaluation.location,
        Some(ExpressionLocation::at(
            ExpressionOwner::Expression,
            &[division_index]
        ))
    );
    assert_eq!(evaluation.stop.as_ref().expect("a stop record").depth, 2);
}
#[test]
#[trace("FR-015-AC-3")]
fn argument_order_and_short_circuit_values() {
    two_argument_call_value();
    short_circuit_skips_right_operand();
}

#[test]
#[trace("FR-015-AC-4")]
fn live_occurrences_and_stop_location() {
    nested_call_peak_live_occurrences();
    child_stop_location_and_depth();
}
