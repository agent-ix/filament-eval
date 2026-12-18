// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checker construction for the evaluator's synthetic checked-body fixtures.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use filament_checked::construct;
use filament_checked::model::dispatch::DispatchTable;
use filament_checked::model::function::CheckedFunctions;
use filament_checked::model::node_keys::NodeKeyTable;
use filament_checked::model::occurrence::OccurrenceMap;
use filament_checked::model::scope::CheckedScopeView;
use filament_checked::{CheckedBody, CheckedGraph};
use filament_eval::accounting::Account;
use filament_eval::{CheckedExpressionOrigins, CheckedOriginMaps, CheckedOrigins, OriginScope};
use filament_exact::accounting_v2::{Cursor, EventDescriptor, PaidSnapshot};
use filament_exact::{LimitKind, NodeKey, Origin, PathSegment, ScalarLimits};
use filament_semantic_value::checking::CheckingLimits;
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::provenance::OccurrenceKey;

/// A fresh caller-owned accounting stream with all non-work counters ample.
pub fn account(work_units: u64, first: EventDescriptor) -> Account {
    let limit = u64::MAX / 2;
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
            work_units,
            result_units: limit,
            projection_bytes: 0,
        },
        first,
    )
    .expect("valid fixture account")
}

/// The canonical paid prefix and next event observed when a fixture returns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountingEvidence {
    pub paid: PaidSnapshot,
    pub pending: EventDescriptor,
}

impl AccountingEvidence {
    pub fn at(cursor: &Cursor<'_>) -> Self {
        Self {
            paid: cursor.snapshot(),
            pending: cursor.pending().clone(),
        }
    }

    pub fn consumed(&self, counter: LimitKind) -> u64 {
        self.paid
            .consumed(counter)
            .expect("account-owned fixture counter")
    }
}

/// The same two read tables the checker retains, from the actual arena nodes
/// and the `BodyIdentity` that authenticates each one.
#[derive(Clone)]
pub struct Tables {
    pub keys: NodeKeyTable,
    pub occurrences: OccurrenceMap<ExpressionLocation>,
}

/// One provenance bundle for a synthetic fixture run. The unit graphs and
/// optional standalone bodies are the only sources; callers cannot supply a
/// separately assembled key or occurrence map.
pub struct OriginSource<'a> {
    units: Vec<&'a CheckedGraph>,
    expression: Option<Tables>,
}

impl<'a> OriginSource<'a> {
    /// Build provenance from checked unit graphs, with no standalone input.
    pub fn units(units: impl IntoIterator<Item = &'a CheckedGraph>) -> Self {
        Self {
            units: units.into_iter().collect(),
            expression: None,
        }
    }

    /// Add the checked expression bodies for a standalone value or clause
    /// expression entry. Keys and occurrences are minted from those bodies.
    pub fn with_expressions(
        mut self,
        scope: &str,
        bodies: impl IntoIterator<Item = &'a CheckedBody>,
    ) -> Self {
        self.expression = Some(Tables::new(scope, bodies));
        self
    }

    /// Borrow the complete origin source consumed by production preflight.
    pub fn checked(&self) -> CheckedOriginMaps<'_> {
        CheckedOriginMaps {
            units: &self.units,
            expression: self.expression.as_ref().map(Tables::expression),
        }
    }
}

impl CheckedOrigins for OriginSource<'_> {
    fn at(
        &self,
        scope: OriginScope,
        path: &ExpressionLocation,
    ) -> &[(NodeKey, Origin)] {
        match scope {
            OriginScope::Unit(unit) => self
                .units
                .get(unit)
                .map_or(&[], |graph| graph.occurrences().at(path)),
            OriginScope::Expression => self
                .expression
                .as_ref()
                .map_or(&[], |tables| tables.occurrences.at(path)),
        }
    }

    fn node_key(
        &self,
        scope: OriginScope,
        node: filament_checked::node::CheckedNode<'_>,
    ) -> Option<&NodeKey> {
        match scope {
            OriginScope::Unit(unit) => self.units.get(unit)?.node_key(node),
            OriginScope::Expression => self.expression.as_ref()?.keys.node_key(node),
        }
    }
}

impl Tables {
    pub fn new<'a>(scope: &str, bodies: impl IntoIterator<Item = &'a CheckedBody>) -> Self {
        Self::from_paths(
            "fixture",
            bodies.into_iter().enumerate().map(|(index, body)| {
                (
                    vec![
                        PathSegment::Text(scope.to_owned()),
                        PathSegment::Text(format!("body_{index}")),
                    ],
                    body,
                )
            }),
        )
    }

    fn from_paths<'a>(
        package: &str,
        bodies: impl IntoIterator<Item = (Vec<PathSegment>, &'a CheckedBody)>,
    ) -> Self {
        let mut retained: Vec<(filament_checked::BodyIdentity, Vec<Option<NodeKey>>)> = Vec::new();
        let mut by_body = BTreeMap::new();
        let mut by_node: BTreeMap<NodeKey, BTreeSet<ExpressionLocation>> = BTreeMap::new();
        let mut occurrences = Vec::new();
        for (path, body) in bodies {
            let body_index = *by_body
                .entry(body.identity().lookup_key())
                .or_insert_with(|| {
                    let keys = (0..body.len())
                        .map(|index| {
                            Some(
                                NodeKey::new(
                                    package,
                                    path.clone(),
                                    u64::try_from(index).expect("fixture node ordinal"),
                                )
                                .expect("fixture expression key"),
                            )
                        })
                        .collect();
                    let index = retained.len();
                    retained.push((body.identity().clone(), keys));
                    index
                });
            let (identity, keys) = &retained[body_index];
            assert!(identity.ptr_eq(body.identity()));
            assert_eq!(keys.len(), body.len());
            for (index, key) in keys.iter().enumerate() {
                let node = body.node(CheckedBody::id_at(index));
                let key = key.as_ref().expect("each fixture node has a key");
                let prior = by_node.entry(key.clone()).or_default();
                let ordinal = u64::try_from(prior.len()).expect("fixture occurrence ordinal");
                if prior.insert(node.location().clone()) {
                    occurrences.push((
                        OccurrenceKey::new(key.clone(), Origin::new("expression".into(), ordinal)),
                        node.location().clone(),
                    ));
                }
            }
        }
        Self {
            keys: construct::node_key_table(retained),
            occurrences: construct::occurrence_map(occurrences),
        }
    }

    pub fn expression(&self) -> CheckedExpressionOrigins<'_> {
        CheckedExpressionOrigins {
            node_keys: &self.keys,
            occurrences: &self.occurrences,
        }
    }
}

/// Build the graph containing the exact identities shared by the fixture's
/// checked function views, plus any clause bodies retained by that unit.
pub fn graph<'a>(
    functions: &'a CheckedFunctions,
    scope: &CheckedScopeView,
    dispatch: &[DispatchTable],
    extra: impl IntoIterator<Item = &'a CheckedBody>,
) -> CheckedGraph {
    let package = functions
        .functions()
        .first()
        .map_or("fixture", |function| function.identity().package());
    let callable_bodies = functions.functions().iter().map(|function| {
        (
            vec![
                PathSegment::Node(function.identity().clone()),
                PathSegment::Text("expression".to_owned()),
            ],
            function.body(),
        )
    });
    let additional_bodies = extra
        .into_iter()
        .enumerate()
        .map(|(index, body)| (vec![PathSegment::Text(format!("clause_{index}"))], body));
    let tables = Tables::from_paths(package, callable_bodies.chain(additional_bodies));
    construct::checked_graph(
        construct::graph_identity(),
        construct::CheckedGraphParts {
            package_name: package.to_owned(),
            scope: scope.clone(),
            functions: functions.clone(),
            dispatch_tables: dispatch.to_vec(),
            occurrences: tables.occurrences,
            node_keys: tables.keys,
            model_correspondence: construct::model_correspondence(),
            type_nodes: BTreeMap::new(),
            semantic_graph: construct::semantic_graph_projection(Vec::new()),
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
        },
    )
}
