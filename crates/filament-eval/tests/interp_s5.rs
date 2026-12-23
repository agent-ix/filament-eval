// SPDX-License-Identifier: AGPL-3.0-or-later
//! Environment nodes (S5): imported calls, protocol references and step reads,
//! and the environment kinds left typed `Unsupported`.
//!
//! Every expectation is derived by hand from FR-403: an imported call
//! evaluates its arguments left to right, then enters the callee; a protocol
//! reference and a step read have no subject or protocol position on the
//! `Value`-family entry, so each is refused (FR-403 "A protocol reference",
//! FR-828).

#[path = "support_family/environment.rs"]
mod env;
#[path = "support/term.rs"]
mod term;

use filament_checked::key::DeclarationKey;
use filament_checked::node::{EndSide, StepIdentityField};
use filament_checked::NodeKind;
use filament_eval::{CallFailure, UnsupportedCause};
use filament_exact::{PopulationId, Value, ValueType};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::catalog::CatalogCode;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;
use term::{bounds, completed_int, evaluate, expression, int, key, storage, Body, Package};

#[test]
#[trace("FR-015-AC-11")]
fn an_imported_call_evaluates_its_arguments_then_enters_the_callee() {
    // `top(n) = callee(n + 1)` with `callee(x) = x + 10`: `top(5) = callee(6) = 16`.
    let result = env::call_across_packages(true, int(5));
    let evaluation = result.expect("the imported call evaluates");
    assert_eq!(completed_int(&evaluation), Some(term::big(16)));
}

#[test]
#[trace("FR-015-AC-11")]
fn a_protocol_reference_is_refused_unsupported_at_its_node() {
    let mut body = Body::new();
    body.add(
        NodeKind::ProtocolReference { protocol: 0 },
        ValueType::Boolean,
    );
    let result = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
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
}

#[test]
#[trace("FR-015-AC-11")]
fn a_step_read_without_a_protocol_position_is_refused() {
    let mut body = Body::new();
    body.add(
        NodeKind::StepRead {
            field: StepIdentityField::Message,
            protocol: 0,
            node: filament_checked::model::protocol::ProtocolNodeId::new(0),
        },
        ValueType::Boolean,
    );
    let result = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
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
}

/// The form a typed `Unsupported` reports for `body`'s first unhandled node.
fn unsupported_form(body: Body) -> String {
    let result = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    let CallFailure::Unsupported(entry) = result.map(|_| ()).expect_err("typed Unsupported") else {
        panic!("expected Unsupported");
    };
    let UnsupportedCause::Untranslatable { construct, .. } = entry.cause else {
        panic!("expected an untranslatable construct");
    };
    construct.name().to_owned()
}

fn population(body: &mut Body) -> filament_checked::node::NodeId {
    body.literal(
        Value::Population(
            PopulationId::construct(key(7), &bounds(), &storage()).expect("a population id"),
        ),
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
fn reads_without_an_answered_contract_stay_typed_unsupported() {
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
        assert_eq!(unsupported_form(body), form, "{form}");
    }
}

#[trace("FR-015-AC-11")]
#[test]
#[trace("FR-015-AC-11")]
fn every_environment_kind_gives_its_hand_derived_result() {
    // `imported_call`, `protocol_reference` and `step_read`.
    an_imported_call_evaluates_its_arguments_then_enters_the_callee();
    a_protocol_reference_is_refused_unsupported_at_its_node();
    a_step_read_without_a_protocol_position_is_refused();
}
