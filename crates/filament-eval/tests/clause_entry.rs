// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause entry's forms and regimes (FR-017): admission before any charge,
//! and the value entry and the clause entry in both regimes agreeing on an
//! expression that reads no object field.

#[path = "support/term.rs"]
mod term;

#[path = "support_family/clause.rs"]
mod clause_support;

use clause_support::{
    body_request, body_request_at, expression_request, limits, run_clause_entry, run_clause_in,
    run_value_entry, two_package_registry, Run,
};
use filament_checked::model::expression::CheckedExpression;
use filament_checked::node::Arithmetic;
use filament_eval::interp::clause::Regime;
use filament_eval::{CallFailure, FamilyOutcome, SessionLimits};
use filament_exact::{ChargePoint, LimitKind, Outcome, Value, ValueType};
use filament_semantic_value::call::InputRefusal;
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::trace;
use term::{completed_int, count_function, expression, int, int_type, key, Body, Package};

/// `x + 1` over one parameter `x` of type `parameter`.
fn increment(parameter: ValueType) -> CheckedExpression {
    let mut body = Body::new();
    let x = body.local(0, parameter.clone());
    let one = body.int(1);
    body.arithmetic(Arithmetic::Add, x, one);
    expression(vec![parameter], body.finish())
}

/// `count(p0)` over `count: Int[0, 3] -> Integer`, the function at index 0.
fn count_of_parameter() -> CheckedExpression {
    let domain = int_type(0, 3);
    let mut body = Body::new();
    let argument = body.local(0, domain.clone());
    body.call(0, vec![argument]);
    expression(vec![domain], body.finish())
}

fn assert_no_charge(run: &Run) {
    assert!(run.charges.is_empty(), "no charge was admitted");
    assert!(
        run.consumed.iter().all(|spent| *spent == 0),
        "nothing was spent"
    );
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
    let scalar = limits(10_000);
    let session = SessionLimits::default();
    let bounded = increment(int_type(0, 9));

    // A body form rooted at a node of the imported library's graph.
    let imported_body = bounded.body().clone();
    let mut registry = two_package_registry(&root, &imported);
    let run = run_clause_in(
        &mut registry,
        body_request(1, &imported_body, Vec::new(), 1, Regime::Clause),
        Vec::new(),
        scalar,
        session,
    );
    assert_eq!(run.failure(), &outside_closure());
    assert_no_charge(&run);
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
                scalar,
                session,
            )
        };
        let tenth = begin(vec![int(10)]);
        assert!(
            matches!(tenth.failure(), CallFailure::Input(_)),
            "10 is outside Int[0, 9]: {:?}",
            tenth.failure()
        );
        assert_no_charge(&tenth);
        let none = begin(Vec::new());
        assert_eq!(
            none.failure(),
            &CallFailure::Input(InputRefusal::Arity {
                declared: 1,
                supplied: 0
            })
        );
        assert_no_charge(&none);
        let two = begin(vec![int(1), int(2)]);
        assert_eq!(
            two.failure(),
            &CallFailure::Input(InputRefusal::Arity {
                declared: 1,
                supplied: 2
            })
        );
        assert_no_charge(&two);
    }
}

#[test]
#[trace("FR-017-AC-1")]
fn body_form_faults_and_expression_form_completes_over_integer() {
    let root = Package::new(Vec::new());
    let imported = imported_package();
    let scalar = limits(10_000);
    let session = SessionLimits::default();
    let unbounded = increment(ValueType::Integer);

    let imported_body = unbounded.body().clone();
    let mut registry = two_package_registry(&root, &imported);
    let outside = run_clause_in(
        &mut registry,
        body_request(1, &imported_body, Vec::new(), 1, Regime::Clause),
        Vec::new(),
        scalar,
        session,
    );
    assert_eq!(outside.failure(), &outside_closure());
    assert_no_charge(&outside);

    // A root past the end of the body's arena names no node of the package.
    let past_the_end = body_request_at(
        0,
        &imported_body,
        filament_checked::CheckedBody::id_at(imported_body.len()),
        Vec::new(),
        1,
        Regime::Clause,
    );
    let missing = run_clause_in(&mut registry, past_the_end, Vec::new(), scalar, session);
    assert_eq!(missing.failure(), &outside_closure());
    assert_no_charge(&missing);

    for regime in [Regime::Value, Regime::Clause] {
        let mut registry = two_package_registry(&root, &imported);
        let mut begin = |parameters: Vec<Value>| {
            run_clause_in(
                &mut registry,
                expression_request(&unbounded, regime),
                parameters,
                scalar,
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
/// in the clause regime, over one `ScalarLimits` and one `SessionLimits`.
fn three_ways(
    package: &Package,
    expression: &CheckedExpression,
    parameters: &[Value],
    work_units: u64,
) -> [Run; 3] {
    let scalar = limits(work_units);
    let session = SessionLimits::default();
    [
        run_value_entry(package, expression, parameters.to_vec(), scalar, session),
        run_clause_entry(
            package,
            expression_request(expression, Regime::Value),
            parameters.to_vec(),
            scalar,
            session,
        ),
        run_clause_entry(
            package,
            expression_request(expression, Regime::Clause),
            parameters.to_vec(),
            scalar,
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
        assert_eq!(
            runs[0].charges, run.charges,
            "{case}: charges of run {index}"
        );
        assert_eq!(
            runs[0].consumed, run.consumed,
            "{case}: consumed of run {index}"
        );
    }
}

#[test]
#[trace("FR-017-AC-2")]
fn value_entry_and_clause_entry_agree_in_both_regimes() {
    let package = Package::new(vec![count_function(key(1), 3)]);
    let expression = count_of_parameter();

    // `count(3)` returns 3 and enters `count` four times: one `function.call`
    // per level, the argument 3 down to 0.
    let completed = three_ways(&package, &expression, &[int(3)], 1_000_000);
    assert_all_equal(&completed, "count(3)");
    assert_eq!(completed_int(completed[0].evaluation()), Some(term::big(3)));
    let calls = completed[0]
        .charges
        .iter()
        .filter(|charge| charge.point == ChargePoint::FunctionCall)
        .count();
    assert_eq!(calls, 4);

    // At exactly the spend the run completes, one unit less stops it
    // incomplete, and the three entries stop at the same charge.
    let spend = completed[0].consumed[LimitKind::ALL
        .iter()
        .position(|kind| *kind == LimitKind::WorkUnits)
        .expect("work units are a scalar counter")];
    let exact = three_ways(&package, &expression, &[int(3)], spend);
    assert_all_equal(&exact, "count(3) at its spend");
    assert!(matches!(
        exact[0].evaluation().outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(_))
    ));
    let short = three_ways(&package, &expression, &[int(3)], spend - 1);
    assert_all_equal(&short, "count(3) one unit short");
    assert!(matches!(
        short[0].evaluation().outcome,
        FamilyOutcome::Evaluated(Outcome::Incomplete(_))
    ));

    // An argument outside the parameter's type is refused before any charge,
    // identically.
    let refused = three_ways(&package, &expression, &[int(4)], 1_000_000);
    assert_all_equal(&refused, "count(4)");
    assert!(matches!(refused[0].failure(), CallFailure::Input(_)));
    assert_no_charge(&refused[0]);
}

/// TC-007 step 5: a family of value-entry cases, each run through the value
/// entry and through the clause entry in both regimes, with the same
/// evaluation, charges and consumed counters.
#[test]
#[trace("FR-017-AC-5")]
fn clause_entry_leaves_the_value_entry_results_unchanged() {
    let package = Package::new(vec![count_function(key(1), 3)]);
    let mut cases: Vec<(&str, CheckedExpression, Vec<Value>)> = Vec::new();

    let mut body = Body::new();
    let (one, other) = (body.int(1), body.int(1));
    let condition = body.equal(one, other);
    let (then, otherwise) = (body.int(2), body.int(3));
    body.if_(condition, then, otherwise);
    cases.push(("if", expression(Vec::new(), body.finish()), Vec::new()));

    // `(1 < 2) and (3 = 4)`: the right operand runs, then is false.
    let mut body = Body::new();
    let (one, two) = (body.int(1), body.int(2));
    let left = body.order(filament_exact::OrderingOperator::Less, one, two);
    let (three, four) = (body.int(3), body.int(4));
    let right = body.equal(three, four);
    body.connective(filament_checked::node::Connective::And, left, right);
    cases.push(("and", expression(Vec::new(), body.finish()), Vec::new()));

    // `false and (3 = 4)`: the right operand is skipped.
    let mut body = Body::new();
    let left = body.boolean(false);
    let (three, four) = (body.int(3), body.int(4));
    let right = body.equal(three, four);
    body.connective(filament_checked::node::Connective::And, left, right);
    cases.push((
        "and short-circuit",
        expression(Vec::new(), body.finish()),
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
        expression(vec![ValueType::Integer], body.finish()),
        vec![int(4)],
    ));

    // `x` coerced into `Int[0, 3]`, in range and out of range.
    for argument in [2, 5] {
        let mut body = Body::new();
        let x = body.local(0, ValueType::Integer);
        body.coerce(x, term::interval(0, 3));
        cases.push((
            "coerce",
            expression(vec![ValueType::Integer], body.finish()),
            vec![int(argument)],
        ));
    }
    cases.push(("count", count_of_parameter(), vec![int(3)]));

    for (name, expression, parameters) in &cases {
        assert_all_equal(
            &three_ways(&package, expression, parameters, 1_000_000),
            name,
        );
    }
}
