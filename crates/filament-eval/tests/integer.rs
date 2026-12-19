// SPDX-License-Identifier: AGPL-3.0-or-later
//! `modulo` uses the caller's shared Cursor (FR-403-AC-2).

use filament_eval::accounting::{route_event, Account};
use filament_exact::accounting_v2::{Cursor, EventDescriptor, EventKind};
use filament_exact::{DivisionV2Error, Integer, IntegerDomain, ScalarLimits};
use ix_trace_rs::trace;

fn account(work_units: u64) -> Account {
    let limit = u64::MAX / 2;
    Account::new(
        ScalarLimits {
            integer_bits: limit,
            decimal_digits: limit,
            scale_expansion: limit,
            text_input_bytes: limit,
            text_scalars: limit,
            normalized_scalars: limit,
            unit_edges: limit,
            value_occurrences: limit,
            work_units,
            result_units: limit,
            projection_bytes: 0,
        },
        route_event(EventKind::Span, 1, 0),
    )
    .expect("the route descriptor is valid")
}

fn next_pending(ordinal: u64) -> EventDescriptor {
    route_event(EventKind::Span, 1, ordinal)
}

#[trace("FR-403-AC-2")]
#[test]
fn modulo_returns_the_euclidean_remainder_through_the_cursor() {
    let (dividend, divisor) = (Integer::from(-7_i64), Integer::from(2_i64));
    let mut account = account(1_000);
    let mut cursor: Cursor<'_> = account.cursor();

    let result = filament_eval::modulo(
        &dividend,
        &divisor,
        &IntegerDomain::Mathematical,
        &mut cursor,
        next_pending,
    );

    assert_eq!(result, Ok(Integer::from(1_i64)));
}

#[trace("FR-403-AC-2")]
#[test]
fn modulo_preserves_a_cursor_denial_as_a_typed_error() {
    let mut account = account(0);
    let mut cursor = account.cursor();

    let result = filament_eval::modulo(
        &Integer::from(1_i64),
        &Integer::from(2_i64),
        &IntegerDomain::Mathematical,
        &mut cursor,
        next_pending,
    );

    assert!(matches!(result, Err(DivisionV2Error::Preflight(_))));
}
