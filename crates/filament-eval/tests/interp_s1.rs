// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! The S1 node set through the scheduler: depth, charge order, short circuit,
//! live occurrences and stop locations.

#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, Connective, IntegerDivisionOperator};
use filament_eval::FamilyOutcome;
use filament_exact::{ChargePoint, DivisionProfile, LimitKind, Outcome, ValueType};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{
    call, completed_int, count_function, function, int, key, on_small_stack, points, Body, Package,
};

const FC: ChargePoint = ChargePoint::FunctionCall;

/// `count(100000)` on a 512 KiB thread completes with 100000 at the measured
/// spend `w`, stops incomplete on `work_units` at `w - 1`, and completes
/// again at `w`. No depth bound exists to refuse it: only fuel limits it.
#[test]
#[trace("FR-015-AC-2")]
fn count_100000_on_512kib_w_wminus1_w() {
    on_small_stack(|| {
        let package = Package::new(vec![count_function(key(1), 1_000_000)]);
        let (result, meter) = call(&package, &key(1), vec![int(100_000)], u64::MAX / 2);
        let evaluation = result.expect("count(100000) runs");
        assert_eq!(completed_int(&evaluation), Some(term::big(100_000)));
        let spend = meter.consumed(LimitKind::WorkUnits);
        assert!(
            spend > 100_000,
            "each of the 100001 applications spends fuel"
        );

        let (result, _) = call(&package, &key(1), vec![int(100_000)], spend - 1);
        let evaluation = result.expect("a denied charge is an incomplete result");
        let FamilyOutcome::Evaluated(Outcome::Incomplete(incomplete)) = &evaluation.outcome else {
            panic!("expected incomplete at w - 1, got {evaluation:?}");
        };
        assert_eq!(incomplete.limit_kind, LimitKind::WorkUnits);

        let (result, _) = call(&package, &key(1), vec![int(100_000)], spend);
        assert_eq!(
            completed_int(&result.expect("w is enough")),
            Some(term::big(100_000))
        );
    });
}

/// `pair(first, second)` is applied to `(7 div 2, -3)`: the first argument's
/// charges (`integer-division.*`) precede the second's (`integer-arithmetic.*`),
/// and both precede the `function.call` of `pair` itself.
fn two_argument_call_order() {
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
    let (result, meter) = call(&package, &key(1), Vec::new(), 10_000);
    // 7 div 2 = 3; -3; 3 - (-3) = 6.
    assert_eq!(completed_int(&result.expect("runs")), Some(term::big(6)));
    let points = points(&meter);
    let position = |wanted: fn(&ChargePoint) -> bool, from: usize| {
        from + points[from..]
            .iter()
            .position(wanted)
            .expect("point present")
    };
    let root_call = position(|point| *point == FC, 0);
    assert_eq!(root_call, 0, "the root application is charged first");
    let division = position(
        |point| matches!(point, ChargePoint::IntegerDivisionOperands),
        1,
    );
    let negation = position(
        |point| matches!(point, ChargePoint::IntegerArithmeticOperands),
        1,
    );
    let pair_call = position(|point| *point == FC, 1);
    assert!(division < negation, "the first argument is evaluated first");
    assert!(
        negation < pair_call,
        "arguments precede the callee's call charge"
    );
    assert_eq!(points.iter().filter(|point| **point == FC).count(), 2);
}

fn short_circuit_skips_right_operand_charges() {
    // `false and (count(2) = 0)`: only the Boolean retention of the decided
    // result is charged, none of the right operand's calls.
    let mut root = Body::new();
    let left = root.boolean(false);
    let two = root.int(2);
    let applied = root.call(1, vec![two]);
    let zero = root.int(0);
    let right = root.equal(applied, zero);
    root.connective(Connective::And, left, right);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Boolean,
        root.finish(),
    );
    let package = Package::new(vec![root, term::count_function_at(key(2), 10, 1)]);
    let (result, meter) = call(&package, &key(1), Vec::new(), 10_000);
    assert!(matches!(
        result.expect("runs").outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(filament_exact::Value::Boolean(false)))
    ));
    assert_eq!(points(&meter), vec![FC, ChargePoint::BooleanResultRetain]);

    // `if true then 1 else count(5)`: the untaken branch charges nothing.
    let mut root = Body::new();
    let condition = root.boolean(true);
    let then = root.int(1);
    let five = root.int(5);
    let otherwise = root.call(1, vec![five]);
    root.if_(condition, then, otherwise);
    let root = function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    let package = Package::new(vec![root, term::count_function_at(key(2), 10, 1)]);
    let (result, meter) = call(&package, &key(1), Vec::new(), 10_000);
    assert_eq!(completed_int(&result.expect("runs")), Some(term::big(1)));
    assert_eq!(points(&meter), vec![FC]);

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
    let (_, meter) = call(&package, &key(1), Vec::new(), 10_000);
    assert_eq!(points(&meter), vec![FC, ChargePoint::BooleanResultRetain]);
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
    let (result, _) = call(&package, &key(1), Vec::new(), 10_000);
    let evaluation = result.expect("runs");
    assert_eq!(completed_int(&evaluation), Some(term::big(1)));
    assert_eq!(evaluation.peak_live_occurrences, 3);
}

/// `top -> mid -> leaf`, where `leaf` is `1 div 0`: the undefined result is
/// located at the division node in `leaf`'s body, with two callers above it.
fn child_stop_location_and_frame_depth() {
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
    let (result, _) = call(&package, &key(1), Vec::new(), 10_000);
    let evaluation = result.expect("an undefined result is an evaluation");
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Undefined(_))
    ));
    assert_eq!(
        evaluation.location,
        Some(ExpressionLocation::at(
            ExpressionOwner::Expression,
            &[division_index]
        ))
    );
    assert_eq!(evaluation.frame_depth, 2);
}

#[test]
#[trace("FR-015-AC-3")]
fn charges_per_application_order_and_short_circuit() {
    // Four `function.call` charges for `count(3)`.
    let package = Package::new(vec![count_function(key(1), 1_000_000)]);
    let (result, meter) = call(&package, &key(1), vec![int(3)], 10_000);
    assert_eq!(completed_int(&result.expect("runs")), Some(term::big(3)));
    assert_eq!(
        points(&meter).iter().filter(|point| **point == FC).count(),
        4
    );
    two_argument_call_order();
    short_circuit_skips_right_operand_charges();
}

#[test]
#[trace("FR-015-AC-4")]
fn live_occurrences_and_stop_location() {
    nested_call_peak_live_occurrences();
    child_stop_location_and_frame_depth();
}
