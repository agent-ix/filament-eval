// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integer `mod` under the kernel's Euclidean law (FR-147, FR-403).
//!
//! The caller supplies the session's shared accounting cursor and the fixed
//! continuation descriptor for each successor stream ordinal.

use filament_exact::accounting_v2::EventDescriptor;
use filament_exact::{DivisionV2Error, Integer, IntegerDomain};
use ix_trace_rs::implements;

/// Evaluate Euclidean `mod` through the caller's one accounting cursor.
#[implements("FR-403-AC-2")]
pub fn modulo(
    dividend: &Integer,
    divisor: &Integer,
    domain: &IntegerDomain,
    cursor: &mut filament_exact::accounting_v2::Cursor<'_>,
    next_pending: impl FnMut(u64) -> EventDescriptor,
) -> Result<Integer, DivisionV2Error> {
    filament_exact::evaluate_integer_modulo_v2(dividend, divisor, domain, cursor, next_pending)
}
