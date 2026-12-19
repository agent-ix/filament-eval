// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! The interpreter skeleton (S0): admission through the registry, the
//! application scheduler over interpreted bodies, and the typed coverage scan.

#[path = "support/term.rs"]
mod term;

use filament_checked::node::Arithmetic;
use filament_checked::NodeKind;
use filament_eval::{Admission, CallFailure, FamilyOutcome, Signature, UnsupportedCause};
use filament_exact::{Cancel, CancelCause, Outcome, ValueType};
use filament_semantic_value::call::InputRefusal;
use ix_trace_rs::trace;
use term::{
    bounds, bounds_with, call, completed_int, count_function, exec, int, int_type, key, Body,
    Package,
};

fn count_package() -> Package {
    Package::new(vec![count_function(key(1), 1_000_000)])
}

#[test]
#[trace("FR-015-AC-3")]
fn count_three_completes() {
    let package = count_package();
    let result = call(&package, &key(1), vec![int(3)]);
    let evaluation = result.expect("count(3) is admitted and runs");
    assert_eq!(completed_int(&evaluation), Some(term::big(3)));
}

/// `count(3)` makes four applications: the root and one per source
/// application. Each application holds the same live occurrences, and all four
/// are open at the deepest point, so the peak is four times `count(0)`'s, the
/// one-application peak.
#[test]
#[trace("FR-015-AC-3")]
fn count_three_makes_four_applications() {
    let package = count_package();
    let peak = |n: i64| {
        call(&package, &key(1), vec![int(n)])
            .expect("count runs")
            .peak_live_occurrences
    };
    let one_application = peak(0);
    assert!(one_application > 0, "an application holds live occurrences");
    assert_eq!(peak(1), 2 * one_application);
    assert_eq!(peak(3), 4 * one_application);
}

#[test]
#[trace("FR-016-AC-1")]
fn registry_admission_table() {
    let package = count_package();
    let mut registry = package.registry();
    let signature = Signature::new(vec![int_type(0, 1_000_000)], ValueType::Integer);
    let wrong = Signature::new(vec![int_type(0, 9)], ValueType::Integer);
    assert_eq!(
        registry.register(key(1), &signature, NoBody),
        Admission::Accepted
    );
    assert_eq!(
        registry.register(key(1), &signature, NoBody),
        Admission::DuplicateBinding
    );
    assert_eq!(
        registry.register(key(2), &signature, NoBody),
        Admission::CallableNotAdmitted
    );
    let other = Package::new(vec![count_function(key(1), 1_000_000)]);
    let mut other = other.registry();
    assert_eq!(
        other.register(key(1), &wrong, NoBody),
        Admission::SignatureMismatch
    );
}

struct NoBody;
impl filament_eval::BodyFactory for NoBody {
    fn begin(&self) -> Box<dyn filament_eval::Body> {
        unreachable!("registration never invokes a factory")
    }
}

#[test]
#[trace("FR-016-AC-2")]
fn admission_refusals() {
    let object = dangling_object_type();
    let mut holder = Body::new();
    holder.int(1);
    let holder = term::function(
        key(4),
        "holder",
        vec![ValueType::Reference(dangling_object_type())],
        ValueType::Integer,
        holder.finish(),
    );
    let package = Package::with_types(
        vec![count_function(key(1), 1_000_000), function_ranged(), holder],
        dangling_types(&object),
    );
    // A reference the closure does not hold is dangling.
    let result = call(&package, &key(4), vec![dangling_reference(&object)]);
    assert_eq!(
        result.map(|_| ()).unwrap_err(),
        CallFailure::Input(InputRefusal::DanglingReference { parameter: 0 })
    );
    // One argument too few.
    let result = call(&package, &key(2), Vec::new());
    assert_eq!(
        result.map(|_| ()).unwrap_err(),
        CallFailure::Input(InputRefusal::Arity {
            declared: 1,
            supplied: 0
        })
    );
    // Unknown callable.
    let result = call(&package, &key(99), vec![int(1)]);
    assert!(matches!(
        result,
        Err(CallFailure::Input(InputRefusal::UnknownFunction(_)))
    ));
    // Arity.
    let result = call(&package, &key(2), vec![int(1), int(2)]);
    assert_eq!(
        result.map(|_| ()).unwrap_err(),
        CallFailure::Input(InputRefusal::Arity {
            declared: 1,
            supplied: 2
        })
    );
    // Membership: 10 is not in Int[0, 9].
    let result = call(&package, &key(2), vec![int(10)]);
    assert_eq!(
        result.map(|_| ()).unwrap_err(),
        CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 })
    );
    // The admitted value runs.
    let result = call(&package, &key(2), vec![int(9)]);
    assert_eq!(
        completed_int(&result.expect("9 is admitted")),
        Some(term::big(9))
    );
}

/// `function ranged(x: Int[0, 9]): Integer = x + 0`.
fn function_ranged() -> filament_checked::model::function::CheckedFunction {
    let mut body = Body::new();
    let x = body.local(0, int_type(0, 9));
    let zero = body.int(0);
    body.arithmetic(Arithmetic::Add, x, zero);
    term::function(
        key(2),
        "ranged",
        vec![int_type(0, 9)],
        ValueType::Integer,
        body.finish(),
    )
}

#[test]
#[trace("FR-016-AC-4")]
fn population_parameter_runs() {
    use filament_eval::interp::env::{
        ClosureEnvironment, PopulationBindingRead, QueryAnswer, ValueEnvironment,
    };
    use filament_exact::PopulationId;

    // `h(p: Population<T>[3]): Integer = 7`.
    let mut body = Body::new();
    body.int(7);
    let h = term::function(
        key(3),
        "h",
        vec![ValueType::Population(Some(3))],
        ValueType::Integer,
        body.finish(),
    );
    let package = Package::new(vec![h]);
    let population =
        || PopulationId::construct(key(50), &bounds(), &term::storage()).expect("a population id");

    // Closure-only environment: nothing is recorded, so the population is refused.
    let result = call(
        &package,
        &key(3),
        vec![filament_exact::Value::Population(population())],
    );
    assert_eq!(
        result.map(|_| ()).unwrap_err(),
        CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 })
    );

    // An environment that records the binding with a given declared maximum.
    struct Bound {
        inner: ClosureEnvironment,
        maximum: Option<u64>,
    }
    impl ValueEnvironment for Bound {
        fn object_closure(&self) -> &filament_semantic_value::object_closure::ObjectClosure {
            self.inner.object_closure()
        }
        fn references_unresolved(&self) -> bool {
            false
        }
        fn witnessed_out_of_range(&self, _: &filament_exact::ObjectReference, _: &str) -> bool {
            false
        }
        fn relationship_complete(&self, _: &filament_checked::key::DeclarationKey) -> bool {
            false
        }
        fn relationship_targets(
            &self,
            _: &filament_checked::key::DeclarationKey,
            _: &filament_exact::ObjectReference,
        ) -> Vec<filament_exact::ObjectReference> {
            Vec::new()
        }
        fn relationship_sources(
            &self,
            _: &filament_checked::key::DeclarationKey,
            _: &filament_exact::ObjectReference,
        ) -> Vec<filament_exact::ObjectReference> {
            Vec::new()
        }
        fn resolve_reference(
            &self,
            reference: &filament_exact::ObjectReference,
            types: &filament_semantic_value::declaration::TypeEnvironment,
        ) -> filament_semantic_value::relationship_extent::Resolution {
            self.inner.resolve_reference(reference, types)
        }
        fn population_bound_size(&self, _: &filament_checked::node::AuthoredBound) -> Option<u64> {
            None
        }
        fn population_binding(&self, _: &PopulationId) -> Option<PopulationBindingRead> {
            Some(PopulationBindingRead {
                declared_maximum: self.maximum,
            })
        }
        fn all_instances(&self, _: &PopulationId, _: &mut filament_eval::Exec<'_>) -> QueryAnswer {
            unreachable!("not read")
        }
        fn lookup(
            &self,
            _: &PopulationId,
            _: &filament_exact::ObjectReference,
            _: filament_semantic_value::absence::AbsenceMode,
            _: &mut filament_eval::Exec<'_>,
        ) -> QueryAnswer {
            unreachable!("not read")
        }
        fn report(&self, _: filament_eval::interp::env::ObservedRead) {}
    }
    let run = |maximum: Option<u64>| {
        let mut registry = package.registry_for::<Bound>();
        let environment = Bound {
            inner: term::environment(),
            maximum,
        };
        let b = bounds();
        let mut e = exec(&b);
        registry
            .begin_call(
                key(3),
                vec![filament_exact::Value::Population(population())],
                filament_eval::SessionLimits::default(),
                &environment,
                &mut e,
            )
            .and_then(filament_eval::Session::run)
    };
    let result = run(Some(4));
    assert_eq!(
        result.map(|_| ()).unwrap_err(),
        CallFailure::Input(InputRefusal::WrongValueKind { parameter: 0 })
    );
    let result = run(None);
    assert!(result.is_err());
    let result = run(Some(3));
    assert_eq!(
        completed_int(&result.expect("maximum 3 is admitted")),
        Some(term::big(7))
    );
}

#[test]
#[trace("FR-016-AC-3")]
fn cancelled_handle_refuses_begin() {
    let package = count_package();
    let mut registry = package.registry();
    let environment = term::environment();
    let cancel = Cancel::new();
    cancel.cancel(CancelCause::Deadline);
    let b = bounds_with(cancel.clone());
    let mut e = exec(&b);
    let refused = registry
        .begin_call(
            key(1),
            vec![int(3)],
            filament_eval::SessionLimits::default(),
            &environment,
            &mut e,
        )
        .err();
    assert_eq!(refused, Some(CallFailure::Cancelled(CancelCause::Deadline)));
    assert_eq!(cancel.tripped(), Some(CancelCause::Deadline));
}

#[test]
#[trace("FR-015-AC-12")]
fn unhandled_kind_is_typed_unsupported_in_clause_node_order() {
    // `top(x) = (callee(x)) + present(x)`; `callee(x) = seq(...)`. Both `seq`
    // and `present` are not evaluated yet. Pre-order enters `callee` at its
    // call, before the later sibling `present`, so `seq` is reported first.
    let mut callee = Body::new();
    let low = callee.int(0);
    let high = callee.int(1);
    let seq_body = callee.int(2);
    let seq = callee.add(
        NodeKind::Seq {
            slot: 1,
            name: "i".into(),
            low,
            high,
            body: seq_body,
        },
        ValueType::Integer,
    );
    let _ = seq;
    let callee = term::function(
        key(2),
        "callee",
        vec![ValueType::Integer],
        ValueType::Integer,
        callee.finish(),
    );
    let mut top = Body::new();
    let x = top.local(0, ValueType::Integer);
    let applied = top.call(1, vec![x]);
    let again = top.local(0, ValueType::Integer);
    let present = top.add(NodeKind::Present(again), ValueType::Boolean);
    top.arithmetic(Arithmetic::Add, applied, present);
    let top = term::function(
        key(1),
        "top",
        vec![ValueType::Integer],
        ValueType::Integer,
        top.finish(),
    );
    let package = Package::new(vec![top, callee]);
    let result = call(&package, &key(1), vec![int(1)]);
    let CallFailure::Unsupported(entry) = result.map(|_| ()).unwrap_err() else {
        panic!("expected Unsupported");
    };
    let UnsupportedCause::Untranslatable { construct, .. } = entry.cause else {
        panic!("expected an untranslatable construct");
    };
    assert_eq!(construct.name(), "seq");
}

/// A source call names its callee by identity, so a callee that no plain named
/// call can resolve (`callable_by_name` false) is still applied when a checked
/// call node names it; only `Begin` and registration are limited to callables.
#[test]
#[trace("FR-015-AC-11")]
fn child_request_applies_a_callee_not_callable_by_name() {
    let mut helper = Body::new();
    helper.int(5);
    let helper = term::function_by_name(
        key(2),
        "helper",
        Vec::new(),
        ValueType::Integer,
        helper.finish(),
        false,
    );
    let mut root = Body::new();
    root.call(1, Vec::new());
    let root = term::function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    let package = Package::new(vec![root, helper]);
    let result = call(&package, &key(1), Vec::new());
    assert_eq!(
        completed_int(&result.expect("the callee runs")),
        Some(term::big(5))
    );
    // The helper is not a callable of the closure: a caller cannot begin it.
    let result = call(&package, &key(2), Vec::new());
    assert!(matches!(
        result,
        Err(CallFailure::Input(InputRefusal::UnknownFunction(_)))
    ));
}

/// A registry over unit views holding two functions admits the root call of
/// each by callable identity and refuses an identity no unit declares, with no
/// charge.
#[test]
#[trace("FR-016-AC-1")]
fn registry_admits_each_root_call_and_refuses_an_unknown_identity() {
    let mut second = Body::new();
    second.int(11);
    let second = term::function(
        key(5),
        "second",
        Vec::new(),
        ValueType::Integer,
        second.finish(),
    );
    let mut first = Body::new();
    first.int(10);
    let first = term::function(
        key(6),
        "first",
        Vec::new(),
        ValueType::Integer,
        first.finish(),
    );
    let package = Package::new(vec![first, second]);
    let result = call(&package, &key(6), Vec::new());
    assert_eq!(
        completed_int(&result.expect("first runs")),
        Some(term::big(10))
    );
    let result = call(&package, &key(5), Vec::new());
    assert_eq!(
        completed_int(&result.expect("second runs")),
        Some(term::big(11))
    );
    let result = call(&package, &key(77), Vec::new());
    assert!(matches!(
        result,
        Err(CallFailure::Input(InputRefusal::UnknownFunction(_)))
    ));
}

/// A call node whose function index no unit holds is refused before any
/// charge, never treated as covered.
#[test]
#[trace("FR-015-AC-11")]
fn unresolvable_callee_is_a_typed_refusal_before_any_charge() {
    let mut root = Body::new();
    root.call(9, Vec::new());
    let root = term::function(
        key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    let package = Package::new(vec![root]);
    let result = call(&package, &key(1), Vec::new());
    let CallFailure::Unsupported(entry) = result.map(|_| ()).unwrap_err() else {
        panic!("expected a typed refusal");
    };
    assert!(matches!(
        entry.cause,
        UnsupportedCause::Untranslatable { .. }
    ));
}

/// A program with no object node performs no environment read after admission.
#[test]
#[trace("FR-016-AC-5")]
fn counting_environment_sees_no_reads_for_a_program_with_no_object_node() {
    use filament_eval::interp::env::{
        ClosureEnvironment, ObservedRead, PopulationBindingRead, QueryAnswer, ValueEnvironment,
    };
    use filament_semantic_value::object_closure::ObjectClosure;
    use std::cell::RefCell;
    struct Counting {
        inner: ClosureEnvironment,
        reads: RefCell<Vec<&'static str>>,
    }
    impl Counting {
        fn note(&self, read: &'static str) {
            self.reads.borrow_mut().push(read);
        }
    }
    impl ValueEnvironment for Counting {
        fn object_closure(&self) -> &filament_semantic_value::object_closure::ObjectClosure {
            self.note("object_closure");
            self.inner.object_closure()
        }
        fn references_unresolved(&self) -> bool {
            self.note("references_unresolved");
            false
        }
        fn witnessed_out_of_range(&self, _: &filament_exact::ObjectReference, _: &str) -> bool {
            self.note("witnessed_out_of_range");
            false
        }
        fn relationship_complete(&self, _: &filament_checked::key::DeclarationKey) -> bool {
            self.note("relationship_complete");
            false
        }
        fn relationship_targets(
            &self,
            _: &filament_checked::key::DeclarationKey,
            _: &filament_exact::ObjectReference,
        ) -> Vec<filament_exact::ObjectReference> {
            self.note("relationship_targets");
            Vec::new()
        }
        fn relationship_sources(
            &self,
            _: &filament_checked::key::DeclarationKey,
            _: &filament_exact::ObjectReference,
        ) -> Vec<filament_exact::ObjectReference> {
            self.note("relationship_sources");
            Vec::new()
        }
        fn resolve_reference(
            &self,
            r: &filament_exact::ObjectReference,
            t: &filament_semantic_value::declaration::TypeEnvironment,
        ) -> filament_semantic_value::relationship_extent::Resolution {
            self.note("resolve_reference");
            self.inner.resolve_reference(r, t)
        }
        fn population_bound_size(&self, _: &filament_checked::node::AuthoredBound) -> Option<u64> {
            self.note("population_bound_size");
            None
        }
        fn population_binding(
            &self,
            _: &filament_exact::PopulationId,
        ) -> Option<PopulationBindingRead> {
            self.note("population_binding");
            None
        }
        fn all_instances(
            &self,
            _: &filament_exact::PopulationId,
            _: &mut filament_eval::Exec<'_>,
        ) -> QueryAnswer {
            self.note("all_instances");
            unreachable!()
        }
        fn lookup(
            &self,
            _: &filament_exact::PopulationId,
            _: &filament_exact::ObjectReference,
            _: filament_semantic_value::absence::AbsenceMode,
            _: &mut filament_eval::Exec<'_>,
        ) -> QueryAnswer {
            self.note("lookup");
            unreachable!()
        }
        fn report(&self, _: ObservedRead) {
            self.note("report");
        }
    }
    let package = count_package();
    let mut registry = package.registry_for::<Counting>();
    let environment = Counting {
        inner: term::environment(),
        reads: RefCell::new(Vec::new()),
    };
    let b = bounds();
    let mut e = exec(&b);
    let evaluation = registry
        .begin_call(
            key(1),
            vec![int(3)],
            filament_eval::SessionLimits::default(),
            &environment,
            &mut e,
        )
        .expect("admitted")
        .run()
        .expect("runs");
    assert_eq!(completed_int(&evaluation), Some(term::big(3)));
    // Admission checks the one Int argument for references once; the nodes of
    // `count` (locals, literals, arithmetic, equality, calls) read nothing.
    assert_eq!(*environment.reads.borrow(), vec!["references_unresolved"]);
    // A program with an object parameter reads, in program order, the unresolved
    // flag and then the closure for its reference argument.
    let object = dangling_object_type();
    let mut holder = Body::new();
    holder.int(1);
    let holder = term::function(
        key(4),
        "holder",
        vec![ValueType::Reference(dangling_object_type())],
        ValueType::Integer,
        holder.finish(),
    );
    let package = Package::with_types(vec![holder], dangling_types(&object));
    let mut registry = package.registry_for::<Counting>();
    let environment = Counting {
        inner: term::environment(),
        reads: RefCell::new(Vec::new()),
    };
    let b = bounds();
    let mut e = exec(&b);
    let refused = registry
        .begin_call(
            key(4),
            vec![dangling_reference(&object)],
            filament_eval::SessionLimits::default(),
            &environment,
            &mut e,
        )
        .err();
    assert!(refused.is_some());
    assert_eq!(
        *environment.reads.borrow(),
        vec!["references_unresolved", "object_closure"]
    );

    // A reference held by the object closure is admitted, then returned from
    // the function's local without any additional environment reads.
    let object = dangling_object_type();
    let types = dangling_types(&object);
    let closure = ObjectClosure::new(
        &types,
        [(object_reference("present"), Vec::new())],
        &[],
        &bounds(),
        &term::storage(),
    )
    .expect("the object closure admits");
    let mut body = Body::new();
    body.local(0, ValueType::Reference(dangling_object_type()));
    let holder = term::function(
        key(5),
        "reference_holder",
        vec![ValueType::Reference(dangling_object_type())],
        ValueType::Reference(object),
        body.finish(),
    );
    let package = Package::with_types(vec![holder], types);
    let mut registry = package.registry_for::<Counting>();
    let environment = Counting {
        inner: ClosureEnvironment::new(closure),
        reads: RefCell::new(Vec::new()),
    };
    let b = bounds();
    let mut e = exec(&b);
    let evaluation = registry
        .begin_call(
            key(5),
            vec![filament_exact::Value::Reference(object_reference(
                "present",
            ))],
            filament_eval::SessionLimits::default(),
            &environment,
            &mut e,
        )
        .expect("the object-backed reference is admitted")
        .run()
        .expect("the local reference runs");
    let FamilyOutcome::Evaluated(Outcome::Completed(filament_exact::Value::Reference(actual))) =
        evaluation.outcome
    else {
        panic!("the admitted reference completes unchanged");
    };
    assert_eq!(actual, object_reference("present"));
    assert_eq!(
        *environment.reads.borrow(),
        vec!["references_unresolved", "object_closure"]
    );
}

fn dangling_object_type() -> filament_exact::EffectiveId {
    filament_exact::EffectiveId::construct(
        None,
        filament_exact::OriginalDeclarationKey::construct(
            "p".into(),
            "Thing".into(),
            &bounds(),
            &term::storage(),
        )
        .expect("a declaration key"),
        &bounds(),
        &term::storage(),
    )
    .expect("an effective id")
}

fn dangling_types(
    _object: &filament_exact::EffectiveId,
) -> filament_semantic_value::declaration::TypeEnvironment {
    filament_semantic_value::declaration::TypeEnvironment::bounded(
        [],
        [
            filament_semantic_value::declaration::ObjectTypeDeclaration::new(
                dangling_object_type(),
                "Thing",
                Vec::new(),
            ),
        ],
        filament_semantic_value::declaration::TypeEnvironmentLimits::default(),
        &bounds(),
        &term::storage(),
    )
    .expect("the object type admits")
}

fn object_reference(identity: &str) -> filament_exact::ObjectReference {
    filament_exact::ObjectReference::construct(
        filament_exact::UniverseId::construct(key(60), &bounds(), &term::storage())
            .expect("a universe id"),
        dangling_object_type(),
        filament_exact::ObjectId::construct(identity.into(), &bounds(), &term::storage())
            .expect("a non-empty identity"),
        &bounds(),
        &term::storage(),
    )
    .expect("an object reference")
}

fn dangling_reference(_object: &filament_exact::EffectiveId) -> filament_exact::Value {
    filament_exact::Value::Reference(object_reference("absent"))
}
