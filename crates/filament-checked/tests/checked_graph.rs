// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checked graph's lookups, their charges and its constructed content.
#![cfg(feature = "construct")]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use filament_checked::budget::{
    admit_location_match_with_work, location_equal_with_work, GraphBudget,
};
use filament_checked::construct;
use filament_checked::key::DeclarationKey;
use filament_checked::model::correspondence::CorrespondenceConflict;
use filament_checked::model::domain_package::DomainPackageRef;
use filament_checked::model::hyper::{decodable_argument, STUTTER_TEXT};
use filament_checked::model::semantic_graph::Operator;
use filament_checked::model::terminal::{TerminalDeclaration, TerminalKeys};
use filament_checked::model::time_unit::TimeUnitScale;
use filament_checked::node::{CheckedLiteral, NodeKind};
use filament_checked::{CheckedBody, CheckedGraph};
use filament_exact::{
    Integer, NodeKey, Origin, Rational,
    Value, ValueType,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::checking::CheckingLimits;
use filament_semantic_value::declaration::TypeEnvironment;
use filament_semantic_value::enumeration::EnumMemberIndex;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::trace;

fn node(name: &str) -> NodeKey {
    common::node_key("pkg", name, 0)
}

fn declaration(name: &str) -> DeclarationKey {
    DeclarationKey {
        package: "test/orders".to_owned(),
        node: name.to_owned(),
    }
}

fn origin(ordinal: u64) -> Origin {
    common::origin("expression", ordinal)
}

/// A location whose owner name is `f`, so each side of a comparison costs one
/// unit, one name byte and one per path step.
fn location(path: &[usize]) -> ExpressionLocation {
    ExpressionLocation::at(
        ExpressionOwner::Body {
            function: "f".to_owned(),
            index: 0,
        },
        path,
    )
}

fn body(identity: filament_checked::BodyIdentity) -> CheckedBody {
    let literal = construct::node(
        NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
        ValueType::Boolean,
        location(&[]),
    );
    construct::checked_body(identity, vec![literal]).expect("one node")
}

fn scope(
    imports: Vec<filament_checked::model::scope::ImportedGraph>,
) -> filament_checked::model::scope::CheckedScopeView {
    construct::checked_scope_view(
        TypeEnvironment::default(),
        Vec::new(),
        Vec::new(),
        construct::operation_table(),
        BTreeMap::new(),
        false,
        EnumMemberIndex::default(),
        Vec::new(),
        imports,
    )
}

fn parts(package: &str) -> construct::CheckedGraphParts {
    construct::CheckedGraphParts {
        package_name: package.to_owned(),
        scope: scope(Vec::new()),
        functions: construct::checked_functions(Vec::new()),
        dispatch_tables: Vec::new(),
        occurrences: construct::occurrence_map(Vec::new()),
        model_correspondence: construct::model_correspondence(),
        type_nodes: BTreeMap::new(),
        semantic_graph: construct::semantic_graph_projection(Vec::new()),
        node_keys: construct::node_key_table(Vec::new()),
        effective_limits: CheckingLimits::default(),
        model_selections: Vec::new(),
        protocol_population_types: BTreeMap::new(),
        state_clauses: Vec::new(),
        operation_clauses: Vec::new(),
        type_invariants: Vec::new(),
        terminals: Vec::new(),
        timed_models: Vec::new(),
        refinements: Vec::new(),
        protocols: Vec::new(),
        protocol_node_keys: BTreeMap::new(),
        temporal_clauses: Vec::new(),
        hyper_clauses: Vec::new(),
        step_relations: Vec::new(),
        state_graph_claims: Vec::new(),
        probabilistic: construct::checked_probabilistic_model(
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
        task_sets: construct::checked_task_sets(Vec::new(), Vec::new(), Vec::new(), Vec::new()),
        operation_frames: Vec::new(),
        population_domains: BTreeMap::new(),
        population_bounds: Vec::new(),
        population_keys: BTreeMap::new(),
        declaration_keys: BTreeSet::new(),
        time_sources: Vec::new(),
        time_units: construct::time_unit_table(false, BTreeSet::new(), BTreeMap::new()),
        model_packages: BTreeMap::new(),
        model_objects: BTreeMap::new(),
        model_owners: BTreeMap::new(),
        owner_types: BTreeMap::new(),
        object_types: BTreeMap::new(),
        object_nodes: BTreeMap::new(),
        claim_populations: BTreeMap::new(),
    }
}

fn graph(parts: construct::CheckedGraphParts) -> CheckedGraph {
    construct::checked_graph(construct::graph_identity(), parts)
}

/// One location holding a leaf node's occurrence, then an application's.
fn points() -> construct::CheckedGraphParts {
    let mut parts = parts("pkg");
    parts.occurrences = construct::occurrence_map(vec![
        (OccurrenceKey::new(node("a"), origin(0)), location(&[0])),
        (OccurrenceKey::new(node("b"), origin(0)), location(&[0])),
        (OccurrenceKey::new(node("a"), origin(1)), location(&[])),
    ]);
    parts.semantic_graph = construct::semantic_graph_projection(vec![
        (node("a"), construct::projected_node(true, None, None)),
        (
            node("b"),
            construct::projected_node(false, Some(Operator::Binary), None),
        ),
    ]);
    parts
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Charge {
    Work(u64),
    Compare(NodeKey, NodeKey, u64),
}

/// Records every admission and refuses the one at `deny`.
#[derive(Default)]
struct Recording {
    log: Vec<Charge>,
    deny: Option<usize>,
}

impl Recording {
    fn admit(&mut self, charge: Charge) -> Result<(), usize> {
        if self.deny == Some(self.log.len()) {
            return Err(self.log.len());
        }
        self.log.push(charge);
        Ok(())
    }
}

impl GraphBudget for Recording {
    type Error = usize;
    fn work(&mut self, units: u64) -> Result<(), usize> {
        self.admit(Charge::Work(units))
    }
    fn compare(&mut self, left: &NodeKey, right: &NodeKey, count: u64) -> Result<(), usize> {
        self.admit(Charge::Compare(left.clone(), right.clone(), count))
    }
}

fn units(count: usize) -> Vec<Charge> {
    vec![Charge::Work(1); count]
}

/// A projection lookup of `key` over the two held keys.
fn projection_scan(key: &str) -> Vec<Charge> {
    let mut log = units(2);
    log.push(Charge::Compare(node("a"), node(key), 1));
    log.extend(units(1));
    log.push(Charge::Compare(node("b"), node(key), 1));
    log.extend(units(1));
    log
}

/// A projection lookup scans every held key, so a present and an absent key
/// are charged alike.
#[trace("FR-400-AC-63")]
#[test]
fn a_projection_lookup_charges_a_present_and_an_absent_key_alike() {
    let graph = graph(points());
    for (key, held) in [("a", true), ("c", false)] {
        let mut budget = Recording::default();
        let found = graph
            .semantic_graph()
            .node_with_budget(&node(key), &mut budget)
            .expect("an unrefused lookup");
        assert_eq!(found.is_some(), held, "{key}");
        assert_eq!(budget.log, projection_scan(key), "{key}");
    }
}

/// FR-226-AC-13: a point lookup admits the location match, then every held
/// location's equality in ascending order, then one projection scan per row up
/// to the first application, which it returns.
#[trace("FR-226-AC-13", "FR-226-AC-16")]
#[test]
fn a_point_lookup_admits_its_charges_in_order_and_picks_the_application() {
    let graph = graph(points());
    let mut budget = Recording::default();
    let found = graph.diagnostic_point_at_with_budget(&location(&[0]), &mut budget);
    assert_eq!(found, Ok(Some((&node("b"), &origin(0)))));

    // Match: both sides of `[0]` (1 + 1 byte + 1 step). Then one unit, then
    // per location one unit and both sides' equality, and the end unit.
    let mut expected = units(6);
    expected.extend(units(1));
    expected.extend(units(1 + 5)); // the root location against `[0]`
    expected.extend(units(1 + 6)); // `[0]` against `[0]`
    expected.extend(units(1));
    expected.extend(units(1));
    expected.extend(projection_scan("a"));
    expected.extend(units(1));
    expected.extend(projection_scan("b"));
    assert_eq!(budget.log, expected);
}

/// FR-226-AC-13: a refusal at any admission, comparisons included, is returned
/// unchanged and nothing more is admitted.
#[trace("FR-226-AC-13")]
#[test]
fn a_refusal_at_any_admission_stops_the_point_lookup() {
    let graph = graph(points());
    let mut full = Recording::default();
    graph
        .diagnostic_point_at_with_budget(&location(&[0]), &mut full)
        .expect("an unrefused lookup");
    for step in 0..full.log.len() {
        let mut budget = Recording {
            log: Vec::new(),
            deny: Some(step),
        };
        let found = graph.diagnostic_point_at_with_budget(&location(&[0]), &mut budget);
        assert_eq!(found, Err(step));
        assert_eq!(budget.log, full.log[..step]);
    }
}

/// FR-226-AC-16: every location is visited once, ascending, with the first
/// application there, else the first row; an unrecorded location has none.
#[trace("FR-226-AC-13", "FR-226-AC-16")]
#[test]
fn every_location_is_visited_with_its_point() {
    let graph = graph(points());
    let mut seen = Vec::new();
    let visited: Result<(), usize> =
        graph.try_for_each_diagnostic_point(&mut Recording::default(), &mut |at, point, _| {
            seen.push((
                at.path(),
                point.map(|(node, origin)| (node.clone(), origin.clone())),
            ));
            Ok(())
        });
    assert_eq!(visited, Ok(()));
    assert_eq!(
        seen,
        vec![
            (vec![], Some((node("a"), origin(1)))),
            (vec![0], Some((node("b"), origin(0)))),
        ]
    );
    assert_eq!(
        graph.diagnostic_point_at_with_budget(&location(&[7]), &mut Recording::default()),
        Ok(None)
    );
}

/// The location helpers charge each side its owner name and path length.
#[trace("FR-226-AC-13")]
#[test]
fn location_comparison_charges_owner_name_and_depth() {
    let mut log = Vec::new();
    let mut work = |units: u64| {
        log.push(units);
        Ok::<(), ()>(())
    };
    assert_eq!(
        location_equal_with_work(&location(&[1, 2]), &location(&[]), &mut work),
        Ok(false)
    );
    admit_location_match_with_work(&location(&[1]), &mut work).expect("admitted");
    assert_eq!(log, vec![1; 4 + 2 + 6]);
}

/// Occurrences resolve by node and origin, and list by location in the
/// checker's order.
#[test]
fn occurrences_resolve_by_node_and_by_location() {
    let graph = graph(points());
    let map = graph.occurrences();
    assert_eq!(map.resolve(&node("a"), &origin(0)), Some(&location(&[0])));
    assert_eq!(map.resolve(&node("a"), &origin(1)), Some(&location(&[])));
    assert_eq!(map.resolve(&node("a"), &origin(2)), None);
    assert_eq!(map.resolve(&node("c"), &origin(0)), None);
    assert_eq!(
        map.at(&location(&[0])),
        [(node("a"), origin(0)), (node("b"), origin(0))]
    );
    assert!(map.at(&location(&[7])).is_empty());
}

#[test]
fn the_projection_answers_value_tag_operator_and_parameters() {
    let projection = construct::semantic_graph_projection(vec![(
        node("f"),
        construct::projected_node(false, None, Some(vec![node("x"), node("y")])),
    )]);
    let found = projection.node(&node("f")).expect("a held node");
    assert!(!found.is_value_node());
    assert_eq!(found.application(), None);
    assert_eq!(
        found.function_parameters(),
        Some(&[node("x"), node("y")][..])
    );
    assert!(projection.node(&node("x")).is_none());
}

/// FR-226-AC-13: clones and rebound graphs keep the token; an equal graph
/// built apart has another.
#[trace("FR-226-AC-13", "FR-400-AC-68")]
#[test]
fn clones_and_rebound_graphs_share_the_identity_token() {
    let original = graph(points());
    let apart = graph(points());
    assert!(original.shares_checked_owner_with(&original.clone()));
    assert!(!original.shares_checked_owner_with(&apart));
    assert_eq!(format!("{:?}", original.identity()), "GraphIdentity");

    let claim = OccurrenceKey::new(node("r"), origin(0));
    let rebound = construct::rebind_step_relations(
        &original,
        construct::StepBindingParts {
            step_relations: Vec::new(),
            occurrences: construct::occurrence_map(Vec::new()),
            semantic_graph: construct::semantic_graph_projection(Vec::new()),
            claim_populations: BTreeMap::from([(claim.clone(), Ok(BTreeSet::new()))]),
        },
    );
    assert!(original.shares_checked_owner_with(&rebound));
    assert_eq!(rebound.package_name(), "pkg");
    assert!(rebound.occurrences().at(&location(&[0])).is_empty());
    assert!(!original.occurrences().at(&location(&[0])).is_empty());
    assert_eq!(
        rebound.claim_populations(&claim),
        Some(Ok(&BTreeSet::new()))
    );
    assert_eq!(original.claim_populations(&claim), None);
}

#[test]
fn a_graph_with_replaced_temporal_clauses_keeps_the_identity_token() {
    let original = graph(points());
    let replaced = construct::replace_temporal_clauses(&original, Vec::new());
    assert!(original.shares_checked_owner_with(&replaced));
    assert_eq!(replaced.package_name(), "pkg");
    assert!(replaced.temporal_clauses().is_empty());
    assert_eq!(
        replaced.occurrences().at(&location(&[0])),
        original.occurrences().at(&location(&[0]))
    );
}

#[test]
fn an_expression_record_belongs_to_the_graph_whose_token_it_carries() {
    let owner = graph(parts("pkg"));
    let record = construct::expression_record(
        owner.identity().clone(),
        construct::checked_expression(
            Vec::new(),
            body(construct::body_identity()),
            0,
            construct::formed_units(Vec::new()),
        ),
        CheckingLimits::new(3),
    );
    assert!(record.is_from_graph(&owner.clone()));
    assert!(!record.is_from_graph(&graph(parts("pkg"))));
    assert_eq!(record.effective_limits(), CheckingLimits::new(3));
    assert_eq!(record.term().slots(), 0);
}

/// Imports are read in the order supplied, the first exporting entry wins, and
/// each graph keeps its token.
#[trace("FR-400-AC-67")]
#[test]
fn imports_keep_order_first_match_and_the_imported_token() {
    let first = Arc::new(graph(parts("first")));
    let second = Arc::new(graph(parts("second")));
    let mut importer = parts("importer");
    importer.scope = scope(vec![
        construct::imported_graph(Arc::clone(&first), vec![node("shared")]),
        construct::imported_graph(Arc::clone(&second), vec![node("shared"), node("own")]),
    ]);
    let importer = graph(importer);
    let read: Vec<_> = importer
        .scope()
        .imported_graphs()
        .map(CheckedGraph::package_name)
        .collect();
    assert_eq!(read, ["first", "second"]);
    let shared = importer
        .scope()
        .imported_graph(&node("shared"))
        .expect("an exporter");
    assert!(shared.shares_checked_owner_with(&first));
    let own = importer
        .scope()
        .imported_graph(&node("own"))
        .expect("an exporter");
    assert!(own.shares_checked_owner_with(&second));
    assert!(importer.scope().imported_graph(&node("none")).is_none());
}

/// FR-303-AC-1 to AC-3.
#[trace("FR-303-AC-1", "FR-303-AC-2", "FR-303-AC-3", "FR-088-AC-2")]
#[test]
fn the_correspondence_stays_one_to_one() {
    let mut correspondence = construct::model_correspondence();
    let record = construct::record_correspondence;
    assert_eq!(
        record(&mut correspondence, node("n"), declaration("d")),
        Ok(())
    );
    assert_eq!(
        record(&mut correspondence, node("n"), declaration("d")),
        Ok(())
    );
    assert_eq!(
        record(&mut correspondence, node("n"), declaration("e")),
        Err(Box::new(CorrespondenceConflict::NodeRebound {
            node: node("n"),
            recorded: declaration("d"),
            offered: declaration("e"),
        }))
    );
    assert_eq!(
        record(&mut correspondence, node("m"), declaration("d")),
        Err(Box::new(CorrespondenceConflict::DeclarationRebound {
            declaration: declaration("d"),
            recorded: node("n"),
            offered: node("m"),
        }))
    );
    let mut parts = parts("pkg");
    parts.model_correspondence = correspondence;
    let graph = graph(parts);
    assert_eq!(
        graph.resolve_declaration(&node("n")),
        Some(&declaration("d"))
    );
    assert_eq!(graph.resolve_declaration(&node("m")), None);
}

/// FR-226-AC-13: retained keys are found by the body's own token, and the
/// authentication charges one unit plus one per held body.
#[trace("FR-226-AC-13")]
#[test]
fn retained_node_keys_belong_to_one_body_token() {
    let retained = body(construct::body_identity());
    let other = body(construct::body_identity());
    let mut parts = parts("pkg");
    parts.node_keys = construct::node_key_table(vec![(
        retained.identity().clone(),
        vec![Some(node("literal"))],
    )]);
    let graph = graph(parts);
    assert_eq!(graph.node_key(retained.root()), Some(&node("literal")));
    assert_eq!(graph.node_key(other.root()), None);
    for (candidate, owned) in [(&retained, true), (&other, false)] {
        let mut charged = 0;
        let answer = graph.authenticates_checked_body_with_work(candidate, &mut |units| {
            charged += units;
            Ok::<(), ()>(())
        });
        assert_eq!(answer, Ok(owned));
        assert_eq!(charged, 2);
    }
}

/// FR-226-AC-13: the function and protocol lookups admit their work first.
#[trace("FR-226-AC-13", "FR-226-AC-16")]
#[test]
fn join_function_and_protocol_key_lookups_admit_their_work() {
    let function = |name: &str| {
        construct::checked_function(
            node(name),
            name.to_owned(),
            Vec::new(),
            ValueType::Boolean,
            body(construct::body_identity()),
            0,
            construct::formed_units(Vec::new()),
            true,
            false,
        )
    };
    let mut parts = parts("pkg");
    parts.functions = construct::checked_functions(vec![function("g"), function("f")]);
    parts.protocol_node_keys = BTreeMap::from([("ab".to_owned(), Default::default())]);
    let graph = graph(parts);

    let mut work = 0;
    let mut compared = Vec::new();
    let found = graph.diagnostic_join_function_with_work(
        &node("f"),
        &mut |units| {
            work += units;
            Ok::<(), ()>(())
        },
        &mut |held, wanted| {
            compared.push((held.clone(), wanted.clone()));
            Ok(())
        },
    );
    assert!(found.expect("admitted").is_some());
    assert_eq!(work, 4);
    let held = |name: &str| (node(name), node("f"));
    assert_eq!(compared, [held("f"), held("f"), held("g"), held("g")]);

    let mut work = 0;
    let keys = graph.diagnostic_protocol_keys_with_work("xyz", &mut |units| {
        work += units;
        Ok::<(), ()>(())
    });
    assert_eq!(keys, Ok(None));
    // One unit, then per name one unit, one more, and each byte of both
    // texts, and the end unit.
    assert_eq!(work, 1 + 1 + 1 + 2 + 3 + 1);
}

/// FR-230-AC-5: the time dimension is decided before the unit.
#[trace("FR-230-AC-5", "FR-400-AC-76")]
#[test]
fn a_time_unit_resolves_in_the_checkers_order() {
    let scale = sixty();
    let units = || {
        BTreeMap::from([
            ("minute".to_owned(), Some(sixty())),
            ("metre".to_owned(), None),
            ("lib::tick".to_owned(), Some(sixty())),
        ])
    };
    let mut owned = parts("pkg");
    owned.time_units =
        construct::time_unit_table(false, BTreeSet::from(["lib".to_owned()]), units());
    let owned = graph(owned);
    assert_eq!(
        owned.time_unit_scale("minute"),
        TimeUnitScale::NoTimeDimension
    );
    assert_eq!(
        owned.time_unit_scale("lib::tick"),
        TimeUnitScale::Scale(&scale)
    );
    assert_eq!(owned.time_unit_scale("lib::none"), TimeUnitScale::Unknown);

    let base = construct::time_unit_table(true, BTreeSet::new(), units());
    assert_eq!(base.scale("minute"), TimeUnitScale::Scale(&scale));
    assert_eq!(base.scale("metre"), TimeUnitScale::Unreadable);
    assert_eq!(base.scale("hour"), TimeUnitScale::Unknown);
}

#[test]
fn an_alias_two_packages_bind_names_no_model() {
    let population = common::identifier("accounts");
    let domain = construct::population_domain(
        common::effective("source", "Account"),
        0,
        None,
    );
    let domains = BTreeMap::from([(population.clone(), domain.clone())]);
    let mut parts = parts("pkg");
    parts.population_domains = BTreeMap::from([
        (
            "one".to_owned(),
            BTreeMap::from([("p".to_owned(), domains.clone())]),
        ),
        (
            "two".to_owned(),
            BTreeMap::from([("p".to_owned(), domains.clone()), ("q".to_owned(), domains)]),
        ),
    ]);
    parts.model_packages = BTreeMap::from([(
        "one".to_owned(),
        BTreeMap::from([("p".to_owned(), "test/orders".to_owned())]),
    )]);
    parts.model_selections = vec![DomainPackageRef {
        identity: "test/other".to_owned(),
    }];
    let graph = graph(parts);
    assert_eq!(graph.population_domain("one", &population), Some(&domain));
    assert_eq!(graph.population_domain("two", &population), None);
    assert_eq!(graph.model_package_identity("one"), Some("test/orders"));
    assert_eq!(
        graph.model_package_identity("test/other"),
        Some("test/other")
    );
    assert_eq!(graph.model_package_identity("two"), None);
}

#[trace("FR-400-AC-75")]
#[test]
fn claim_populations_answer_the_set_the_fault_or_nothing() {
    let claim = |name: &str| OccurrenceKey::new(node(name), origin(0));
    let populations = BTreeSet::from([declaration("accounts")]);
    let fault = InternalFault::new("check.item-elements", "referenced-population-is-admitted");
    let mut parts = parts("pkg");
    parts.claim_populations = BTreeMap::from([
        (claim("a"), Ok(populations.clone())),
        (claim("b"), Err(fault.clone())),
    ]);
    let graph = graph(parts);
    assert_eq!(graph.claim_populations(&claim("a")), Some(Ok(&populations)));
    assert_eq!(graph.claim_populations(&claim("b")), Some(Err(&fault)));
    assert_eq!(graph.claim_populations(&claim("c")), None);
}

#[test]
fn terminal_keys_number_each_models_declarations_in_node_order() {
    let terminal = |package: &str, name: &str| {
        construct::checked_terminal(
            "M".to_owned(),
            package.to_owned(),
            None,
            TerminalDeclaration::Any,
            Some(OccurrenceKey::new(node(name), origin(0))),
        )
    };
    let mut parts = parts("pkg");
    parts.terminals = vec![terminal("p", "z"), terminal("p", "a")];
    let keys = graph(parts).terminal_keys();
    let expected = TerminalKeys::of([
        (("p".to_owned(), 0), node("a")),
        (("p".to_owned(), 1), node("z")),
    ]);
    assert_eq!(keys, expected);
    let read = TerminalKeys::of([(("p".to_owned(), 0), node("a"))]);
    let mismatch = keys.mismatch(&read).expect("the second differs");
    assert_eq!(mismatch.model, "p#1");
    assert_eq!(mismatch.requested, Some(node("z")));
    assert_eq!(mismatch.recompiled, None);
}

/// The recursive form `decodable_argument` replaced.
fn decodable_argument_recursive(value_type: &ValueType) -> bool {
    match value_type {
        ValueType::Boolean
        | ValueType::Integer
        | ValueType::Int(_)
        | ValueType::String
        | ValueType::Reference(_) => true,
        ValueType::Option(payload) => decodable_argument_recursive(payload),
        _ => false,
    }
}

#[trace("FR-356-AC-11")]
#[test]
fn stack_safe_decodable_argument_matches_recursive() {
    assert_eq!(STUTTER_TEXT, "stutter");
    let mut decodable = 0;
    for leaf in [
        ValueType::Boolean,
        ValueType::Integer,
        ValueType::String,
        ValueType::Uuid,
        ValueType::Bytes,
        ValueType::Timestamp,
    ] {
        let mut value_type = leaf;
        for _ in 0..8 {
            assert_eq!(
                decodable_argument(&value_type),
                decodable_argument_recursive(&value_type),
                "{value_type:?}"
            );
            decodable += usize::from(decodable_argument(&value_type));
            value_type = option(value_type);
        }
    }
    assert_eq!(decodable, 3 * 8);
}

#[trace("FR-356-AC-11")]
#[test]
fn stack_safe_decodable_argument_deep() {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let deep = |leaf| (0..100_000).fold(leaf, |inner, _| option(inner));
            assert!(decodable_argument(&deep(ValueType::Integer)));
            assert!(!decodable_argument(&deep(ValueType::Uuid)));
        })
        .expect("a thread")
        .join()
        .expect("no stack overflow");
}

#[test]
fn a_graph_writes_debug_text_without_its_identity_token() {
    let text = format!("{:?}", graph(points()));
    assert!(text.contains("CheckedGraph"), "{text}");
    assert!(!text.contains("GraphIdentity"), "{text}");
}

/// The rational `60`.
fn sixty() -> Rational {
    Rational::from_parts(
        &Integer::from(60_i64),
        &Integer::from(1_i64),
        &common::bounds(),
        &common::storage(),
    )
    .expect("a rational")
}

/// `Option<payload>` under generous bounds.
fn option(payload: ValueType) -> ValueType {
    ValueType::option(payload, &common::bounds(), &common::storage()).expect("an option type")
}
