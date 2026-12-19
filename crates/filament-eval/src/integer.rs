// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integer `mod` under the kernel's Euclidean law (FR-147, FR-403).
//!
//! Both evaluators call [`modulo`] here, so the operation has one definition.
//! It carries the kernel [`Outcome`] straight through.

use filament_exact::{Integer, IntegerDomain, Outcome};

use crate::exec::Exec;

/// Evaluate `mod`: always the Euclidean remainder, independent of any
/// selected `div`/`rem` law. Only the result must lie in `domain`.
pub fn modulo(
    dividend: &Integer,
    divisor: &Integer,
    domain: &IntegerDomain,
    exec: &Exec<'_>,
) -> Outcome<Integer> {
    filament_exact::modulo(
        dividend,
        divisor,
        domain,
        exec.bounds(),
        exec.builder(),
    )
}
