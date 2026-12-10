// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluation-visible content of a checked graph (FR-400).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use filament_exact::{EffectiveId, Identifier, NodeKey};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::checking::CheckingLimits;
use filament_semantic_value::location::ExpressionLocation;
use filament_semantic_value::node_table::{
    scoped, DebugTable, DebugWith, NodeKeyDebug, NodeMap, NodeValueMap, Seq, ValueMap, With,
};
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::implements;

use crate::key::DeclarationKey;
use crate::model::correspondence::ModelCorrespondence;
use crate::model::dispatch::DispatchTable;
use crate::model::domain_package::DomainPackageRef;
use crate::model::function::CheckedFunctions;
use crate::model::hyper::{CheckedHyperClause, CheckedModelRelation};
use crate::model::node_keys::NodeKeyTable;
use crate::model::occurrence::OccurrenceMap;
use crate::model::operation::CheckedOperationFrame;
use crate::model::operation_clause::CheckedOperationClause;
use crate::model::population::{CheckedPopulationBound, PopulationDomain};
use crate::model::probabilistic::CheckedProbabilisticModel;
use crate::model::protocol::{CheckedProtocol, CheckedProtocolNodeKeys};
use crate::model::refinement::CheckedRefinement;
use crate::model::scope::CheckedScopeView;
use crate::model::semantic_graph::SemanticGraphProjection;
use crate::model::state_clause::CheckedStateClause;
use crate::model::state_graph::CheckedStateGraphClaim;
use crate::model::task::CheckedTaskSets;
use crate::model::temporal::CheckedTemporalClauseNode;
use crate::model::terminal::CheckedTerminal;
use crate::model::time_unit::TimeUnitTable;
use crate::model::timed::{CheckedTimeSourceRef, CheckedTimedModel};
use crate::model::type_invariant::CheckedTypeInvariant;
use crate::model::type_node::CheckedTypeNode;
use crate::node::{CheckedBody, CheckedNode};

mod diagnostic;
mod query;

/// A table by model alias, then by the package identity that binds the alias:
/// two units may bind one alias to two packages, and the alias alone then
/// names no model.
pub type ByModelAlias<V> = BTreeMap<String, BTreeMap<String, V>>;

/// The entry of `alias`, when exactly one package binds it.
fn sole_binding<'a, V>(table: &'a ByModelAlias<V>, alias: &str) -> Option<&'a V> {
    let mut packages = table.get(alias)?.values();
    let only = packages.next()?;
    packages.next().is_none().then_some(only)
}

/// For each claim occurrence with a requirement record, the populations the
/// record references, or the fault of resolving them.
pub type ClaimPopulations =
    BTreeMap<OccurrenceKey, Result<BTreeSet<DeclarationKey>, InternalFault>>;

/// Each population node's declaration and effective member types.
pub type PopulationTypes = BTreeMap<NodeKey, (DeclarationKey, Vec<EffectiveId>)>;

/// The process-local identity of one checked graph: an allocation-backed
/// token that clones share. It is no part of a package's identity.
///
/// ```no_run
/// use filament_checked::CheckedGraph;
/// fn same(left: &CheckedGraph, right: &CheckedGraph) -> bool {
///     left.identity().ptr_eq(right.identity())
/// }
/// ```
#[cfg_attr(
    not(feature = "construct"),
    doc = "\nWithout the `construct` feature there is no way to mint one. (This block is\ncompiled only in that configuration: with `construct` on it would compile.)\n\n```compile_fail,E0433\nlet _ = filament_checked::construct::graph_identity();\n```"
)]
#[derive(Clone)]
pub struct GraphIdentity(Arc<()>);

impl GraphIdentity {
    #[cfg(feature = "construct")]
    pub(crate) fn mint() -> Self {
        Self(Arc::new(()))
    }

    /// Whether both are the same token.
    #[implements("FR-226-AC-13")]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for GraphIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GraphIdentity")
    }
}

/// The checked parts [`construct::checked_graph`](crate::construct::checked_graph)
/// assembles. Holding one confers nothing: only `construct` turns it into a
/// [`CheckedGraph`].
#[cfg(feature = "construct")]
pub struct CheckedGraphParts {
    /// The package name every structural node key of the graph carries.
    pub package_name: String,
    /// The evaluator-readable scope.
    pub scope: CheckedScopeView,
    /// The checked functions, in the order checked call nodes index.
    pub functions: CheckedFunctions,
    /// The dispatch tables, in the order dispatch operations index.
    pub dispatch_tables: Vec<DispatchTable>,
    /// Every occurrence the checker recorded, in its order.
    pub occurrences: OccurrenceMap<ExpressionLocation>,
    /// The checked node to domain declaration correspondence.
    pub model_correspondence: ModelCorrespondence,
    /// The checked type declarations, by node key.
    pub type_nodes: BTreeMap<NodeKey, CheckedTypeNode>,
    /// The semantic-graph projection.
    pub semantic_graph: SemanticGraphProjection,
    /// The retained expression identities.
    pub node_keys: NodeKeyTable,
    /// The ceilings the package was checked under.
    pub effective_limits: CheckingLimits,
    /// Each admitted domain package's selection, ascending by identity.
    pub model_selections: Vec<DomainPackageRef>,
    /// Each population node's declaration and member types.
    pub protocol_population_types: PopulationTypes,
    /// The state clauses, in declaration order.
    pub state_clauses: Vec<CheckedStateClause>,
    /// The model operation contracts.
    pub operation_clauses: Vec<CheckedOperationClause>,
    /// The type-level invariants.
    pub type_invariants: Vec<CheckedTypeInvariant>,
    /// The terminal declarations of the selected models.
    pub terminals: Vec<CheckedTerminal>,
    /// The timed model of each time source.
    pub timed_models: Vec<CheckedTimedModel>,
    /// The refinements, in declaration order.
    pub refinements: Vec<CheckedRefinement>,
    /// The protocols, in declaration order.
    pub protocols: Vec<CheckedProtocol>,
    /// Each protocol's node keys, by protocol name.
    pub protocol_node_keys: BTreeMap<String, CheckedProtocolNodeKeys>,
    /// The temporal clauses, in declaration order.
    pub temporal_clauses: Vec<CheckedTemporalClauseNode>,
    /// The hyper clauses over behaviours, in declaration order.
    pub hyper_clauses: Vec<CheckedHyperClause>,
    /// The checked step relations.
    pub step_relations: Vec<CheckedModelRelation>,
    /// The state-graph claims, in declaration order.
    pub state_graph_claims: Vec<CheckedStateGraphClaim>,
    /// The random parameters, rewards, workloads and probabilistic claims.
    pub probabilistic: CheckedProbabilisticModel,
    /// The task sets and the claims over them.
    pub task_sets: CheckedTaskSets,
    /// Each named operation's frame.
    pub operation_frames: Vec<CheckedOperationFrame>,
    /// The population domains, by population.
    pub population_domains: ByModelAlias<BTreeMap<Identifier, PopulationDomain>>,
    /// The authored population bounds, ascending by label.
    pub population_bounds: Vec<CheckedPopulationBound>,
    /// Each admitted population's domain, by declaration key.
    pub population_keys: BTreeMap<DeclarationKey, PopulationDomain>,
    /// The key of every declaration of every admitted domain package.
    pub declaration_keys: BTreeSet<DeclarationKey>,
    /// The checked time sources, in declaration order.
    pub time_sources: Vec<CheckedTimeSourceRef>,
    /// The resolved time units.
    pub time_units: TimeUnitTable,
    /// The package identity each model alias selects.
    pub model_packages: ByModelAlias<String>,
    /// Each model's object type declarations, by artifact id.
    pub model_objects: ByModelAlias<BTreeMap<Identifier, DeclarationKey>>,
    /// Each model's operation owner declarations, by artifact id.
    pub model_owners: ByModelAlias<BTreeMap<Identifier, DeclarationKey>>,
    /// Each operation owner's effective identity.
    pub owner_types: BTreeMap<DeclarationKey, EffectiveId>,
    /// Each object type's effective identity.
    pub object_types: BTreeMap<DeclarationKey, EffectiveId>,
    /// Each object type's or operation owner's model node.
    pub object_nodes: BTreeMap<DeclarationKey, NodeKey>,
    /// The populations each claim's requirement record references.
    pub claim_populations: ClaimPopulations,
}

/// What binding another abstraction relation replaces in a graph.
pub struct StepBindingParts {
    /// The checked step relations.
    pub step_relations: Vec<CheckedModelRelation>,
    /// Every occurrence, the step relations' included.
    pub occurrences: OccurrenceMap<ExpressionLocation>,
    /// The semantic-graph projection, the step relations' nodes included.
    pub semantic_graph: SemanticGraphProjection,
    /// The claim populations, the step relations' claims included.
    pub claim_populations: ClaimPopulations,
}

/// What binding another abstraction relation keeps.
struct Content {
    package_name: String,
    scope: CheckedScopeView,
    functions: CheckedFunctions,
    /// Each function identity's first position.
    functions_by_identity: BTreeMap<NodeKey, usize>,
    dispatch_tables: Vec<DispatchTable>,
    model_correspondence: ModelCorrespondence,
    type_nodes: BTreeMap<NodeKey, CheckedTypeNode>,
    node_keys: NodeKeyTable,
    effective_limits: CheckingLimits,
    model_selections: Vec<DomainPackageRef>,
    protocol_population_types: PopulationTypes,
    state_clauses: Vec<CheckedStateClause>,
    operation_clauses: Vec<CheckedOperationClause>,
    type_invariants: Vec<CheckedTypeInvariant>,
    terminals: Vec<CheckedTerminal>,
    timed_models: Vec<CheckedTimedModel>,
    refinements: Vec<CheckedRefinement>,
    protocols: Vec<CheckedProtocol>,
    protocol_node_keys: BTreeMap<String, CheckedProtocolNodeKeys>,
    hyper_clauses: Vec<CheckedHyperClause>,
    state_graph_claims: Vec<CheckedStateGraphClaim>,
    probabilistic: CheckedProbabilisticModel,
    task_sets: CheckedTaskSets,
    operation_frames: Vec<CheckedOperationFrame>,
    population_domains: ByModelAlias<BTreeMap<Identifier, PopulationDomain>>,
    population_bounds: Vec<CheckedPopulationBound>,
    population_keys: BTreeMap<DeclarationKey, PopulationDomain>,
    declaration_keys: BTreeSet<DeclarationKey>,
    time_sources: Vec<CheckedTimeSourceRef>,
    time_units: TimeUnitTable,
    model_packages: ByModelAlias<String>,
    model_objects: ByModelAlias<BTreeMap<Identifier, DeclarationKey>>,
    model_owners: ByModelAlias<BTreeMap<Identifier, DeclarationKey>>,
    owner_types: BTreeMap<DeclarationKey, EffectiveId>,
    object_types: BTreeMap<DeclarationKey, EffectiveId>,
    object_nodes: BTreeMap<DeclarationKey, NodeKey>,
}

/// A checked package's evaluation-visible content. A clone shares it and the
/// graph's identity token.
///
/// Only the checker constructs one:
/// ```compile_fail,E0451
/// use filament_checked::CheckedGraph;
/// let forged = CheckedGraph { identity: todo!() };
/// ```
/// Its pair compiles, so a rename breaks the build rather than letting the
/// block above fail for another reason:
/// ```no_run
/// use filament_checked::CheckedGraph;
/// fn holds(graph: CheckedGraph) -> CheckedGraph {
///     graph
/// }
/// ```
#[cfg_attr(
    not(feature = "construct"),
    doc = "\nWithout the `construct` feature there is no constructor. (This block is\ncompiled only in that configuration.)\n\n```compile_fail,E0433\nlet _ = filament_checked::construct::checked_graph;\n```"
)]
#[derive(Clone)]
pub struct CheckedGraph {
    identity: GraphIdentity,
    content: Arc<Content>,
    binding: Arc<StepBindingParts>,
    temporal_clauses: Arc<Vec<CheckedTemporalClauseNode>>,
}

impl CheckedGraph {
    #[cfg(feature = "construct")]
    #[implements("FR-400-AC-4")]
    pub(crate) fn new(identity: GraphIdentity, parts: CheckedGraphParts) -> Self {
        let CheckedGraphParts {
            package_name,
            scope,
            functions,
            dispatch_tables,
            occurrences,
            model_correspondence,
            type_nodes,
            semantic_graph,
            node_keys,
            effective_limits,
            model_selections,
            protocol_population_types,
            state_clauses,
            operation_clauses,
            type_invariants,
            terminals,
            timed_models,
            refinements,
            protocols,
            protocol_node_keys,
            temporal_clauses,
            hyper_clauses,
            step_relations,
            state_graph_claims,
            probabilistic,
            task_sets,
            operation_frames,
            population_domains,
            population_bounds,
            population_keys,
            declaration_keys,
            time_sources,
            time_units,
            model_packages,
            model_objects,
            model_owners,
            owner_types,
            object_types,
            object_nodes,
            claim_populations,
        } = parts;
        let mut functions_by_identity = BTreeMap::new();
        for (position, function) in functions.functions().iter().enumerate() {
            functions_by_identity
                .entry(function.identity().clone())
                .or_insert(position);
        }
        Self {
            identity,
            content: Arc::new(Content {
                package_name,
                scope,
                functions,
                functions_by_identity,
                dispatch_tables,
                model_correspondence,
                type_nodes,
                node_keys,
                effective_limits,
                model_selections,
                protocol_population_types,
                state_clauses,
                operation_clauses,
                type_invariants,
                terminals,
                timed_models,
                refinements,
                protocols,
                protocol_node_keys,
                hyper_clauses,
                state_graph_claims,
                probabilistic,
                task_sets,
                operation_frames,
                population_domains,
                population_bounds,
                population_keys,
                declaration_keys,
                time_sources,
                time_units,
                model_packages,
                model_objects,
                model_owners,
                owner_types,
                object_types,
                object_nodes,
            }),
            binding: Arc::new(StepBindingParts {
                step_relations,
                occurrences,
                semantic_graph,
                claim_populations,
            }),
            temporal_clauses: Arc::new(temporal_clauses),
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn rebound(&self, binding: StepBindingParts) -> Self {
        Self {
            identity: self.identity.clone(),
            content: Arc::clone(&self.content),
            binding: Arc::new(binding),
            temporal_clauses: Arc::clone(&self.temporal_clauses),
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn with_temporal_clauses(
        &self,
        temporal_clauses: Vec<CheckedTemporalClauseNode>,
    ) -> Self {
        Self {
            identity: self.identity.clone(),
            content: Arc::clone(&self.content),
            binding: Arc::clone(&self.binding),
            temporal_clauses: Arc::new(temporal_clauses),
        }
    }

    /// This graph's process-local identity token.
    pub fn identity(&self) -> &GraphIdentity {
        &self.identity
    }

    /// Whether these graphs carry the same identity token. Equal package
    /// names, locations or contents do not establish it.
    #[implements("FR-226-AC-13")]
    pub fn shares_checked_owner_with(&self, other: &Self) -> bool {
        self.identity.ptr_eq(&other.identity)
    }

    /// The package name every structural node key of the graph carries.
    pub fn package_name(&self) -> &str {
        &self.content.package_name
    }

    /// The evaluator-readable scope.
    pub fn scope(&self) -> &CheckedScopeView {
        &self.content.scope
    }

    /// The checked functions, in the order checked call nodes index.
    pub fn functions(&self) -> &CheckedFunctions {
        &self.content.functions
    }

    /// The dispatch tables, in the order dispatch operations index.
    pub fn dispatch_tables(&self) -> &[DispatchTable] {
        &self.content.dispatch_tables
    }

    /// Every occurrence the checker recorded, with lookups by node and by
    /// location.
    pub fn occurrences(&self) -> &OccurrenceMap<ExpressionLocation> {
        &self.binding.occurrences
    }

    /// The domain declaration the checker recorded for `node`. Keyed by node
    /// only: no name resolves here.
    #[implements("FR-088-AC-2")]
    pub fn resolve_declaration(&self, node: &NodeKey) -> Option<&DeclarationKey> {
        self.content.model_correspondence.resolve(node)
    }

    /// The checked type declaration keyed `node`.
    pub fn checked_type_node(&self, node: &NodeKey) -> Option<&CheckedTypeNode> {
        self.content.type_nodes.get(node)
    }

    /// Every checked type declaration, in node key order.
    pub fn checked_type_nodes(&self) -> impl Iterator<Item = &CheckedTypeNode> {
        self.content.type_nodes.values()
    }

    /// What evaluation reads of the semantic graph.
    pub fn semantic_graph(&self) -> &SemanticGraphProjection {
        &self.binding.semantic_graph
    }

    /// The node key retained for the expression `node`.
    pub fn node_key(&self, node: CheckedNode<'_>) -> Option<&NodeKey> {
        self.content.node_keys.node_key(node)
    }

    /// Whether this graph's check owns `body`'s identity token
    /// ([`NodeKeyTable::authenticates_with_work`]).
    ///
    /// # Errors
    ///
    /// The caller's first refusal.
    #[implements("FR-226-AC-13")]
    pub fn authenticates_checked_body_with_work<E>(
        &self,
        body: &CheckedBody,
        work: &mut impl FnMut(u64) -> Result<(), E>,
    ) -> Result<bool, E> {
        self.content.node_keys.authenticates_with_work(body, work)
    }

    /// The ceilings the package was checked under.
    pub fn effective_limits(&self) -> CheckingLimits {
        self.content.effective_limits
    }

    /// Each admitted domain package's selection, ascending by identity.
    pub fn model_selections(&self) -> &[DomainPackageRef] {
        &self.content.model_selections
    }

    /// The declaration and effective member types of the population node
    /// `node`.
    pub fn protocol_population_types(
        &self,
        node: &NodeKey,
    ) -> Option<(&DeclarationKey, &[EffectiveId])> {
        self.content
            .protocol_population_types
            .get(node)
            .map(|(declaration, members)| (declaration, members.as_slice()))
    }

    /// The state clauses, in declaration order.
    pub fn state_clauses(&self) -> &[CheckedStateClause] {
        &self.content.state_clauses
    }

    /// The model operation contracts.
    pub fn operation_clauses(&self) -> &[CheckedOperationClause] {
        &self.content.operation_clauses
    }

    /// The type-level invariants.
    pub fn type_invariants(&self) -> &[CheckedTypeInvariant] {
        &self.content.type_invariants
    }

    /// The terminal declarations of the selected models.
    pub fn terminals(&self) -> &[CheckedTerminal] {
        &self.content.terminals
    }

    /// The timed model of each time source.
    pub fn timed_models(&self) -> &[CheckedTimedModel] {
        &self.content.timed_models
    }

    /// The refinements, in declaration order.
    pub fn refinements(&self) -> &[CheckedRefinement] {
        &self.content.refinements
    }

    /// The protocols, in declaration order.
    pub fn protocols(&self) -> &[CheckedProtocol] {
        &self.content.protocols
    }

    /// The node keys of the protocol named `name`.
    pub fn protocol_node_keys(&self, name: &str) -> Option<&CheckedProtocolNodeKeys> {
        self.content.protocol_node_keys.get(name)
    }

    /// The temporal clauses, in declaration order.
    pub fn temporal_clauses(&self) -> &[CheckedTemporalClauseNode] {
        &self.temporal_clauses
    }

    /// The hyper clauses over behaviours, in declaration order.
    pub fn hyper_clauses(&self) -> &[CheckedHyperClause] {
        &self.content.hyper_clauses
    }

    /// The checked step relations.
    pub fn step_relations(&self) -> &[CheckedModelRelation] {
        &self.binding.step_relations
    }

    /// The state-graph claims, in declaration order.
    pub fn state_graph_claims(&self) -> &[CheckedStateGraphClaim] {
        &self.content.state_graph_claims
    }

    /// The random parameters, rewards, workloads and probabilistic claims.
    pub fn probabilistic_model(&self) -> &CheckedProbabilisticModel {
        &self.content.probabilistic
    }

    /// The task sets and the claims over them.
    pub fn task_sets(&self) -> &CheckedTaskSets {
        &self.content.task_sets
    }

    /// Each named operation's frame.
    pub fn operation_frames(&self) -> &[CheckedOperationFrame] {
        &self.content.operation_frames
    }

    /// The domain of the population `population` of the model alias `model`,
    /// when one package binds the alias.
    pub fn population_domain(
        &self,
        model: &str,
        population: &Identifier,
    ) -> Option<&PopulationDomain> {
        sole_binding(&self.content.population_domains, model)?.get(population)
    }

    /// The authored population bounds, ascending by label.
    pub fn population_bounds(&self) -> &[CheckedPopulationBound] {
        &self.content.population_bounds
    }

    /// Each admitted population's domain, by declaration key.
    pub fn population_keys(&self) -> &BTreeMap<DeclarationKey, PopulationDomain> {
        &self.content.population_keys
    }

    /// The key of every declaration of every admitted domain package.
    pub fn declaration_keys(&self) -> &BTreeSet<DeclarationKey> {
        &self.content.declaration_keys
    }
}

/// Writes every field but the identity token and the retained identities,
/// whose orders differ between runs.
impl DebugWith for CheckedGraph {
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            identity: _,
            content,
            binding,
            temporal_clauses,
        } = self;
        let Content {
            package_name,
            scope,
            functions,
            functions_by_identity: _,
            dispatch_tables,
            model_correspondence,
            type_nodes,
            node_keys: _,
            effective_limits,
            model_selections,
            protocol_population_types,
            state_clauses,
            operation_clauses,
            type_invariants,
            terminals,
            timed_models,
            refinements,
            protocols,
            protocol_node_keys,
            hyper_clauses,
            state_graph_claims,
            probabilistic,
            task_sets,
            operation_frames,
            population_domains,
            population_bounds,
            population_keys,
            declaration_keys,
            time_sources,
            time_units,
            model_packages,
            model_objects,
            model_owners,
            owner_types,
            object_types,
            object_nodes,
        } = content.as_ref();
        let StepBindingParts {
            step_relations,
            occurrences,
            semantic_graph,
            claim_populations,
        } = binding.as_ref();
        f.debug_struct("CheckedGraph")
            .field("package_name", package_name)
            .field("scope", scope)
            .field("functions", &With(functions, table))
            .field("dispatch_tables", dispatch_tables)
            .field("occurrences", &With(occurrences, table))
            .field("model_correspondence", &With(model_correspondence, table))
            .field("type_nodes", &NodeValueMap(type_nodes.iter(), table))
            .field("semantic_graph", &With(semantic_graph, table))
            .field("effective_limits", effective_limits)
            .field("model_selections", model_selections)
            .field(
                "protocol_population_types",
                &NodeMap(protocol_population_types.iter(), table),
            )
            .field("state_clauses", &Seq(state_clauses, table))
            .field("operation_clauses", operation_clauses)
            .field("type_invariants", &Seq(type_invariants, table))
            .field("terminals", terminals)
            .field("timed_models", &Seq(timed_models, table))
            .field("refinements", &Seq(refinements, table))
            .field("protocols", &Seq(protocols, table))
            .field(
                "protocol_node_keys",
                &ValueMap(protocol_node_keys.iter(), table),
            )
            .field("temporal_clauses", &Seq(&temporal_clauses[..], table))
            .field("hyper_clauses", hyper_clauses)
            .field("step_relations", &Seq(step_relations, table))
            .field("state_graph_claims", state_graph_claims)
            .field("probabilistic", probabilistic)
            .field("task_sets", &With(task_sets, table))
            .field("operation_frames", &Seq(operation_frames, table))
            .field("population_domains", population_domains)
            .field("population_bounds", population_bounds)
            .field("population_keys", population_keys)
            .field("declaration_keys", declaration_keys)
            .field("time_sources", &Seq(time_sources, table))
            .field("time_units", time_units)
            .field("model_packages", model_packages)
            .field("model_objects", model_objects)
            .field("model_owners", model_owners)
            .field("owner_types", owner_types)
            .field("object_types", object_types)
            .field(
                "object_nodes",
                &object_nodes
                    .iter()
                    .map(|(declaration, node)| (declaration, NodeKeyDebug(node, table)))
                    .collect::<Vec<_>>(),
            )
            .field(
                "claim_populations",
                &claim_populations
                    .iter()
                    .map(|(claim, populations)| (With(claim, table), populations))
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl fmt::Debug for CheckedGraph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        scoped(f, self)
    }
}
