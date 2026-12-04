// SPDX-License-Identifier: AGPL-3.0-or-later
//! Environment nodes (S5): imported calls, protocol references and step reads,
//! and the environment kinds left typed `Unsupported`.
//!
//! Every expectation is derived by hand from `filament.value.accounting/v1` and
//! FR-403: an imported call evaluates its arguments left to right, then the
//! scheduler charges one `function.call` before binding them; a protocol
//! reference and a step read have no subject or protocol position on the
//! `Value`-family entry, so each is refused with no charge (FR-403 "A protocol
//! reference", FR-828).

#[path = "support_family/environment.rs"]
mod env;
#[path = "support/term.rs"]
mod term;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::node::{EndSide, StepIdentityField};
use filament_checked::NodeKind;
use filament_eval::{CallFailure, UnsupportedCause};
use filament_exact::{ChargePoint, PopulationId, Value, ValueType};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::catalog::CatalogCode;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{completed_int, evaluate, expression, int, key, points, Body, Package};

const FC: ChargePoint = ChargePoint::FunctionCall;
const ARITHMETIC: [ChargePoint; 3] = [
    ChargePoint::IntegerArithmeticOperands,
    ChargePoint::IntegerArithmeticArithmetic,
    ChargePoint::IntegerArithmeticResultRetain,
];

#[test]
#[trace("FR-015-AC-11")]
fn an_imported_call_evaluates_its_arguments_then_charges_one_function_call_before_the_callee() {
    // `top(n) = callee(n + 1)` with `callee(x) = x + 10`: the root application
    // charges `function.call`, then `n + 1` charges its arithmetic, then the
    // imported application charges `function.call`, then `x + 10` its own.
    // `top(5) = callee(6) = 16`.
    let (result, meter) = env::call_across_packages(true, int(5), 1_000);
    let evaluation = result.expect("the imported call evaluates");
    assert_eq!(completed_int(&evaluation), Some(term::big(16)));
    let expected = [FC]
        .into_iter()
        .chain(ARITHMETIC)
        .chain([FC])
        .chain(ARITHMETIC)
        .collect::<Vec<_>>();
    assert_eq!(points(&meter), expected);
}

#[test]
#[trace("FR-015-AC-11")]
fn a_denied_imported_function_call_enters_no_callee() {
    // The root `function.call` and `n + 1` use 4 units; the imported
    // `function.call` is the fifth, so with 4 it is denied before the callee
    // charges anything.
    let (result, meter) = env::call_across_packages(true, int(5), 4);
    let evaluation = result.expect("evaluates");
    let record = family_incomplete(&evaluation).expect("incomplete");
    assert_eq!(record, FC);
    assert_eq!(
        points(&meter),
        [FC].into_iter().chain(ARITHMETIC).collect::<Vec<_>>()
    );
}

fn family_incomplete(evaluation: &filament_eval::Evaluation) -> Option<ChargePoint> {
    match &evaluation.outcome {
        filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Incomplete(record)) => {
            Some(record.charge_point)
        }
        _ => None,
    }
}

#[test]
#[trace("FR-015-AC-11")]
fn a_protocol_reference_is_refused_unsupported_at_its_node_with_no_charge() {
    let mut body = Body::new();
    body.add(
        NodeKind::ProtocolReference { protocol: 0 },
        ValueType::Boolean,
    );
    let (result, meter) = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    let evaluation = result.expect("evaluates");
    let (code, construct) = env::refusal(&evaluation).expect("a family refusal");
    assert_eq!(
        code,
        CatalogCode::new("unknown_required_feature", "unsupported-feature")
    );
    assert_eq!(construct.as_deref(), Some("protocol"));
    assert_eq!(
        evaluation.location,
        Some(ExpressionLocation::at(
            filament_semantic_value::location::ExpressionOwner::Expression,
            &[0]
        ))
    );
    assert!(points(&meter).is_empty());
}

#[test]
#[trace("FR-015-AC-11")]
fn a_step_read_without_a_protocol_position_is_refused_with_no_charge() {
    let mut body = Body::new();
    body.add(
        NodeKind::StepRead {
            field: StepIdentityField::Message,
            protocol: 0,
            node: construct::protocol_node_id(0),
        },
        ValueType::Boolean,
    );
    let (result, meter) = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    let evaluation = result.expect("evaluates");
    let (code, construct) = env::refusal(&evaluation).expect("a family refusal");
    assert_eq!(
        code,
        CatalogCode::new("unknown_required_feature", "unsupported-feature")
    );
    assert_eq!(construct.as_deref(), Some("step-read"));
    assert_eq!(
        evaluation.location,
        Some(ExpressionLocation::at(ExpressionOwner::Expression, &[0]))
    );
    assert!(points(&meter).is_empty());
}

/// The form a typed `Unsupported` reports for `body`'s first unhandled node.
fn unsupported_form(body: Body) -> (String, usize) {
    let (result, meter) = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    );
    let CallFailure::Unsupported(entry) = result.map(|_| ()).expect_err("typed Unsupported") else {
        panic!("expected Unsupported");
    };
    let UnsupportedCause::Untranslatable { construct, .. } = entry.cause else {
        panic!("expected an untranslatable construct");
    };
    (construct.name().to_owned(), points(&meter).len())
}

fn population(body: &mut Body) -> filament_checked::node::NodeId {
    body.literal(
        Value::Population(PopulationId::new(key(7))),
        ValueType::Population(Some(3)),
    )
}

fn reference_operand(body: &mut Body) -> filament_checked::node::NodeId {
    body.int(0)
}

fn relationship() -> DeclarationKey {
    DeclarationKey {
        package: "test/orders".into(),
        node: "owns".into(),
    }
}

/// One body builder per unsupported form.
type Case = (&'static str, Box<dyn Fn(&mut Body)>);

#[test]
#[trace("FR-015-AC-11")]
fn reads_without_an_answered_contract_stay_typed_unsupported_with_no_charge() {
    let cases: Vec<Case> = vec![
        (
            "all_instances",
            Box::new(|body: &mut Body| {
                let population = population(body);
                body.add(NodeKind::AllInstances { population }, ValueType::Boolean);
            }),
        ),
        (
            "lookup",
            Box::new(|body: &mut Body| {
                let population = population(body);
                let reference = reference_operand(body);
                body.add(
                    NodeKind::Lookup {
                        population,
                        reference,
                        absence: AbsenceMode::Undefined,
                    },
                    ValueType::Boolean,
                );
            }),
        ),
        (
            "navigate",
            Box::new(|body: &mut Body| {
                let reference = reference_operand(body);
                body.add(
                    NodeKind::Navigate {
                        reference,
                        relationship: relationship(),
                        role: "owner".into(),
                        near: EndSide::Source,
                        unique: true,
                    },
                    ValueType::Boolean,
                );
            }),
        ),
        (
            "reaches_end",
            Box::new(|body: &mut Body| {
                let source = reference_operand(body);
                let target = reference_operand(body);
                body.add(
                    NodeKind::ReachesEnd {
                        source,
                        target,
                        relationship: relationship(),
                        role: "owner".into(),
                        near: EndSide::Source,
                        population: None,
                    },
                    ValueType::Boolean,
                );
            }),
        ),
        (
            "place_reference",
            Box::new(|body: &mut Body| {
                let reference = reference_operand(body);
                body.add(
                    NodeKind::PlaceReference {
                        reference,
                        place: key(8),
                        slots: vec![],
                    },
                    ValueType::Boolean,
                );
            }),
        ),
        (
            "dispatch",
            Box::new(|body: &mut Body| {
                let receiver = reference_operand(body);
                body.add(
                    NodeKind::Dispatch {
                        receiver,
                        table: 0,
                        operation: 0,
                        arguments: vec![],
                    },
                    ValueType::Boolean,
                );
            }),
        ),
    ];
    for (form, build) in cases {
        let mut body = Body::new();
        build(&mut body);
        assert_eq!(unsupported_form(body), (form.to_owned(), 0), "{form}");
    }
}

#[trace("FR-015-AC-11")]
#[test]
#[trace("FR-015-AC-11")]
fn every_environment_kind_gives_its_hand_derived_result_and_charge_list() {
    // `imported_call` (arguments first, one child request, one `function.call`
    // each, a denied call enters no callee), `protocol_reference` and
    // `step_read` (each refused at its node with no charge).
    an_imported_call_evaluates_its_arguments_then_charges_one_function_call_before_the_callee();
    a_denied_imported_function_call_enters_no_callee();
    a_protocol_reference_is_refused_unsupported_at_its_node_with_no_charge();
    a_step_read_without_a_protocol_position_is_refused_with_no_charge();
}
