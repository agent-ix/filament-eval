// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! The S1 node set through the scheduler: depth, evaluation order, short
//! circuit, live occurrences and stop locations.

#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, Connective, IntegerDivisionOperator};
use filament_eval::FamilyOutcome;
use filament_exact::{
    Cancel, CancelCause, DivisionProfile, Needed, Outcome, PhysicalStop, SemanticStop, Stop,
    StorageClass, Value, ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{
    Body, Package, bounds, bounds_with, call, call_with, completed_int, count_function, exec,
    function, int, key, on_small_stack,
};

/// `count(depth)` with `pending_bytes` of pending storage; the result and the
/// pending bytes still live afterwards.
fn count_under(
    package: &Package,
    depth: u64,
    pending_bytes: u64,
) -> (
    Result<filament_eval::Evaluation, filament_eval::CallFailure>,
    u64,
) {
    let b = bounds();
    let mut e = filament_eval::Exec::new(
        &b,
        &term::NO_ORIGINS,
        filament_eval::StorageLimits {
            pending_bytes,
            ..filament_eval::StorageLimits::default()
        },
    );
    let result = call_with(package, &key(1), vec![int(depth as i64)], &mut e);
    (result, e.pending().live())
}

fn completes_with(
    result: &Result<filament_eval::Evaluation, filament_eval::CallFailure>,
    depth: i64,
) -> bool {
    matches!(result, Ok(evaluation) if completed_int(evaluation) == Some(term::big(depth)))
}

/// `count(100000)` on a 512 KiB thread completes with 100000: no depth bound
/// exists to refuse it. Under a pending-storage limit at its measured need it
/// completes, and one byte below the need it stops with a pending-storage
/// `WorkspaceLimit` that names `bound + 1`.
#[test]
#[trace("FR-015-AC-2")]
fn count_100000_on_512kib_completes_and_stops_one_byte_below_its_pending_need() {
    on_small_stack(|| {
        let package = Package::new(vec![count_function(key(1), 1_000_000)]);
        let result = call(&package, &key(1), vec![int(100_000)]);
        let evaluation = result.expect("count(100000) runs");
        assert_eq!(completed_int(&evaluation), Some(term::big(100_000)));

        // The least bound under which `count(depth)` completes, by bisection.
        let measure = |depth: u64| {
            let completes =
                |bytes: u64| completes_with(&count_under(&package, depth, bytes).0, depth as i64);
            let (mut low, mut high) = (0_u64, 1_u64 << 32);
            assert!(completes(high), "completes when roomy");
            while low < high {
                let middle = low + (high - low) / 2;
                if completes(middle) {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
            low
        };
        // Every frame holds the same storage, so the need of the 100000-deep
        // run follows from two shallow measurements; both bounds around it
        // are then checked on the real run.
        let (shallow, deeper) = (measure(100), measure(200));
        let per_frame = (deeper - shallow) / 100;
        assert!(per_frame > 0, "each suspended frame holds pending storage");
        let need = shallow + per_frame * (100_000 - 100);

        let (at, live) = count_under(&package, 100_000, need);
        assert!(
            completes_with(&at, 100_000),
            "completes at the need {need}: {at:?}"
        );
        assert_eq!(live, 0, "no live bytes after completion");

        let (below, live) = count_under(&package, 100_000, need - 1);
        let stopped = below.expect("a denial is an evaluation");
        assert!(
            matches!(
                &stopped.outcome,
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Physical(
                    PhysicalStop::WorkspaceLimit {
                        class: StorageClass::Pending,
                        bound,
                        requested: Needed::Exact(requested),
                    }
                ))) if *bound == need - 1 && *requested == need
            ),
            "expected a pending-storage stop one byte below {need}, got {stopped:?}"
        );
        assert!(stopped.location.is_some(), "the denial is located");
        assert_eq!(live, 0, "no live bytes after the stop");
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
    assert_eq!(
        evaluation
            .stop
            .as_ref()
            .expect("a stop record")
            .call_stack
            .len()
            .saturating_sub(1),
        2
    );
}

/// `pair(1 div 0, 2 div 0)`: both arguments are undefined at different nodes,
/// and the stop is at the first argument's division, which is evaluated before
/// the second. Evaluating right to left would stop at the second.
fn first_undefined_argument_stops_first() {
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
    let first = undefined_division(&mut root);
    let two = root.int(2);
    let zero = root.int(0);
    let second = root.division(
        IntegerDivisionOperator::Div,
        DivisionProfile::Truncating,
        two,
        zero,
    );
    assert_ne!(first.index(), second.index());
    let first_index = first.index();
    root.call(1, vec![first, second]);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    let package = Package::new(vec![root, pair]);
    let evaluation = call(&package, &key(1), Vec::new()).expect("an undefined result");
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(_))))
    ));
    assert_eq!(
        evaluation.location,
        Some(ExpressionLocation::at(
            ExpressionOwner::Expression,
            &[first_index]
        )),
        "the first argument's division is the node that stopped"
    );
}

#[test]
#[trace("FR-015-AC-3")]
fn argument_order_and_short_circuit_values() {
    two_argument_call_value();
    first_undefined_argument_stops_first();
    short_circuit_skips_right_operand();
}

#[test]
#[trace("FR-015-AC-4")]
fn live_occurrences_and_stop_location() {
    nested_call_peak_live_occurrences();
    child_stop_location_and_depth();
}
