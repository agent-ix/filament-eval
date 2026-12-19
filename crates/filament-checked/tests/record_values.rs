// SPDX-License-Identifier: AGPL-3.0-or-later
//! The values the moved checked records offer their readers (FR-400, "What a
//! moved record offers").
#![cfg(feature = "construct")]

mod common;

use std::collections::BTreeMap;

use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::domain_package::DomainPackageRef;
use filament_checked::model::hyper::HyperIdentity;
use filament_checked::model::observation::Observation;
use filament_checked::model::probabilistic::{
    Bound, ModelSubjectRef, ProbForm, ProbScheduler, ReachTarget,
};
use filament_checked::model::protocol::{ControlStep, ProtocolNodeId};
use filament_checked::model::refinement::{
    CheckedRefinement, CheckedStepClass, CheckedStepRow, CheckedStepTarget,
    RefinementEmissionFailure,
};
use filament_checked::model::temporal::{TemporalProfile, TimeSourceKind};
use filament_checked::node::CheckedLiteral;
use filament_checked::{CheckedBody, NodeKind};
use filament_exact::{
    EffectiveId, NodeKey, Rational, Value,
    ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner, OperationClauseKind};
use filament_semantic_value::protocol::ProtocolNodeKind;
use filament_semantic_value::quantity::{IdentifiedUnit, UnitTable};
use filament_semantic_value::semantic_node::IDENTITY_LIMITS;
use filament_semantic_value::temporal::StateClauseKind;
use filament_semantic_value::unit::{DimensionNode, NominalDeclaration, UnitGraph, UnitNode};
use ix_trace_rs::trace;

fn node(name: &str) -> NodeKey {
    common::node_key("records", name, 0)
}

fn declaration(name: &str) -> DeclarationKey {
    DeclarationKey {
        package: "test/orders".to_owned(),
        node: name.to_owned(),
    }
}

fn effective(name: &str) -> EffectiveId {
    common::effective("test/orders", name)
}

fn location(name: &str) -> ExpressionLocation {
    ExpressionLocation::root(ExpressionOwner::TypeDeclaration {
        name: name.to_owned(),
    })
}

fn body() -> CheckedBody {
    construct::checked_body(
        construct::body_identity(),
        vec![construct::node(
            NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
            ValueType::Boolean,
            location("body"),
        )],
    )
    .expect("a root")
}

fn rational(value: i64) -> Rational {
    common::rational(value)
}

fn second() -> IdentifiedUnit {
    let dimensions = BTreeMap::from([(
        node("time"),
        DimensionNode::checked(vec![], NominalDeclaration::default()).expect("a base dimension"),
    )]);
    let units = BTreeMap::from([(
        node("second"),
        UnitNode::checked(
            node("time"),
            None,
            rational(1),
            rational(0),
            NominalDeclaration::default(),
        )
        .expect("a root unit"),
    )]);
    let graph = UnitGraph::from_checked_nodes(&dimensions, &units, &common::bounds(), &common::storage())
        .expect("an admitted graph");
    let unit = UnitTable::declared(&graph, &common::bounds(), &common::storage())
        .expect("a unit table")
        .into_iter()
        .next()
        .expect("the declared unit");
    IdentifiedUnit::new(
        unit,
        IDENTITY_LIMITS,
        &common::bounds(),
        &common::storage(),
    )
    .expect("within bounds")
    .expect("an identified unit")
}

#[trace("FR-400-AC-31")]
#[test]
fn a_checked_expression_returns_its_formed_units() {
    let expression =
        construct::checked_expression(vec![], body(), 0, construct::formed_units(vec![second()]));
    assert_eq!(expression.formed_units().units(), [second()]);
}

#[trace("FR-400-AC-32")]
#[test]
fn protocol_node_keys_return_every_identity() {
    let nodes = BTreeMap::from([(ProtocolNodeId::new(1), node("run"))]);
    let channels = BTreeMap::from([("orders".to_owned(), node("channel"))]);
    let roles = BTreeMap::from([("clerk".to_owned(), node("role"))]);
    let binder = construct::checked_protocol_binder_key(
        "item".to_owned(),
        0,
        None,
        node("binder"),
        node("integer"),
    );
    let bindings =
        construct::checked_protocol_expression_bindings(location("guard"), vec![binder.clone()]);
    let keys = construct::checked_protocol_node_keys(
        Some(node("clause")),
        nodes.clone(),
        channels.clone(),
        roles.clone(),
        BTreeMap::new(),
        Some(node("terminal")),
        vec![],
        vec![bindings],
    );
    assert_eq!(keys.nodes(), &nodes);
    assert_eq!(keys.channels(), &channels);
    assert_eq!(keys.roles(), &roles);
    assert_eq!(keys.terminal(), Some(&node("terminal")));
    let [expression] = keys.expressions() else {
        panic!("one expression binding");
    };
    assert_eq!(expression.location(), &location("guard"));
    assert_eq!(expression.binders(), [binder]);
}

/// Every protocol node kind with the step a protocol system takes for it.
const STEPS: [(ProtocolNodeKind, ControlStep); 17] = {
    use ControlStep as S;
    use ProtocolNodeKind as K;
    [
        (K::Send, S::Send),
        (K::Receive, S::Receive),
        (K::Attempt, S::Attempt),
        (K::Effect, S::Event),
        (K::Event, S::Event),
        (K::Commit, S::Event),
        (K::Finish, S::Finish),
        (K::CompensateTemplate, S::CompensationTemplate),
        (K::Sequence, S::Sequence),
        (K::Choice, S::Choice),
        (K::Parallel, S::Parallel),
        (K::Repeat, S::Repeat),
        (K::Branch, S::Branch),
        (K::Case, S::Case),
        (K::Await, S::Await),
        (K::Check, S::Check),
        (K::Fence, S::Fence),
    ]
};

#[trace("FR-400-AC-33", "FR-400-AC-34")]
#[test]
fn every_protocol_node_kind_reads_back_and_steps() {
    for (kind, step) in STEPS {
        let control = construct::checked_control(
            ProtocolNodeId::new(0),
            kind,
            "node".to_owned(),
            vec![],
            vec![],
            false,
        );
        assert_eq!(control.kind(), kind);
        assert_eq!(control.step(), step, "{kind:?}");
    }
}

#[trace("FR-400-AC-35")]
#[test]
fn a_model_relation_returns_its_component_reads() {
    let reads = BTreeMap::from([
        (location("left"), (0, Observation::Pre)),
        (location("right"), (1, Observation::Post)),
    ]);
    let relation = construct::checked_model_relation(
        "relation".to_owned(),
        vec![],
        vec![],
        body(),
        vec![],
        reads.clone(),
        construct::temporal_claim(BTreeMap::new(), false, vec![], Default::default(), true),
        None,
        None,
        Vec::new(),
    );
    assert_eq!(relation.component_reads(), &reads);
}

#[trace("FR-400-AC-39")]
#[test]
fn state_and_operation_clauses_lend_their_observation_maps() {
    let expected = BTreeMap::from([
        (location("a"), Observation::Pre),
        (location("b"), Observation::Post),
    ]);
    let observations = || construct::observations(expected.clone().into_iter().collect());
    let state = construct::checked_state_clause(
        "clause".to_owned(),
        StateClauseKind::Postcondition,
        effective("Order"),
        None,
        vec![],
        body(),
        0,
        observations(),
        node("clause"),
        common::origin("claim", 0),
        false,
        vec![],
    );
    let operation = construct::checked_operation_clause(
        declaration("Order/advance"),
        effective("Order"),
        "advance".to_owned(),
        OperationClauseKind::Ensures,
        0,
        vec![],
        body(),
        observations(),
        0,
        false,
    );
    assert_eq!(state.read_observations(), &expected);
    assert_eq!(operation.read_observations(), &expected);
}

fn hyper_identity(universal: &[u8], existential: &[u8]) -> HyperIdentity {
    construct::hyper_identity(
        vec!["V".to_owned()],
        vec![],
        vec![],
        universal.to_vec(),
        existential.to_vec(),
        vec![],
        vec![7],
    )
}

#[trace("FR-400-AC-40")]
#[test]
fn either_match_conjunction_distinguishes_hyper_identities() {
    let identity = hyper_identity(&[1], &[2]);
    assert_eq!(identity, hyper_identity(&[1], &[2]));
    assert_ne!(identity, hyper_identity(&[3], &[2]));
    assert_ne!(identity, hyper_identity(&[1], &[3]));
    assert_eq!(identity.mu_universal(), [1]);
    assert_eq!(identity.mu_existential(), [2]);
}

#[trace("FR-400-AC-51")]
#[test]
fn a_hyper_object_parameter_returns_and_compares_its_alias() {
    let parameter = |alias: &str| {
        construct::hyper_object_parameter("v".to_owned(), alias.to_owned(), effective("Order"))
    };
    assert_eq!(parameter("V").alias(), "V");
    assert_eq!(parameter("V"), parameter("V"));
    assert_ne!(parameter("V"), parameter("W"));
}

#[trace("FR-400-AC-52")]
#[test]
fn a_refinement_returns_its_concrete_object_types_in_order() {
    let types = vec![effective("Second"), effective("First")];
    let refinement = construct::checked_refinement(
        "r".to_owned(),
        "A".to_owned(),
        "C".to_owned(),
        vec![],
        vec![],
        vec![],
        vec![],
        None,
        None,
        None,
        None,
        None,
        false,
        None,
        types.clone(),
    );
    assert_eq!(refinement.concrete_object_types(), types);
}

#[trace("FR-400-AC-71")]
#[test]
fn a_model_relation_returns_its_execution_aliases() {
    let aliases = vec!["right".to_owned(), "left".to_owned()];
    let relation = construct::checked_model_relation(
        "relation".to_owned(),
        vec![],
        vec![],
        body(),
        vec![],
        BTreeMap::new(),
        construct::temporal_claim(BTreeMap::new(), false, vec![], Default::default(), true),
        None,
        None,
        aliases.clone(),
    );
    assert_eq!(relation.execution_aliases(), aliases);
}

fn emitting_refinement(
    steps: Vec<CheckedStepRow>,
    failure: Option<RefinementEmissionFailure>,
) -> CheckedRefinement {
    construct::checked_refinement(
        "r".to_owned(),
        "A".to_owned(),
        "C".to_owned(),
        vec![],
        vec![],
        steps,
        vec![],
        Some(node("refinement")),
        None,
        None,
        None,
        None,
        true,
        failure,
        vec![],
    )
}

#[trace("FR-400-AC-72")]
#[test]
fn a_refinement_returns_its_step_spellings_and_emission_outcome() {
    let step = |spelling: &str| {
        construct::checked_refinement_step(
            CheckedStepClass::Trigger,
            CheckedStepTarget::Stutter,
            spelling.to_owned(),
        )
    };
    let emitted = emitting_refinement(vec![step("second => stutter"), step("first")], None);
    let spellings: Vec<_> = emitted
        .steps()
        .iter()
        .map(CheckedStepRow::spelling)
        .collect();
    assert_eq!(spellings, ["second => stutter", "first"]);
    let emission = emitted.emission().expect("an emitted refinement");
    assert_eq!(emission.identity(), &node("refinement"));
    assert!(emission.proof_eligible());

    for failure in [
        RefinementEmissionFailure::MissingSubject,
        RefinementEmissionFailure::MissingRows,
        RefinementEmissionFailure::Encoding,
    ] {
        let refused = emitting_refinement(vec![], Some(failure));
        assert_eq!(refused.emission(), Err(failure));
    }
}

#[trace("FR-400-AC-53")]
#[test]
fn a_time_source_reference_returns_its_kind_and_tick_operation_key() {
    let tick = || TimeSourceKind::Tick {
        operation: "tick".to_owned(),
        period: rational(5),
    };
    let reference = construct::checked_time_source_ref(
        "M".to_owned(),
        node("model"),
        tick(),
        Some(declaration("Clock/tick")),
        None,
        "s".to_owned(),
        node("unit"),
        node("time"),
    );
    assert_eq!(reference.source(), &tick());
    assert_eq!(
        reference.tick_operation_key(),
        Some(&declaration("Clock/tick"))
    );
    assert_eq!(reference.model(), "M");
    assert_eq!(reference.model_node(), &node("model"));
    let dense = construct::checked_time_source_ref(
        "M".to_owned(),
        node("model"),
        TimeSourceKind::Dense,
        None,
        None,
        "s".to_owned(),
        node("unit"),
        node("time"),
    );
    assert_eq!(dense.source(), &TimeSourceKind::Dense);
    assert_eq!(dense.tick_operation_key(), None);
}

fn subject() -> ModelSubjectRef {
    ModelSubjectRef {
        alias: "M".to_owned(),
        package: DomainPackageRef {
            identity: "test/orders".to_owned(),
        },
    }
}

#[trace("FR-400-AC-54")]
#[test]
fn a_probabilistic_claim_returns_its_subject_alias_and_package() {
    let claim = construct::checked_probabilistic_claim(
        "claim".to_owned(),
        subject(),
        TemporalProfile::InfiniteTrace,
        ProbScheduler::Every,
        vec![],
        construct::claim_activation(None, None, None),
        ProbForm::Reach {
            bound: Bound::AtLeast(rational(1)),
            target: ReachTarget::Always(construct::checked_probabilistic_predicate(
                None,
                Some((
                    filament_semantic_value::provenance::OccurrenceKey::new(
                        node("claim"),
                        common::origin("claim", 0),
                    ),
                    node("predicate"),
                )),
                0,
            )),
        },
        None,
        None,
        None,
    );
    assert_eq!(claim.subject().alias, "M");
    assert_eq!(claim.subject().package.identity, "test/orders");
}

fn workload(model: &str, package: &str) -> filament_checked::model::task::Workload {
    construct::workload(
        0,
        "w".to_owned(),
        model.to_owned(),
        package.to_owned(),
        None,
        vec![],
    )
}

#[trace("FR-400-AC-55", "FR-480-AC-20")]
#[test]
fn a_subject_owns_only_its_alias_on_its_package() {
    let subject = subject();
    let key = declaration("Order/advance");
    let foreign = DeclarationKey {
        package: "test/other".to_owned(),
        ..key.clone()
    };
    assert!(subject.owns("M", "test/orders"));
    assert!(!subject.owns("N", "test/orders"));
    assert!(!subject.owns("M", "test/other"));
    assert!(subject.owns_operation("M", &key));
    assert!(!subject.owns_operation("N", &key));
    assert!(!subject.owns_operation("M", &foreign));
    assert!(subject.owns_workload(&workload("M", "test/orders")));
    assert!(!subject.owns_workload(&workload("N", "test/orders")));
    assert!(!subject.owns_workload(&workload("M", "test/other")));
}

#[trace("FR-400-AC-56")]
#[test]
fn a_workload_returns_its_package_without_a_model_key() {
    let workload = workload("M", "test/orders");
    assert_eq!(workload.model_key(), None);
    assert_eq!(workload.package(), "test/orders");
}
