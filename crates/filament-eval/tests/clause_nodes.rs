// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause-only nodes through the clause entry: `Pre`, `PopulationObjects`
//! and `History` with FSL FR-406's reads, charges and results, the entry's
//! refusal of an unhandled node in clause-node order, and the value entry's
//! fault for these nodes.

#[path = "support/term.rs"]
mod term;

#[path = "support_family/clause.rs"]
mod clause_support;

use std::collections::BTreeMap;
use std::sync::Arc;

use clause_support::{
    body_request, expression_request, limits, location, object_type, population, population_type,
    reference, run_clause_entry, run_value_entry, Run, StubEnvironment,
};
use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::Arithmetic;
use filament_checked::NodeKind;
use filament_eval::interp::clause::{ReadMap, Regime, Side};
use filament_eval::interp::env::ObservedRead;
use filament_eval::{CallFailure, FamilyOutcome, FamilyResult, SessionLimits, UnsupportedCause};
use filament_exact::{
    form, CollectionKind, CollectionType, Meter, ObjectReference, Outcome, Value, ValueType,
};
use filament_semantic_value::catalog::{CatalogCode, InternalFault};
use ix_trace_rs::trace;
use term::{completed_int, expression, int, key, Body, Package};

const REGIMES: [Regime; 2] = [Regime::Value, Regime::Clause];

fn no_package() -> Package {
    Package::new(Vec::new())
}

fn run_with(request: filament_eval::interp::clause::ClauseRequest, work_units: u64) -> Run {
    run_clause_entry(
        &no_package(),
        request,
        Vec::new(),
        limits(work_units),
        SessionLimits::default(),
    )
}

/// The value and the admitted charges of forming `members` as the population's
/// collection, by a direct kernel call with a fresh meter.
fn kernel_formation(members: &[ObjectReference]) -> (Value, Vec<filament_exact::AdmittedCharge>) {
    let collection = CollectionType::new(
        CollectionKind::Set,
        ValueType::Reference(object_type()),
        None,
    );
    let mut meter = Meter::new(limits(10_000));
    let occurrences = members.iter().cloned().map(Value::Reference).collect();
    let Outcome::Completed(value) = form(&collection, occurrences, &mut meter) else {
        panic!("the kernel forms the collection");
    };
    (value, meter.admitted_charges().to_vec())
}

fn completed(run: &Run) -> &Value {
    match &run.evaluation().outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(value)) => value,
        other => panic!("expected a completed value, got {other:?}"),
    }
}

/// A body whose root is `PopulationObjects(name)`.
fn population_objects_body(name: &str) -> (filament_checked::CheckedBody, usize) {
    let mut body = Body::new();
    let node = body.add(
        NodeKind::PopulationObjects {
            population: population(name),
        },
        population_type(),
    );
    (body.finish(), node.index())
}

fn population_objects_expression(name: &str) -> CheckedExpression {
    expression(Vec::new(), population_objects_body(name).0)
}

#[test]
#[trace("FR-017-AC-4")]
fn population_objects_forms_the_members_in_the_environment_order() {
    let (a, b) = (reference("a"), reference("b"));
    let (expected, expected_charges) = kernel_formation(&[a.clone(), b.clone()]);
    for regime in REGIMES {
        let environment = Arc::new(
            StubEnvironment::default().own_population(population("P"), vec![a.clone(), b.clone()]),
        );
        let request = expression_request(&population_objects_expression("P"), regime)
            .with_environment(environment.clone());
        let run = run_with(request, 10_000);
        assert_eq!(
            format!("{:?}", completed(&run)),
            format!("{expected:?}"),
            "{regime:?}"
        );
        // The formation's charges and nothing else: the node adds none of its own.
        assert_eq!(run.charges, expected_charges, "{regime:?}");
        // One membership read, on the own side, under the post anchor.
        assert_eq!(
            environment.reports(),
            vec![(
                Side::Own,
                Observation::Post,
                ObservedRead::Membership {
                    population: population("P"),
                    object: None
                }
            )],
            "{regime:?}"
        );
    }
}

#[test]
#[trace("FR-017-AC-4")]
fn population_objects_is_the_same_on_ten_runs() {
    let members = vec![reference("a"), reference("b"), reference("c")];
    let mut runs = Vec::new();
    for _ in 0..10 {
        let environment =
            Arc::new(StubEnvironment::default().own_population(population("P"), members.clone()));
        let request = expression_request(&population_objects_expression("P"), Regime::Clause)
            .with_environment(environment);
        runs.push(run_with(request, 10_000));
    }
    for run in &runs[1..] {
        assert_eq!(run.rendered(), runs[0].rendered());
        assert_eq!(run.charges, runs[0].charges);
        assert_eq!(run.consumed, runs[0].consumed);
    }
}

#[test]
#[trace("FR-017-AC-4")]
fn population_objects_reads_the_side_the_read_map_gives() {
    let (own_member, pre_member) = (reference("own"), reference("pre"));
    let (body, index) = population_objects_body("P");
    let expression = expression(Vec::new(), body);
    let (expected, _) = kernel_formation(std::slice::from_ref(&pre_member));
    let environment = Arc::new(
        StubEnvironment::default()
            .own_population(population("P"), vec![own_member])
            .pre_population(population("P"), vec![pre_member]),
    );
    let read_map: ReadMap = [(location(index), Observation::Pre)].into_iter().collect();
    let request = expression_request(&expression, Regime::Clause)
        .with_environment(environment.clone())
        .with_read_map(read_map);
    let run = run_with(request, 10_000);
    assert_eq!(format!("{:?}", completed(&run)), format!("{expected:?}"));
    let reports = environment.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].0, Side::Pre);
}

#[test]
#[trace("FR-017-AC-4")]
fn pre_sets_the_population_anchor_for_its_operand_and_restores_it() {
    // let x = pre(objects P) in objects P: the first read observes `pre`, the
    // second, after the anchor is restored, observes `post`.
    let (a, b) = (reference("a"), reference("b"));
    let mut body = Body::new();
    let inner = body.add(
        NodeKind::PopulationObjects {
            population: population("P"),
        },
        population_type(),
    );
    let pre = body.add(NodeKind::Pre(inner), population_type());
    let outer = body.add(
        NodeKind::PopulationObjects {
            population: population("P"),
        },
        population_type(),
    );
    body.add(
        NodeKind::Let {
            slot: 0,
            name: "x".into(),
            value: pre,
            body: outer,
        },
        population_type(),
    );
    let expression = expression(Vec::new(), body.finish());
    let (expected, expected_one) = kernel_formation(&[a.clone(), b.clone()]);
    for regime in REGIMES {
        let environment = Arc::new(
            StubEnvironment::default().own_population(population("P"), vec![a.clone(), b.clone()]),
        );
        let request = expression_request(&expression, regime).with_environment(environment.clone());
        let run = run_with(request, 10_000);
        assert_eq!(
            format!("{:?}", completed(&run)),
            format!("{expected:?}"),
            "{regime:?}"
        );
        let observations: Vec<Observation> = environment
            .reports()
            .into_iter()
            .map(|(_, observation, _)| observation)
            .collect();
        assert_eq!(
            observations,
            vec![Observation::Pre, Observation::Post],
            "{regime:?}"
        );
        // `Pre` charges nothing: the two formations are the only charges.
        let mut both = expected_one.clone();
        both.extend(expected_one.iter().copied());
        assert_eq!(run.charges, both, "{regime:?}");
    }
}

#[test]
#[trace("FR-017-AC-4")]
fn pre_returns_its_operands_value_with_no_charge_of_its_own() {
    let mut plain = Body::new();
    let (one, two) = (plain.int(1), plain.int(2));
    plain.arithmetic(Arithmetic::Add, one, two);
    let plain = expression(Vec::new(), plain.finish());
    let mut wrapped = Body::new();
    let (one, two) = (wrapped.int(1), wrapped.int(2));
    let sum = wrapped.arithmetic(Arithmetic::Add, one, two);
    wrapped.add(NodeKind::Pre(sum), ValueType::Integer);
    let wrapped = expression(Vec::new(), wrapped.finish());
    let package = no_package();
    let baseline = run_value_entry(
        &package,
        &plain,
        Vec::new(),
        limits(10_000),
        SessionLimits::default(),
    );
    assert_eq!(completed_int(baseline.evaluation()), Some(term::big(3)));
    for regime in REGIMES {
        let run = run_with(expression_request(&wrapped, regime), 10_000);
        assert_eq!(
            completed_int(run.evaluation()),
            Some(term::big(3)),
            "{regime:?}"
        );
        assert_eq!(run.charges, baseline.charges, "{regime:?}");
        assert_eq!(run.consumed, baseline.consumed, "{regime:?}");
    }
}

#[test]
#[trace("FR-017-AC-4")]
fn population_objects_unlisted_or_without_environment_is_a_fault() {
    let expression = population_objects_expression("P");
    let unlisted =
        Arc::new(StubEnvironment::default().own_population(population("Q"), vec![reference("a")]));
    let run = run_with(
        expression_request(&expression, Regime::Clause).with_environment(unlisted),
        10_000,
    );
    assert_eq!(
        run.failure(),
        &CallFailure::Fault(InternalFault::new(
            "filament-eval",
            "population-members-unobserved"
        ))
    );
    let run = run_with(expression_request(&expression, Regime::Clause), 10_000);
    assert_eq!(
        run.failure(),
        &CallFailure::Fault(InternalFault::new(
            "filament-eval",
            "clause-environment-absent"
        ))
    );
}

#[test]
#[trace("FR-017-AC-4")]
fn population_objects_reports_the_read_before_its_first_charge() {
    // A meter that denies the formation's first charge: the membership read is
    // still reported, once.
    let environment =
        Arc::new(StubEnvironment::default().own_population(population("P"), vec![reference("a")]));
    let request = expression_request(&population_objects_expression("P"), Regime::Clause)
        .with_environment(environment.clone());
    let scalar = filament_exact::ScalarLimits {
        value_occurrences: 0,
        ..limits(10_000)
    };
    let run = run_clause_entry(
        &no_package(),
        request,
        Vec::new(),
        scalar,
        SessionLimits::default(),
    );
    assert!(matches!(
        run.evaluation().outcome,
        FamilyOutcome::Evaluated(Outcome::Incomplete(_))
    ));
    assert!(run.charges.is_empty(), "the denied charge is unrecorded");
    assert_eq!(environment.reports().len(), 1);
}

/// `history(r, past)` over the literal reference `r`: the body, and the arena
/// index of the history node.
fn history_expression(object: &ObjectReference) -> (CheckedExpression, usize) {
    let mut body = Body::new();
    let operand = body.literal(
        Value::Reference(object.clone()),
        ValueType::Reference(object_type()),
    );
    let node = body.add(
        NodeKind::History {
            reference: operand,
            object_type: object_type(),
            field: "past".into(),
        },
        ValueType::Integer,
    );
    (expression(Vec::new(), body.finish()), node.index())
}

#[test]
#[trace("FR-017-AC-4")]
fn history_returns_the_value_the_environment_holds_with_no_charge() {
    let object = reference("r");
    let (expression, index) = history_expression(&object);
    for regime in REGIMES {
        let own = Arc::new(StubEnvironment::default().own_history(object.clone(), "past", int(7)));
        let run = run_with(
            expression_request(&expression, regime).with_environment(own),
            10_000,
        );
        assert_eq!(
            completed_int(run.evaluation()),
            Some(term::big(7)),
            "{regime:?}"
        );
        assert!(run.charges.is_empty(), "{regime:?}");
    }
    // The read map's side: the pre side holds 5 where the own side holds 7.
    let both = Arc::new(
        StubEnvironment::default()
            .own_history(object.clone(), "past", int(7))
            .pre_history(object, "past", int(5)),
    );
    let read_map: ReadMap = [(location(index), Observation::Pre)].into_iter().collect();
    let run = run_with(
        expression_request(&expression, Regime::Clause)
            .with_environment(both)
            .with_read_map(read_map),
        10_000,
    );
    assert_eq!(completed_int(run.evaluation()), Some(term::big(5)));
}

#[test]
#[trace("FR-017-AC-4")]
fn history_without_a_value_is_refused_naming_the_field() {
    let object = reference("r");
    let (expression, index) = history_expression(&object);
    let environment = Arc::new(StubEnvironment::default());
    for regime in REGIMES {
        let run = run_with(
            expression_request(&expression, regime).with_environment(environment.clone()),
            10_000,
        );
        let evaluation = run.evaluation();
        let FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(cause)) = &evaluation.outcome
        else {
            panic!(
                "{regime:?}: expected a family refusal, got {:?}",
                evaluation.outcome
            );
        };
        assert_eq!(
            cause.catalog_code(),
            CatalogCode::new("missing_declaration", "missing-name")
        );
        assert_eq!(
            cause.catalog_fields(),
            Some(BTreeMap::from([("history", "past".to_owned())]))
        );
        assert_eq!(evaluation.location, Some(location(index)), "{regime:?}");
        assert!(run.charges.is_empty(), "{regime:?}");
    }
}

#[test]
#[trace("FR-017-AC-3")]
fn history_reads_follow_the_read_map_and_report_once_in_evaluation_order() {
    let first_object = reference("first");
    let second_object = reference("second");
    let mut body = Body::new();
    let first_ref = body.literal(
        Value::Reference(first_object.clone()),
        ValueType::Reference(object_type()),
    );
    let first = body.add(
        NodeKind::History {
            reference: first_ref,
            object_type: object_type(),
            field: "first".into(),
        },
        ValueType::Integer,
    );
    let second_ref = body.literal(
        Value::Reference(second_object.clone()),
        ValueType::Reference(object_type()),
    );
    let second = body.add(
        NodeKind::History {
            reference: second_ref,
            object_type: object_type(),
            field: "second".into(),
        },
        ValueType::Integer,
    );
    body.arithmetic(Arithmetic::Add, first, second);
    let expression = expression(Vec::new(), body.finish());
    let read_map: ReadMap = [
        (location(first.index()), Observation::Pre),
        (location(second.index()), Observation::Pre),
    ]
    .into_iter()
    .collect();
    let environment = Arc::new(
        StubEnvironment::default()
            .own_history(first_object.clone(), "first", int(10))
            .own_history(second_object.clone(), "second", int(20))
            .pre_history(first_object.clone(), "first", int(1))
            .pre_history(second_object.clone(), "second", int(2)),
    );

    let clause_run = run_with(
        expression_request(&expression, Regime::Clause)
            .with_read_map(read_map.clone())
            .with_environment(environment.clone()),
        10_000,
    );
    assert_eq!(completed_int(clause_run.evaluation()), Some(term::big(3)));
    assert_eq!(
        environment.reports(),
        vec![
            (
                Side::Pre,
                Observation::Pre,
                ObservedRead::Field {
                    object: first_object.clone(),
                    owner: object_type(),
                    attribute: "first".into(),
                },
            ),
            (
                Side::Pre,
                Observation::Pre,
                ObservedRead::Field {
                    object: second_object.clone(),
                    owner: object_type(),
                    attribute: "second".into(),
                },
            ),
        ]
    );

    let value_environment = Arc::new(
        StubEnvironment::default()
            .own_history(first_object.clone(), "first", int(10))
            .own_history(second_object.clone(), "second", int(20))
            .pre_history(first_object.clone(), "first", int(1))
            .pre_history(second_object.clone(), "second", int(2)),
    );
    let value_run = run_with(
        expression_request(&expression, Regime::Value)
            .with_read_map(read_map)
            .with_environment(value_environment.clone()),
        10_000,
    );
    assert_eq!(completed_int(value_run.evaluation()), Some(term::big(30)));
    assert_eq!(
        value_environment.reports(),
        vec![
            (
                Side::Own,
                Observation::Current,
                ObservedRead::Field {
                    object: first_object,
                    owner: object_type(),
                    attribute: "first".into(),
                },
            ),
            (
                Side::Own,
                Observation::Current,
                ObservedRead::Field {
                    object: second_object,
                    owner: object_type(),
                    attribute: "second".into(),
                },
            ),
        ]
    );
}

#[test]
#[trace("FR-017-AC-4")]
fn the_value_entry_still_faults_for_every_clause_only_node_with_no_charge() {
    // `pre(allInstances<T>(p))` through the value entry, as FSL FR-406-AC-2
    // names, and each other clause-only node.
    let mut body = Body::new();
    let p = body.local(0, ValueType::Population(None));
    let all = body.add(NodeKind::AllInstances { population: p }, population_type());
    body.add(NodeKind::Pre(all), population_type());
    let pre_all_instances = expression(vec![ValueType::Population(None)], body.finish());
    let package = no_package();
    let run = run_value_entry(
        &package,
        &pre_all_instances,
        vec![int(0)],
        limits(10_000),
        SessionLimits::default(),
    );
    let fault = CallFailure::Fault(InternalFault::new("filament-eval", "outside-value-family"));
    // Admission checks the clause-only kinds before its argument: the fault
    // is raised before any charge whatever the argument is.
    assert_eq!(run.failure(), &fault);
    assert!(run.charges.is_empty());
    for expression in [
        population_objects_expression("P"),
        history_expression(&reference("r")).0,
    ] {
        let run = run_value_entry(
            &package,
            &expression,
            Vec::new(),
            limits(10_000),
            SessionLimits::default(),
        );
        assert_eq!(run.failure(), &fault);
        assert!(run.charges.is_empty());
    }
}

/// `callee(x) = seq(...)`, which no family evaluates yet.
fn callee_with_seq() -> filament_checked::model::function::CheckedFunction {
    let mut callee = Body::new();
    let low = callee.int(0);
    let high = callee.int(1);
    let seq_body = callee.int(2);
    callee.add(
        NodeKind::Seq {
            slot: 1,
            name: "i".into(),
            low,
            high,
            body: seq_body,
        },
        ValueType::Integer,
    );
    term::function(
        key(2),
        "callee",
        vec![ValueType::Integer],
        ValueType::Integer,
        callee.finish(),
    )
}

fn named_population(body: &mut Body) -> filament_checked::node::NodeId {
    body.add(
        NodeKind::NamedPopulation {
            population: population("P"),
            members: Vec::new(),
        },
        ValueType::Integer,
    )
}

fn unsupported_form(run: &Run) -> String {
    let CallFailure::Unsupported(entry) = run.failure() else {
        panic!("expected Unsupported, got {:?}", run.failure());
    };
    let UnsupportedCause::Untranslatable { construct, .. } = &entry.cause else {
        panic!("expected an untranslatable construct");
    };
    construct.name().to_owned()
}

#[test]
#[trace("FR-015-AC-12")]
#[trace("FR-017-AC-4")]
fn an_unhandled_node_is_unsupported_in_clause_node_order_before_any_charge() {
    // `callee(p0) + P` and `P + callee(p0)`: pre-order visits the call's
    // operands, then the callee's body, then the later sibling.
    let package = Package::new(vec![callee_with_seq()]);
    let build = |named_first: bool| {
        let mut body = Body::new();
        let (left, right);
        if named_first {
            left = named_population(&mut body);
            let x = body.local(0, ValueType::Integer);
            right = body.call(0, vec![x]);
        } else {
            let x = body.local(0, ValueType::Integer);
            left = body.call(0, vec![x]);
            right = named_population(&mut body);
        }
        body.arithmetic(Arithmetic::Add, left, right);
        expression(vec![ValueType::Integer], body.finish())
    };
    for regime in REGIMES {
        let callee_first = build(false);
        let run = run_clause_entry(
            &package,
            expression_request(&callee_first, regime),
            vec![int(1)],
            limits(10_000),
            SessionLimits::default(),
        );
        assert_eq!(unsupported_form(&run), "seq", "{regime:?}");
        assert!(run.charges.is_empty());
        let named_first = build(true);
        let run = run_clause_entry(
            &package,
            expression_request(&named_first, regime),
            vec![int(1)],
            limits(10_000),
            SessionLimits::default(),
        );
        assert_eq!(unsupported_form(&run), "named_population", "{regime:?}");
        assert!(run.charges.is_empty());
    }

    // A body form scans only from its root: rooted at the call, the sibling
    // `P` to its left is not reached, and the callee's `seq` is.
    let mut body = Body::new();
    let named = named_population(&mut body);
    let x = body.local(0, ValueType::Integer);
    let call = body.call(0, vec![x]);
    body.arithmetic(Arithmetic::Add, named, call);
    let body = body.finish();
    let run = run_clause_entry(
        &package,
        clause_support::body_request_at(0, &body, call, vec![Some(int(1))], 2, Regime::Clause),
        Vec::new(),
        limits(10_000),
        SessionLimits::default(),
    );
    assert_eq!(unsupported_form(&run), "seq");
    assert!(run.charges.is_empty());
}

#[test]
#[trace("FR-017-AC-1")]
fn a_body_form_evaluates_over_its_frame_from_a_subnode() {
    // `s0 + s1 + 100` rooted at `s0 + s1` over the frame [2, 5] gives 7.
    let mut body = Body::new();
    let first = body.local(0, ValueType::Integer);
    let second = body.local(1, ValueType::Integer);
    let sum = body.arithmetic(Arithmetic::Add, first, second);
    let hundred = body.int(100);
    body.arithmetic(Arithmetic::Add, sum, hundred);
    let body = body.finish();
    for regime in REGIMES {
        let run = run_clause_entry(
            &no_package(),
            clause_support::body_request_at(
                0,
                &body,
                sum,
                vec![Some(int(2)), Some(int(5))],
                2,
                regime,
            ),
            Vec::new(),
            limits(10_000),
            SessionLimits::default(),
        );
        assert_eq!(
            completed_int(run.evaluation()),
            Some(term::big(7)),
            "{regime:?}"
        );
    }
    // A frame value cannot be supplied as an argument: a body form takes none.
    let run = run_clause_entry(
        &no_package(),
        body_request(0, &body, Vec::new(), 2, Regime::Clause),
        vec![int(1)],
        limits(10_000),
        SessionLimits::default(),
    );
    assert!(matches!(run.failure(), CallFailure::Input(_)));
    assert!(run.charges.is_empty());
}

#[test]
#[trace("FR-015-AC-12")]
#[trace("FR-017-AC-4")]
fn an_unhandled_node_in_an_imported_callee_is_unsupported_before_any_charge() {
    // The root package applies `imported(x)` through an `ImportedCall`; the
    // imported package's function holds a `seq`, which no family evaluates.
    let root = Package::new(Vec::new());
    let imported = Package::new(vec![callee_with_seq()]);
    let mut body = Body::new();
    let x = body.local(0, ValueType::Integer);
    body.add(
        NodeKind::ImportedCall {
            callee: key(2),
            function: 0,
            arguments: vec![x],
        },
        ValueType::Integer,
    );
    let expression = expression(vec![ValueType::Integer], body.finish());
    for regime in REGIMES {
        let mut registry = clause_support::two_package_registry(&root, &imported);
        let run = clause_support::run_clause_in(
            &mut registry,
            expression_request(&expression, regime),
            vec![int(1)],
            limits(10_000),
            SessionLimits::default(),
        );
        assert_eq!(unsupported_form(&run), "seq", "{regime:?}");
        assert!(run.charges.is_empty(), "{regime:?}");
    }
}

#[test]
#[trace("FR-017-AC-1")]
fn a_callee_the_closure_does_not_hold_is_a_fault_before_any_charge() {
    // A `Call` to a function index outside its package, and an `ImportedCall`
    // whose identity no package holds, are broken terms: a typed fault, never
    // a silent skip.
    let package = no_package();
    let call = {
        let mut body = Body::new();
        let x = body.local(0, ValueType::Integer);
        body.call(7, vec![x]);
        expression(vec![ValueType::Integer], body.finish())
    };
    let imported = {
        let mut body = Body::new();
        let x = body.local(0, ValueType::Integer);
        body.add(
            NodeKind::ImportedCall {
                callee: key(99),
                function: 0,
                arguments: vec![x],
            },
            ValueType::Integer,
        );
        expression(vec![ValueType::Integer], body.finish())
    };
    for (expression, invariant) in [
        (call, "callee-outside-closure"),
        (imported, "imported-callee-outside-closure"),
    ] {
        for regime in REGIMES {
            let run = run_clause_entry(
                &package,
                expression_request(&expression, regime),
                vec![int(1)],
                limits(10_000),
                SessionLimits::default(),
            );
            assert_eq!(
                run.failure(),
                &CallFailure::Fault(InternalFault::new("filament-eval", invariant)),
                "{regime:?}"
            );
            assert!(run.charges.is_empty(), "{regime:?}");
        }
    }
}

#[test]
#[trace("FR-017-AC-4")]
fn clause_nodes_evaluate_in_both_regimes_and_fault_through_the_value_entry() {
    let object = reference("r");
    let member = reference("a");
    let (_, member_charges) = kernel_formation(std::slice::from_ref(&member));

    let wrapped = {
        let mut body = Body::new();
        let (one, two) = (body.int(1), body.int(2));
        let sum = body.arithmetic(Arithmetic::Add, one, two);
        body.add(NodeKind::Pre(sum), ValueType::Integer);
        expression(Vec::new(), body.finish())
    };
    let objects = population_objects_expression("P");
    let (history, _) = history_expression(&object);
    let named = {
        let mut body = Body::new();
        named_population(&mut body);
        expression(Vec::new(), body.finish())
    };

    for regime in REGIMES {
        // Pre returns its operand's value.
        let run = run_with(expression_request(&wrapped, regime), 10_000);
        assert_eq!(
            completed_int(run.evaluation()),
            Some(term::big(3)),
            "{regime:?}"
        );

        // PopulationObjects forms the environment's members.
        let environment = Arc::new(
            StubEnvironment::default().own_population(population("P"), vec![member.clone()]),
        );
        let run = run_with(
            expression_request(&objects, regime).with_environment(environment),
            10_000,
        );
        assert!(matches!(
            run.evaluation().outcome,
            FamilyOutcome::Evaluated(Outcome::Completed(_))
        ));
        assert_eq!(run.charges, member_charges, "{regime:?}");

        // History returns its value, and a missing one the named cause.
        let held = Arc::new(StubEnvironment::default().own_history(object.clone(), "past", int(7)));
        let run = run_with(
            expression_request(&history, regime).with_environment(held),
            10_000,
        );
        assert_eq!(
            completed_int(run.evaluation()),
            Some(term::big(7)),
            "{regime:?}"
        );
        let run = run_with(
            expression_request(&history, regime)
                .with_environment(Arc::new(StubEnvironment::default())),
            10_000,
        );
        let FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(cause)) =
            &run.evaluation().outcome
        else {
            panic!("{regime:?}: expected HistoryUnresolved");
        };
        assert_eq!(
            cause.catalog_code(),
            CatalogCode::new("missing_declaration", "missing-name")
        );

        // NamedPopulation is the typed Unsupported entry, before any charge.
        let run = run_with(expression_request(&named, regime), 10_000);
        assert_eq!(unsupported_form(&run), "named_population", "{regime:?}");
        assert!(run.charges.is_empty());
    }

    // Through the value entry each of the four faults, with no charge.
    let fault = CallFailure::Fault(InternalFault::new("filament-eval", "outside-value-family"));
    for expression in [&wrapped, &objects, &history, &named] {
        let run = run_value_entry(
            &no_package(),
            expression,
            Vec::new(),
            limits(10_000),
            SessionLimits::default(),
        );
        assert_eq!(run.failure(), &fault);
        assert!(run.charges.is_empty());
    }
}
