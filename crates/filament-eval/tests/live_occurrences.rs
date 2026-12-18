// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-011 (TC-003): the session's live-occurrence limit.

mod support;

use filament_eval::{
    accounting::{route_event, Account, AccountingStop},
    Admission, CallFailure, Progress, SessionLimits, DEFAULT_LIVE_OCCURRENCES,
};
use filament_exact::accounting_v2::{EventDescriptor, EventKind, EventLocus};
use filament_exact::{
    form_collection_v2, CollectionKind, CollectionType, Integer, Location, Origin, PathSegment,
    ScalarLimits, Value, ValueType,
};
use ix_trace_rs::trace;
use support::{
    completed_int, count, host_a, host_b, int, int_signature, repeat, spent, Counts, Echo,
    Expression, Finish, Relay, Sequence, Toy,
};

/// `count(DEEP)` makes DEEP + 1 = 600,001 calls; their frames (two
/// occurrences each) pass the default limit of 1,048,576 at the 524,289th call.
const DEEP: u64 = 600_000;

fn limit(live_occurrences: u64) -> SessionLimits {
    SessionLimits {
        live_occurrences,
        held: 0,
    }
}

/// Assert the session stopped at the paid call's live-occurrence gate.
fn assert_stopped(
    failure: &CallFailure,
    limit: u64,
    consumed: u64,
    next_charge: u64,
) -> &EventDescriptor {
    let CallFailure::Accounting(stop) = failure else {
        panic!("expected an accounting stop: {failure:?}");
    };
    let AccountingStop::LiveOccurrences {
        event,
        limit: bound,
        consumed: held,
        next,
        paid,
        ..
    } = stop.as_ref()
    else {
        panic!("expected a live-occurrence stop: {stop:?}");
    };
    assert_eq!(*bound, limit);
    assert_eq!(*held, consumed);
    assert_eq!(*next, Integer::from(next_charge));
    assert_eq!(event.kind, EventKind::FunctionCall);
    assert_eq!(
        paid.consumed(filament_exact::LimitKind::WorkUnits),
        Some(event.stream_ordinal + 1)
    );
    event
}

/// A sequence of four Booleans: `occ` 1 + 4 = 5.
fn occ_five() -> Value {
    let limit = u64::MAX / 2;
    let mut account = Account::new(
        ScalarLimits {
            integer_bits: limit,
            decimal_digits: limit,
            scale_expansion: limit,
            text_input_bytes: limit,
            text_scalars: limit,
            normalized_scalars: limit,
            unit_edges: limit,
            value_occurrences: limit,
            work_units: 10_000,
            result_units: limit,
            projection_bytes: 0,
        },
        route_event(EventKind::Span, 1, 0),
    )
    .expect("valid accounting stream");
    let mut cursor = account.cursor();
    let location = Location::new(
        filament_exact::NodeKey::new(
            "live-occurrences-test",
            vec![PathSegment::Text("occ_five".into())],
            1,
        )
        .expect("the test location key is valid"),
        Origin::new("expression".into(), 0),
    );
    form_collection_v2(
        &CollectionType::new(CollectionKind::Sequence, ValueType::Boolean, None),
        vec![Value::Boolean(true); 4],
        &mut cursor,
        &location,
        |ordinal| route_event(EventKind::Span, 1, ordinal),
    )
    .expect("typed sequence")
    .completed()
    .expect("sequence formation")
}

#[trace("TC-003", "FR-011-AC-1")]
#[test]
fn a_deep_recursion_stops_at_the_default_live_occurrence_limit() {
    assert_eq!(DEFAULT_LIVE_OCCURRENCES, 1_048_576);
    assert_eq!(SessionLimits::default(), limit(1_048_576));

    let mut registry = support::registry(Toy::default());
    let mut unlimited_account = support::call_account(u64::MAX, &count());
    let mut unlimited = unlimited_account.cursor();
    let evaluation = registry
        .begin_call(
            count(),
            vec![int(DEEP)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut unlimited,
        )
        .expect("admitted call")
        .run()
        .expect_err("the live limit stops application");
    let event = assert_stopped(&evaluation, 1_048_576, 1_048_576, 2);
    // The 524,289th call applies COUNT to DEEP - 524,288 at its request site.
    assert_eq!(
        event.locus,
        EventLocus::Checked(support::call_location(&count()))
    );
    assert_eq!(event.stream_ordinal, 524_288);
    assert_eq!(
        spent(&unlimited),
        524_289,
        "the stopped call's charge stays spent"
    );

    let mut shallow_account = support::call_account(u64::MAX, &count());

    let mut shallow = shallow_account.cursor();
    let done = registry
        .begin_call(
            count(),
            vec![int(1_000)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut shallow,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&done), Some(1_000));
    assert_eq!(done.peak_live_occurrences, 2_002);
}

#[trace("TC-003", "FR-011-AC-2")]
#[test]
fn a_raised_limit_completes_and_zero_stops_the_root_call() {
    let mut registry = support::registry(Toy::default());
    let mut raised_account = support::call_account(u64::MAX, &count());
    let mut raised = raised_account.cursor();
    let done = registry
        .begin_call(
            count(),
            vec![int(DEEP)],
            limit(4_000_000),
            &(),
            support::origins(),
            &mut raised,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&done), Some(DEEP));
    assert_eq!(done.peak_live_occurrences, 1_200_002);

    let toy = Toy::default();
    let binds = toy.binds();
    let mut registry = support::registry(toy);
    let mut fuel_account = support::call_account(u64::MAX, &count());
    let mut fuel = fuel_account.cursor();
    let evaluation = registry
        .begin_call(
            count(),
            vec![int(1)],
            limit(0),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect_err("the root live limit stops application");
    let event = assert_stopped(&evaluation, 0, 0, 2);
    assert_eq!(
        event.locus,
        EventLocus::Checked(support::call_location(&count()))
    );
    assert_eq!(spent(&fuel), 1, "the root call's charge stays spent");
    assert!(
        binds.lock().expect("bind log").is_empty(),
        "nothing is bound"
    );
}

#[trace("TC-003", "FR-011-AC-3")]
#[test]
fn returned_frames_leave_the_count() {
    let mut registry = support::registry(Toy::default());
    let mut fuel_account = support::call_account(u64::MAX, &repeat());
    let mut fuel = fuel_account.cursor();
    let interpreted = registry
        .begin_call(
            repeat(),
            vec![int(10)],
            limit(4),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&interpreted), Some(10));
    assert_eq!(interpreted.peak_live_occurrences, 4);
    assert_eq!(spent(&fuel), 11, "the root and ten sequential calls");

    // A host-body caller and host-body callees count as interpreted ones do.
    let mut registry = support::registry(Toy::default());
    assert_eq!(
        registry.register(
            host_a(),
            &int_signature(),
            Sequence {
                target: host_b(),
                times: 10,
            },
        ),
        Admission::Accepted
    );
    assert_eq!(
        registry.register(host_b(), &int_signature(), Echo),
        Admission::Accepted
    );
    let mut fuel_account = support::call_account(u64::MAX, &host_a());
    let mut fuel = fuel_account.cursor();
    let hosted = registry
        .begin_call(
            host_a(),
            vec![int(0)],
            limit(4),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&hosted), Some(10));
    assert_eq!(hosted.peak_live_occurrences, 4);

    let mut fuel_account = support::call_account(u64::MAX, &host_b());

    let mut fuel = fuel_account.cursor();
    let host_root = registry
        .begin_call(
            host_b(),
            vec![int(7)],
            limit(1),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect_err("the host live limit stops application");
    assert_stopped(&host_root, 1, 0, 2);
}

#[trace("TC-003", "FR-011-AC-4")]
#[test]
fn argument_occurrences_and_expression_roots_count() {
    let argument = occ_five();
    assert_eq!(argument.occ(), Integer::from(5_u64));

    let mut registry = support::registry(Toy::default());
    let mut fuel_account = support::call_account(u64::MAX, &count());
    let mut fuel = fuel_account.cursor();
    let fits = registry
        .begin_call(
            count(),
            vec![argument.clone()],
            limit(6),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(fits.peak_live_occurrences, 6);

    let mut fuel_account = support::call_account(u64::MAX, &count());

    let mut fuel = fuel_account.cursor();
    let over = registry
        .begin_call(
            count(),
            vec![argument],
            limit(5),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call")
        .run()
        .expect_err("the root live limit stops application");
    assert_stopped(&over, 5, 0, 6);

    // Three Integer parameters: the root frame counts 1 + 3 = 4 without a
    // test of its own; its call to COUNT(0) (2 more) exceeds 5.
    let mut fuel_account = support::expression_account(
        u64::MAX,
        &Expression::ApplyWith {
            callee: count(),
            argument: 0,
            parameters: 3,
        },
    );
    let mut fuel = fuel_account.cursor();
    let expression = registry
        .begin_expression(
            Expression::ApplyWith {
                callee: count(),
                argument: 0,
                parameters: 3,
            },
            vec![int(1), int(2), int(3)],
            limit(5),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted expression")
        .run()
        .expect_err("the child live limit stops application");
    let event = assert_stopped(&expression, 5, 4, 2);
    assert_eq!(
        event.locus,
        EventLocus::Checked(support::expression_location(&Expression::ApplyWith {
            callee: count(),
            argument: 0,
            parameters: 3
        }))
    );
    assert_eq!(spent(&fuel), 1, "the stopped call's charge stays spent");
}

/// `filament-eval` has a single build, `no_std` with `alloc` and no `std`
/// feature (FR-401), so this host test runs the same build the
/// `thumbv7em-none-eabi` target compiles; the count is `u64` and exact
/// `Integer` arithmetic, which is platform independent.
#[trace("TC-003", "FR-011-AC-5")]
#[test]
fn the_live_limit_is_a_typed_stop_and_agrees_without_std() {
    let mut registry = support::registry(Toy::default());
    let counts = Counts::default();
    assert_eq!(
        registry.register(
            host_a(),
            &int_signature(),
            Relay {
                target: count(),
                finish: Finish::Direct,
                counts: counts.clone(),
            },
        ),
        Admission::Accepted
    );
    // HOST_A's frame (2) fits under 3; its request for COUNT (2 more) does not.
    let mut fuel_account = support::call_account(u64::MAX, &host_a());
    let mut fuel = fuel_account.cursor();
    let mut session = registry
        .begin_call(
            host_a(),
            vec![int(4)],
            limit(3),
            &(),
            support::origins(),
            &mut fuel,
        )
        .expect("admitted call");
    let terminal = loop {
        match session.step() {
            Progress::Runnable(next) => session = next,
            Progress::Terminal(result) => break result,
            Progress::Stopped { stop, .. } => {
                break Err(filament_eval::CallFailure::Accounting(stop))
            }
        }
    };
    let evaluation = terminal.expect_err("the live limit stops the session");
    assert_stopped(&evaluation, 3, 2, 2);
    assert_eq!(counts.begun(), 1);
    assert_eq!(
        counts.resumed(),
        1,
        "the stopped call's continuation is never resumed"
    );
}
