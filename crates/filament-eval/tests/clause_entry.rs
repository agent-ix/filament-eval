// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause entry's forms and regimes (FR-017): admission before evaluation,
//! and the value entry and the clause entry in both regimes agreeing on an
//! expression that reads no object field.

#[path = "support/term.rs"]
mod term;

#[path = "support_family/clause.rs"]
mod clause_support;

use std::sync::Arc;

use clause_support::{
    body_request, body_request_at, expression_request, run_clause_entry, run_clause_in,
    run_value_entry, two_package_registry, Run,
};
use filament_checked::model::expression::CheckedExpression;
use filament_checked::node::Arithmetic;
use filament_checked::CheckedBody;
use filament_eval::interp::clause::Regime;
use filament_eval::{CallFailure, SessionLimits};
use filament_exact::{Bounds, Cancel, CancelCause, Value, ValueType};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::trace;
use term::{
    bounds, bounds_with, completed_int, count_function, expression, int, int_type, key, Body,
    Package,
};

/// The body `x + 1` over a slot-0 parameter of type `parameter`.
fn increment_body(parameter: ValueType) -> CheckedBody {
    let mut body = Body::new();
    let x = body.local(0, parameter);
    let one = body.int(1);
    body.arithmetic(Arithmetic::Add, x, one);
    body.finish()
}

/// `x + 1` over one parameter `x` of type `parameter`.
fn increment(parameter: ValueType) -> Arc<CheckedExpression> {
    let body = increment_body(term::copy_type(&parameter));
    Arc::new(expression(vec![parameter], body))
}

/// `count(p0)` over `count: Int[0, 3] -> Integer`, the function at index 0.
fn count_of_parameter() -> Arc<CheckedExpression> {
    let mut body = Body::new();
    let argument = body.local(0, int_type(0, 3));
    body.call(0, vec![argument]);
    Arc::new(expression(vec![int_type(0, 3)], body.finish()))
}

fn outside_closure() -> CallFailure {
    CallFailure::Fault(InternalFault::new(
        "filament-eval",
        "clause-root-outside-closure",
    ))
}

fn imported_package() -> Package {
    Package::new(vec![count_function(key(2), 3)])
}

#[test]
#[trace("FR-406-AC-12")]
fn body_outside_closure_faults_expression_arity_input() {
    let root = Package::new(Vec::new());
    let imported = imported_package();
    let bounds = bounds();
    let session = SessionLimits::default();
    let bounded = increment(int_type(0, 9));

    // A body form rooted at a node of the imported library's graph.
    let imported_body = Arc::new(increment_body(int_type(0, 9)));
    let mut registry = two_package_registry(&root, &imported);
    let run = run_clause_in(
        &mut registry,
        body_request(1, &imported_body, Vec::new(), 1, Regime::Clause),
        Vec::new(),
        &bounds,
        session,
    );
    assert_eq!(run.failure(), &outside_closure());
    assert!(
        !registry.is_sealed(),
        "a failed Begin leaves the registry open"
    );

    // An expression form over `x + 1` with `x: Int[0, 9]`.
    for regime in [Regime::Value, Regime::Clause] {
        let mut registry = two_package_registry(&root, &imported);
        let mut begin = |parameters: Vec<Value>| {
            run_clause_in(
                &mut registry,
                expression_request(&bounded, regime),
                parameters,
                &bounds,
                session,
            )
        };
        let tenth = begin(vec![int(10)]);
        assert!(
            matches!(tenth.failure(), CallFailure::Input(_)),
            "10 is outside Int[0, 9]: {:?}",
            tenth.failure()
        );
        let none = begin(Vec::new());
        assert_eq!(
            none.failure(),
            &CallFailure::Input(InputRefusal::Arity {
                declared: 1,
                supplied: 0
            })
        );
        let two = begin(vec![int(1), int(2)]);
        assert_eq!(
            two.failure(),
            &CallFailure::Input(InputRefusal::Arity {
                declared: 1,
                supplied: 2
            })
        );
    }
}

#[test]
#[trace("FR-017-AC-1")]
fn body_form_faults_and_expression_form_completes_over_integer() {
    let root = Package::new(Vec::new());
    let imported = imported_package();
    let bounds = bounds();
    let session = SessionLimits::default();
    let unbounded = increment(ValueType::Integer);

    let imported_body = Arc::new(increment_body(ValueType::Integer));
    let mut registry = two_package_registry(&root, &imported);
    let outside = run_clause_in(
        &mut registry,
        body_request(1, &imported_body, Vec::new(), 1, Regime::Clause),
        Vec::new(),
        &bounds,
        session,
    );
    assert_eq!(outside.failure(), &outside_closure());

    // A root past the end of the body's arena names no node of the package.
    let past_the_end = body_request_at(
        0,
        &imported_body,
        filament_checked::CheckedBody::id_at(imported_body.len()),
        Vec::new(),
        1,
        Regime::Clause,
    );
    let missing = run_clause_in(&mut registry, past_the_end, Vec::new(), &bounds, session);
    assert_eq!(missing.failure(), &outside_closure());

    for regime in [Regime::Value, Regime::Clause] {
        let mut registry = two_package_registry(&root, &imported);
        let mut begin = |parameters: Vec<Value>| {
            run_clause_in(
                &mut registry,
                expression_request(&unbounded, regime),
                parameters,
                &bounds,
                session,
            )
        };
        let eleven = begin(vec![int(10)]);
        assert_eq!(completed_int(eleven.evaluation()), Some(term::big(11)));
        let none = begin(Vec::new());
        assert!(matches!(
            none.failure(),
            CallFailure::Input(InputRefusal::Arity {
                declared: 1,
                supplied: 0
            })
        ));
        let two = begin(vec![int(1), int(2)]);
        assert!(matches!(
            two.failure(),
            CallFailure::Input(InputRefusal::Arity {
                declared: 1,
                supplied: 2
            })
        ));
    }
}

/// The value entry, the clause entry in the value regime and the clause entry
/// in the clause regime, over one `Bounds` and one `SessionLimits`.
fn three_ways(
    package: &Package,
    expression: &Arc<CheckedExpression>,
    parameters: &[i64],
    bounds: &Bounds,
) -> [Run; 3] {
    let session = SessionLimits::default();
    let arguments = || parameters.iter().map(|n| int(*n)).collect::<Vec<_>>();
    [
        run_value_entry(package, expression, arguments(), bounds, session),
        run_clause_entry(
            package,
            expression_request(expression, Regime::Value),
            arguments(),
            bounds,
            session,
        ),
        run_clause_entry(
            package,
            expression_request(expression, Regime::Clause),
            arguments(),
            bounds,
            session,
        ),
    ]
}

fn assert_all_equal(runs: &[Run; 3], case: &str) {
    for (index, run) in runs.iter().enumerate().skip(1) {
        assert_eq!(
            runs[0].rendered(),
            run.rendered(),
            "{case}: result of run {index}"
        );
    }
}

#[test]
#[trace("FR-017-AC-2")]
fn value_entry_and_clause_entry_agree_in_both_regimes() {
    let package = Package::new(vec![count_function(key(1), 3)]);
    let expression = count_of_parameter();

    // `count(3)` returns 3.
    let completed = three_ways(&package, &expression, &[3], &bounds());
    assert_all_equal(&completed, "count(3)");
    assert_eq!(completed_int(completed[0].evaluation()), Some(term::big(3)));

    // A run cancelled before it starts stops the same way in all three entries.
    let cancel = Cancel::new();
    let cancelled_bounds = bounds_with(cancel.clone());
    cancel.cancel(CancelCause::Requested);
    let cancelled = three_ways(&package, &expression, &[3], &cancelled_bounds);
    assert_all_equal(&cancelled, "count(3) cancelled");
    assert!(matches!(
        cancelled[0].failure(),
        CallFailure::Cancelled(CancelCause::Requested)
    ));

    // An argument outside the parameter's type is refused before evaluation,
    // identically.
    let refused = three_ways(&package, &expression, &[4], &bounds());
    assert_all_equal(&refused, "count(4)");
    assert!(matches!(refused[0].failure(), CallFailure::Input(_)));
}

/// TC-007 step 5: a family of value-entry cases, each run through the value
/// entry and through the clause entry in both regimes, with the same
/// evaluation.
#[test]
#[trace("FR-017-AC-5")]
fn clause_entry_leaves_the_value_entry_results_unchanged() {
    let package = Package::new(vec![count_function(key(1), 3)]);
    let mut cases: Vec<(&str, Arc<CheckedExpression>, Vec<i64>)> = Vec::new();

    let mut body = Body::new();
    let (one, other) = (body.int(1), body.int(1));
    let condition = body.equal(one, other);
    let (then, otherwise) = (body.int(2), body.int(3));
    body.if_(condition, then, otherwise);
    cases.push((
        "if",
        Arc::new(expression(Vec::new(), body.finish())),
        Vec::new(),
    ));

    // `(1 < 2) and (3 = 4)`: the right operand runs, then is false.
    let mut body = Body::new();
    let (one, two) = (body.int(1), body.int(2));
    let left = body.order(filament_exact::OrderingOperator::Less, one, two);
    let (three, four) = (body.int(3), body.int(4));
    let right = body.equal(three, four);
    body.connective(filament_checked::node::Connective::And, left, right);
    cases.push((
        "and",
        Arc::new(expression(Vec::new(), body.finish())),
        Vec::new(),
    ));

    // `false and (3 = 4)`: the right operand is skipped.
    let mut body = Body::new();
    let left = body.boolean(false);
    let (three, four) = (body.int(3), body.int(4));
    let right = body.equal(three, four);
    body.connective(filament_checked::node::Connective::And, left, right);
    cases.push((
        "and short-circuit",
        Arc::new(expression(Vec::new(), body.finish())),
        Vec::new(),
    ));

    // `-(x - 6)` over `x: Integer`.
    let mut body = Body::new();
    let x = body.local(0, ValueType::Integer);
    let six = body.int(6);
    let difference = body.arithmetic(Arithmetic::Subtract, x, six);
    body.negate(difference);
    cases.push((
        "negate",
        Arc::new(expression(vec![ValueType::Integer], body.finish())),
        vec![4],
    ));

    // `x` coerced into `Int[0, 3]`, in range and out of range.
    for argument in [2, 5] {
        let mut body = Body::new();
        let x = body.local(0, ValueType::Integer);
        body.coerce(x, term::interval(0, 3));
        cases.push((
            "coerce",
            Arc::new(expression(vec![ValueType::Integer], body.finish())),
            vec![argument],
        ));
    }
    cases.push(("count", count_of_parameter(), vec![3]));

    for (name, expression, parameters) in &cases {
        assert_all_equal(
            &three_ways(&package, expression, parameters, &bounds()),
            name,
        );
    }
}
