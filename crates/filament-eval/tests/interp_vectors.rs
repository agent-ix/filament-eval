// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! The fourteen signed integer vectors under the truncating division law.

#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, IntegerDivisionOperator};
use filament_exact::DivisionProfile;
use ix_trace_rs::trace;
use term::{completed_int, evaluate, expression, Body, Package};

use IntegerDivisionOperator::{Div, Mod, Rem};

#[derive(Clone, Copy)]
enum Vector {
    Division(IntegerDivisionOperator, i64, i64),
    Arithmetic(Arithmetic, i64, i64),
    Negate(i64),
}

fn run(vector: Vector, profile: DivisionProfile) -> filament_exact::Integer {
    let mut body = Body::new();
    match vector {
        Vector::Division(operator, left, right) => {
            let left = body.int(left);
            let right = body.int(right);
            body.division(operator, profile, left, right);
        }
        Vector::Arithmetic(operator, left, right) => {
            let left = body.int(left);
            let right = body.int(right);
            body.arithmetic(operator, left, right);
        }
        Vector::Negate(operand) => {
            let operand = body.int(operand);
            body.negate(operand);
        }
    }
    let package = Package::new(Vec::new());
    let (result, _) = evaluate(
        &package,
        expression(Vec::new(), body.finish()),
        Vec::new(),
        10_000,
    );
    completed_int(&result.expect("a vector evaluates")).expect("a vector completes with an integer")
}

/// The expressions in TC-069's order with their values, each derived by hand
/// under the truncating law: the quotient rounds toward zero and the
/// remainder takes the dividend's sign, so `a = b * q + r` with `|r| < |b|`.
///
/// - `7 div 3`: 7 = 3 * 2 + 1, so 2.
/// - `-7 div 3`: toward zero from -2.33, so -2; `-7 rem 3 = -7 - 3 * -2 = -1`.
/// - `7 div -3`: -2.33 toward zero, so -2; `7 rem -3 = 7 - (-3) * -2 = 1`.
/// - `-7 div -3`: 2.33 toward zero, so 2; `-7 rem -3 = -7 - (-3) * 2 = -1`.
/// - `0 div -3 = 0` and `0 rem -3 = 0`.
const VECTORS: [(Vector, i64); 14] = [
    (Vector::Division(Div, 7, 3), 2),
    (Vector::Division(Div, -7, 3), -2),
    (Vector::Division(Div, 7, -3), -2),
    (Vector::Division(Div, -7, -3), 2),
    (Vector::Division(Rem, 7, 3), 1),
    (Vector::Division(Rem, -7, 3), -1),
    (Vector::Division(Rem, 7, -3), 1),
    (Vector::Division(Rem, -7, -3), -1),
    (Vector::Division(Div, 0, -3), 0),
    (Vector::Division(Rem, 0, -3), 0),
    (Vector::Arithmetic(Arithmetic::Add, 4, 6), 10),
    (Vector::Arithmetic(Arithmetic::Subtract, -4, 6), -10),
    (Vector::Arithmetic(Arithmetic::Multiply, -2, 5), -10),
    (Vector::Negate(-10), 10),
];

#[test]
#[trace("FR-015-AC-1")]
fn integer_vectors_truncating_fourteen() {
    for (index, (vector, expected)) in VECTORS.into_iter().enumerate() {
        assert_eq!(
            run(vector, DivisionProfile::Truncating),
            expected.into(),
            "vector {} of TC-069",
            index + 1
        );
    }
}

/// `mod` is the Euclidean remainder whatever law `div` and `rem` select, so
/// its result is never negative: `-7 = 3 * -3 + 2`, `7 = -3 * -2 + 1` and
/// `-7 = -3 * 3 + 2`.
#[test]
#[trace("FR-015-AC-1")]
fn modulo_is_euclidean_under_every_law() {
    for profile in [
        DivisionProfile::Truncating,
        DivisionProfile::Floor,
        DivisionProfile::Euclidean,
    ] {
        for (left, right, expected) in [(7_i64, 3_i64, 1_i64), (-7, 3, 2), (7, -3, 1), (-7, -3, 2)]
        {
            assert_eq!(
                run(Vector::Division(Mod, left, right), profile),
                expected.into()
            );
        }
    }
}
