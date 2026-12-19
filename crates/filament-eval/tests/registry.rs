// SPDX-License-Identifier: AGPL-3.0-or-later
//! Registration and the sealing boundary (FR-262, FR-401).

mod support;

use filament_eval::{
    Admission, CallFailure, FamilyOutcome, Progress, Registry, SessionLimits, Signature,
};
use filament_exact::{Cancel, CancelCause, Outcome, Stop, ValueType};
use filament_semantic_value::call::InputRefusal;
use support::{
    absent, boom, bounds, bounds_with, completed_int, count, exec, host_a, int, int_signature,
    root_site, Counts, Expression, Finish, Relay, Toy,
};

fn relay(counts: &Counts) -> Relay {
    Relay {
        target: count(),
        finish: Finish::Direct,
        counts: counts.clone(),
    }
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn registration_decides_in_the_documented_order() {
    let mut registry = Registry::new(Toy::default());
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
    let mut registry = Registry::new(Toy::default());
    let bounds_m = bounds();
    let mut m = exec(&bounds_m);

    // Wrong arity: refused before any dispatch.
    let refused = registry
        .begin_call(count(), vec![], SessionLimits::default(), &(), &mut m)
        .err();
    assert!(matches!(
        refused,
        Some(CallFailure::Input(InputRefusal::Arity {
            declared: 1,
            supplied: 0
        }))
    ));
    assert!(!registry.is_sealed());
    let unknown = registry
        .begin_call(
            absent(),
            vec![int(0)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .err();
    assert!(matches!(
        unknown,
        Some(CallFailure::Input(InputRefusal::UnknownFunction(_)))
    ));
    assert!(!registry.is_sealed());
    let expression = registry
        .begin_expression(
            Expression::Literal(1),
            vec![int(0)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .err();
    assert!(matches!(expression, Some(CallFailure::Input(_))));
    assert!(!registry.is_sealed());
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&Counts::default())),
        Admission::Accepted,
        "registration is still open after the failed Begin"
    );

    let session = registry
        .begin_call(count(), vec![int(0)], SessionLimits::default(), &(), &mut m)
        .expect("admitted call");
    assert!(registry.is_sealed());
    drop(session);
    assert!(registry.is_sealed(), "dropping a session never reopens it");
}

/// Toy-closure test of the scheduler behaviour its name states.
#[test]
fn a_sealed_registry_keeps_its_bindings_for_every_session() {
    let mut registry = Registry::new(Toy::default());
    let first = Counts::default();
    let second = Counts::default();
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&first)),
        Admission::Accepted
    );
    let bounds_m = bounds();
    let mut m = exec(&bounds_m);
    let ran = registry
        .begin_call(
            host_a(),
            vec![int(3)],
            SessionLimits::default(),
            &(),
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
    let bounds_again = bounds();
    let mut again = exec(&bounds_again);
    let later = registry
        .begin_call(
            host_a(),
            vec![int(2)],
            SessionLimits::default(),
            &(),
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
fn a_literal_expression_completes_through_the_scheduler() {
    let mut registry = Registry::new(Toy::default());
    let bounds_m = bounds();
    let mut m = exec(&bounds_m);
    let mut session = registry
        .begin_expression(
            Expression::Literal(7),
            vec![],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted expression");
    let mut steps = 0;
    let result = loop {
        steps += 1;
        match session.step() {
            Progress::Runnable(next) => session = next,
            Progress::Terminal(result) => break result,
        }
    };
    assert!(
        steps > 1,
        "the root is entered, then run: more than one step"
    );
    assert_eq!(completed_int(&result.expect("completes")), Some(7));
}

/// A cancelled handle in the bounds ends `Begin` with `Cancelled` before any
/// dispatch, and leaves the registry open (FR-262: the supplied-value run polls
/// the bounds' handle).
#[test]
fn begin_observes_the_cancelled_handle_before_any_dispatch() {
    let mut registry = Registry::new(Toy::default());
    let cancel = filament_exact::Cancel::new();
    cancel.cancel(filament_exact::CancelCause::Deadline);
    let bounds_m = bounds_with(cancel);
    let mut m = exec(&bounds_m);
    let refused = registry.begin_call(count(), vec![int(1)], SessionLimits::default(), &(), &mut m);
    assert!(matches!(
        refused,
        Err(CallFailure::Cancelled(
            filament_exact::CancelCause::Deadline
        ))
    ));
    assert!(!registry.is_sealed());
}

/// Trace: FR-262-AC-13.
#[test]
fn missing_checked_body_root_refuses_begin_without_sealing_or_charging() {
    let toy = Toy::without_root_site();
    let binds = toy.binds();
    let mut registry = Registry::new(toy);
    let bounds_m = bounds();
    let mut m = exec(&bounds_m);
    let refused = registry.begin_call(count(), vec![int(1)], SessionLimits::default(), &(), &mut m);
    match refused {
        Err(CallFailure::Fault(fault)) => assert_eq!(
            (fault.stage(), fault.invariant()),
            ("filament-eval", "root-call-site-absent")
        ),
        _ => panic!("expected the missing root site fault"),
    }
    assert!(!registry.is_sealed());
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
    let mut registry = Registry::new(toy);
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&Counts::default())),
        Admission::Accepted
    );
    {
        let callable = host_a();
        let cancel = Cancel::new();
        let bounds_m = bounds_with(cancel.clone());
        let mut m = exec(&bounds_m);
        let session = registry
            .begin_call(
                callable.clone(),
                vec![int(1)],
                SessionLimits::default(),
                &(),
                &mut m,
            )
            .expect("admitted root");
        cancel.cancel(CancelCause::Requested);
        let result = session
            .run()
            .expect("a cancelled dispatch is an evaluation");
        assert_eq!(result.location, Some(root_site(&callable)));
        assert!(binds.lock().expect("bind log").is_empty());
    }
    assert_ne!(root_site(&count()), root_site(&host_a()));
}

/// Trace: FR-262-AC-13.
#[test]
fn cancellation_after_begin_locates_the_denied_root_call() {
    let mut registry = Registry::new(Toy::default());
    let counts = Counts::default();
    assert_eq!(
        registry.register(host_a(), &int_signature(), relay(&counts)),
        Admission::Accepted
    );
    let cancel = Cancel::new();
    let bounds_m = bounds_with(cancel.clone());
    let mut m = exec(&bounds_m);
    let session = registry
        .begin_call(
            host_a(),
            vec![int(1)],
            SessionLimits::default(),
            &(),
            &mut m,
        )
        .expect("admitted root");
    cancel.cancel(CancelCause::Requested);
    let result = session
        .run()
        .expect("a cancelled dispatch is an evaluation");
    assert_eq!(result.location, Some(root_site(&host_a())));
    let FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Cancelled { cause })) = result.outcome
    else {
        panic!("expected a cancelled stop at the root call");
    };
    assert_eq!(cause, CancelCause::Requested);
    let record = result.stop.expect("a stop carries its record");
    assert_eq!(record.steps, 1, "cancelled at the first dispatch");
    assert_eq!(
        counts.begun(),
        1,
        "the body begins at admission; the denied first resume never runs it"
    );
}
