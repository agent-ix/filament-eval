// SPDX-License-Identifier: AGPL-3.0-or-later
//! Registration and the sealing boundary (FR-262, FR-401).

mod support;

use filament_eval::{
    accounting::{route_event, Account, AccountingStop},
    Admission, BodyFactory, CallFailure, CheckedOriginMaps, Progress, SessionLimits, Signature,
};
use filament_exact::accounting_v2::{Counter, EventDescriptor, EventKind, EventLocus};
use filament_exact::{Cancel, CancelCause, LimitKind, ScalarLimits, ValueType};
use filament_semantic_value::call::InputRefusal;
use ix_trace_rs::trace;
use support::{
    absent, boom, completed_int, count, host_a, int, int_signature, root_site, Counts, Expression,
    Finish, Relay, Toy,
};

fn relay(counts: &Counts) -> Relay {
    Relay {
        target: count(),
        finish: Finish::Direct,
        counts: counts.clone(),
    }
}

struct UnprovedRelay(Relay);

impl filament_eval::BodyFactory for UnprovedRelay {
    fn first_pending(
        &self,
        site: &filament_exact::Location,
        origin: &filament_eval::CheckedOrigin,
        ordinal: u64,
    ) -> EventDescriptor {
        self.0.first_pending(site, origin, ordinal)
    }

    fn begin(&self, origin: &filament_eval::CheckedOrigin) -> Box<dyn filament_eval::Body> {
        self.0.begin(origin)
    }
}

fn account(first: EventDescriptor) -> Account {
    let limit = u64::from(u32::MAX);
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
            work_units: 1_000,
            result_units: limit,
            projection_bytes: 0,
        },
        first,
    )
    .unwrap()
}

#[trace("FR-016-AC-8")]
#[test]
fn preflight_refuses_a_host_factory_without_a_continuation_bound() {
    let counts = Counts::default();
    let mut registry = support::registry(Toy::default());
    assert_eq!(
        registry.register(host_a(), &int_signature(), UnprovedRelay(relay(&counts))),
        Admission::Accepted
    );
    let first = route_event(EventKind::Span, 1, 0);
    let mut account = account(first);
    let mut cursor = account.cursor();
    let result = registry.begin_call(
        host_a(),
        vec![int(1)],
        SessionLimits::default(),
        &(),
        support::origins(),
        &mut cursor,
    );

    assert!(matches!(
        result,
        Err(CallFailure::ContinuationFootprint { .. })
    ));
    assert_eq!(counts.begun(), 0);
    assert!(!registry.is_sealed());
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn registration_decides_in_the_documented_order() {
    let mut registry = support::registry(Toy::default());
    let counts = Counts::default();
    let wrong = Signature::new(vec![ValueType::Boolean], ValueType::Integer);

    assert_eq!(
        registry.register(absent(), &int_signature(), relay(&counts)),
        Admission::CallableNotAdmitted
    );
    assert_eq!(
        registry.register(host_a(), &wrong, relay(&counts)),
        Admission::SignatureMismatch
    );
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&counts)),
        Admission::Accepted
    );
    // The same identity again is refused, with an equally valid factory too.
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&counts)),
        Admission::DuplicateBinding
    );
    // Not-admitted outranks duplicate, and signature outranks duplicate.
    assert_eq!(
        registry.register(host_a(), &wrong, relay(&counts)),
        Admission::SignatureMismatch
    );
    assert_eq!(counts.begun(), 0, "registration invokes no factory");
    assert!(!registry.is_sealed());
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_failed_begin_leaves_the_registry_open_and_a_successful_begin_seals_it() {
    let mut registry = support::registry(Toy::default());
    let mut m_account = support::call_account(1_000, &count());
    let mut m = m_account.cursor();

    // Wrong arity: refused before any charge.
    let refused = registry.begin_call(
        count(),
        vec![],
        SessionLimits::default(),
        &(),
        support::origins(),
        &mut m,
    );
    assert!(matches!(
        refused,
        Err(CallFailure::Input(InputRefusal::Arity {
            declared: 1,
            supplied: 0
        }))
    ));
    assert!(!registry.is_sealed());
    let unknown = registry.begin_call(
        absent(),
        vec![int(0)],
        SessionLimits::default(),
        &(),
        support::origins(),
        &mut m,
    );
    assert!(matches!(
        unknown,
        Err(CallFailure::Input(InputRefusal::UnknownFunction(_)))
    ));
    assert!(!registry.is_sealed());
    let expression = registry.begin_expression(
        Expression::Literal(1),
        vec![int(0)],
        SessionLimits::default(),
        &(),
        support::origins(),
        &mut m,
    );
    assert!(matches!(expression, Err(CallFailure::Input(_))));
    assert!(!registry.is_sealed());
    assert_eq!(spent(&m), 0, "a rejected root input charges nothing");
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&Counts::default())),
        Admission::Accepted,
        "registration is still open after the failed Begin"
    );

    let session = registry
        .begin_call(
            count(),
            vec![int(0)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call");
    assert!(registry.is_sealed());
    drop(session);
    assert!(registry.is_sealed(), "dropping a session never reopens it");
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_sealed_registry_keeps_its_bindings_for_every_session() {
    let mut registry = support::registry(Toy::default());
    let first = Counts::default();
    let second = Counts::default();
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&first)),
        Admission::Accepted
    );
    let mut m_account = support::call_account(1_000, &host_a());
    let mut m = m_account.cursor();
    let ran = registry
        .begin_call(
            host_a(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&ran), Some(3));

    // Sealed: even a duplicate reports the seal first, and so does a fresh identity.
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&second)),
        Admission::RegistrySealed
    );
    assert_eq!(
        registry.register(boom(), &int_signature(), relay(&second)),
        Admission::RegistrySealed
    );
    assert_eq!(
        registry.register(absent(), &int_signature(), relay(&second)),
        Admission::RegistrySealed
    );

    // A later session still runs the first factory's body, not the refused one.
    let mut again_account = support::call_account(1_000, &host_a());
    let mut again = again_account.cursor();
    let later = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut again,
        )
        .expect("admitted call")
        .run()
        .expect("application");
    assert_eq!(completed_int(&later), Some(2));
    assert_eq!((first.begun(), second.begun()), (2, 0));
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_literal_expression_charges_no_call_and_a_step_is_not_a_charge() {
    let mut registry = support::registry(Toy::default());
    let mut m_account = support::expression_account(0, &Expression::Literal(7));
    let mut m = m_account.cursor();
    let mut session = registry
        .begin_expression(
            Expression::Literal(7),
            vec![],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted expression");
    let mut steps = 0;
    let result = loop {
        steps += 1;
        match session.step() {
            Progress::Runnable(next) => session = next,
            Progress::Terminal(result) => break result,
            Progress::Stopped { stop, .. } => break Err(CallFailure::Accounting(stop)),
        }
    };
    assert!(
        steps > 1,
        "the root is entered, then run: more than one step"
    );
    assert_eq!(completed_int(&result.expect("completes")), Some(7));
    // With zero fuel, only a charged application could have been denied.
    assert_eq!(spent(&m), 0);
}

fn spent(cursor: &filament_exact::accounting_v2::Cursor<'_>) -> u64 {
    support::spent(cursor)
}

/// A cancelled handle on the account ends `Begin` at the fixed pending event
/// before any grant and leaves registration open.
#[test]
fn begin_observes_the_accounts_cancelled_handle_before_any_grant() {
    let mut registry = support::registry(Toy::default());
    let cancel = filament_exact::Cancel::new();
    cancel.cancel(filament_exact::CancelCause::Deadline);
    let first = route_event(EventKind::FunctionCall, 1, 0);
    let mut account = account(first.clone()).with_cancel(cancel);
    let origins = CheckedOriginMaps {
        units: &[],
        expression: None,
    };
    let mut cursor = account.cursor();
    let before = cursor.snapshot();
    let refused = registry.begin_call(
        count(),
        vec![int(1)],
        SessionLimits::default(),
        &(),
        &origins,
        &mut cursor,
    );
    let Err(CallFailure::Accounting(stop)) = refused else {
        panic!("the cancelled caller must stop before admission");
    };
    assert!(
        matches!(*stop, AccountingStop::Cancelled { cause: CancelCause::Deadline, pending, paid, .. } if pending == first && paid == before)
    );
    assert!(!registry.is_sealed());
    assert_eq!(cursor.snapshot(), before);
    assert_eq!(cursor.pending(), &first);
}

/// Trace: FR-262-AC-13.
#[test]
fn missing_checked_body_root_refuses_begin_without_sealing_or_charging() {
    let toy = Toy::without_root_site();
    let binds = toy.binds();
    let mut registry = support::registry(toy);
    let first = route_event(EventKind::FunctionCall, 1, 0);
    let mut account = account(first.clone());
    let origins = CheckedOriginMaps {
        units: &[],
        expression: None,
    };
    let mut cursor = account.cursor();
    let before = cursor.snapshot();
    let refused = registry.begin_call(
        count(),
        vec![int(1)],
        SessionLimits::default(),
        &(),
        &origins,
        &mut cursor,
    );
    match refused {
        Err(CallFailure::Fault(fault)) => assert_eq!(
            (fault.stage(), fault.invariant()),
            ("filament-eval", "root-call-site-absent")
        ),
        _ => panic!("expected the missing root site fault"),
    }
    assert!(!registry.is_sealed());
    assert_eq!(cursor.snapshot(), before);
    assert_eq!(cursor.pending(), &first);
    assert!(binds.lock().expect("bind log").is_empty());
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&Counts::default())),
        Admission::Accepted,
        "the failed Begin must leave registration open"
    );
}

/// Trace: FR-262-AC-13.
#[test]
fn each_root_call_denial_uses_its_admitted_body_site() {
    let toy = Toy::default();
    let binds = toy.binds();
    let mut registry = support::registry(toy);
    assert_eq!(
        registry.register(host_a(), &int_signature(), support::Echo),
        Admission::Accepted
    );
    for callable in [count(), host_a()] {
        let mut m_account = support::call_account(0, &callable.clone());
        let mut m = m_account.cursor();
        let result = registry
            .begin_call(
                callable.clone(),
                vec![int(1)],
                SessionLimits::default(),
                &(),
                support::origins(),
                &mut m,
            )
            .expect("admitted root")
            .run()
            .expect_err("the root grant is denied");
        let CallFailure::Accounting(stop) = result else {
            panic!("expected an accounting stop");
        };
        let AccountingStop::Denied(denial) = stop.as_ref() else {
            panic!("expected denial: {stop:?}");
        };
        assert_eq!(denial.event.kind, EventKind::FunctionCall);
        assert_eq!(denial.denied.counter, Counter::Work);
        assert_eq!(
            denial.event.locus,
            EventLocus::Checked(support::call_location(&callable))
        );
        assert_eq!(denial.event.stream_ordinal, 0);
        assert_eq!(spent(&m), 0);
        assert!(binds.lock().expect("bind log").is_empty());
    }
    assert_ne!(root_site(&count()), root_site(&host_a()));
}

/// Trace: FR-262-AC-13.
#[test]
fn cancellation_after_begin_locates_the_denied_root_call() {
    let mut registry = support::registry(Toy::default());
    let counts = Counts::default();
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&counts)),
        Admission::Accepted
    );
    let cancel = Cancel::new();
    let mut m_account = support::call_account(1_000, &host_a()).with_cancel(cancel.clone());
    let mut m = m_account.cursor();
    let session = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            support::origins(),
            &mut m,
        )
        .expect("admitted root");
    cancel.cancel(CancelCause::Requested);
    let result = session.run().expect_err("cancelled before root grant");
    let CallFailure::Accounting(stop) = result else {
        panic!("expected an accounting stop");
    };
    let AccountingStop::Cancelled {
        cause,
        pending,
        paid,
        ..
    } = stop.as_ref()
    else {
        panic!("expected cancellation: {stop:?}");
    };
    assert_eq!(*cause, CancelCause::Requested);
    assert_eq!(pending.kind, EventKind::FunctionCall);
    assert_eq!(
        pending.locus,
        EventLocus::Checked(support::call_location(&host_a()))
    );
    assert_eq!(pending.stream_ordinal, 0);
    assert_eq!(paid.consumed(LimitKind::WorkUnits), Some(0));
    assert_eq!(spent(&m), 0);
    assert_eq!(
        counts.begun(),
        0,
        "the denied call never begins its host body"
    );
}
