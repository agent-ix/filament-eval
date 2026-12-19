// SPDX-License-Identifier: AGPL-3.0-or-later
//! `modulo` resolves at its `filament-eval` path and returns what the kernel
//! returns (FR-403-AC-2).

mod support;

use filament_exact::{Integer, IntegerDomain, Outcome};

#[test]
fn modulo_returns_the_kernel_value() {
    let domain = IntegerDomain::Mathematical;
    let (dividend, divisor) = (Integer::from(-7_i64), Integer::from(2_i64));

    let bounds = support::bounds();
    let exec = support::exec(&bounds);
    let through_eval = filament_eval::modulo(&dividend, &divisor, &domain, &exec);
    let through_kernel = filament_exact::modulo(
        &dividend,
        &divisor,
        &domain,
        &bounds,
        &support::workspace(),
    );

    assert_eq!(through_eval, through_kernel);
    assert_eq!(through_eval, Outcome::Completed(Integer::from(1_i64)));
}
