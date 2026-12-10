// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reads of a checked graph by name, identity and claim (FR-400).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{EffectiveId, Identifier, NodeKey};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionOwner;
use filament_semantic_value::provenance::OccurrenceKey;
use ix_trace_rs::implements;

use super::{sole_binding, CheckedGraph};
use crate::key::DeclarationKey;
use crate::model::hyper::{CheckedHyperClause, CheckedModelRelation};
use crate::model::operation::CheckedOperationFrame;
use crate::model::protocol::CheckedProtocol;
use crate::model::state_clause::CheckedStateClause;
use crate::model::temporal::{FormulaNode, FormulaNodeId};
use crate::model::terminal::TerminalKeys;
use crate::model::time_unit::TimeUnitScale;
use crate::model::timed::{CheckedTimeSourceRef, ClockPlaceStep};
use crate::node::CheckedNode;

impl CheckedGraph {
    /// The state clause declared `name`.
    pub fn state_clause(&self, name: &str) -> Option<&CheckedStateClause> {
        self.state_clauses()
            .iter()
            .find(|clause| clause.name() == name)
    }

    /// The protocol declared `name`.
    pub fn protocol(&self, name: &str) -> Option<&CheckedProtocol> {
        self.protocols()
            .iter()
            .find(|protocol| protocol.name() == name)
    }

    /// The operation frame whose frame node is `frame`. Operations that share
    /// a frame node have equal effects.
    pub fn operation_frame_by_identity(&self, frame: &NodeKey) -> Option<&CheckedOperationFrame> {
        self.operation_frames()
            .iter()
            .find(|operation| operation.frame() == *frame)
    }

    /// The step relation admitted at the claim `occurrence`.
    pub fn step_relation(&self, occurrence: &OccurrenceKey) -> Option<&CheckedModelRelation> {
        self.step_relations()
            .iter()
            .find(|relation| relation.occurrence() == Some(occurrence))
    }

    fn hyper_clause(&self, name: &str) -> Option<&CheckedHyperClause> {
        self.hyper_clauses()
            .iter()
            .find(|clause| clause.name() == name)
    }

    /// The condition of the `holds` atom at `formula_index` of the hyper
    /// clause `clause`, with its slot count.
    pub fn hyper_condition(
        &self,
        clause: &str,
        formula_index: usize,
    ) -> Option<(CheckedNode<'_>, usize)> {
        self.hyper_clause(clause)?
            .condition(FormulaNodeId::from_arena_index(formula_index))
            .map(|condition| (condition.body().root(), condition.slots()))
    }

    /// The formula nodes of the hyper clause `clause`.
    pub fn hyper_formula_nodes(&self, clause: &str) -> Option<&[FormulaNode]> {
        self.hyper_clause(clause)
            .map(|clause| clause.formula().nodes())
    }

    /// Whether the formula of the hyper clause `clause` is in the safety
    /// fragment.
    pub fn hyper_is_safety(&self, clause: &str) -> Option<bool> {
        self.hyper_clause(clause)
            .map(|clause| clause.formula().is_safety())
    }

    /// The location label of universal `match` conjunct `conjunct` of the
    /// hyper clause `clause`.
    pub fn hyper_match_site(&self, clause: &str, conjunct: usize) -> Option<String> {
        let predicate = self.hyper_clause(clause)?.mu_universal().get(conjunct)?;
        Some(match &predicate.condition().0.root().location().origin {
            ExpressionOwner::TypeDeclaration { name } => name.clone(),
            _ => format!("hyper match {conjunct}"),
        })
    }

    /// The checked time sources, in declaration order.
    pub fn time_sources(&self) -> &[CheckedTimeSourceRef] {
        &self.content.time_sources
    }

    /// What `unit` means as a time unit.
    #[implements("FR-230-AC-5")]
    pub fn time_unit_scale(&self, unit: &str) -> TimeUnitScale<'_> {
        self.content.time_units.scale(unit)
    }

    /// The domain package the model `model` selects: by the alias one package
    /// binds, else by a selection's own identity.
    pub fn model_package_identity(&self, model: &str) -> Option<&str> {
        sole_binding(&self.content.model_packages, model)
            .map(String::as_str)
            .or_else(|| {
                self.model_selections()
                    .iter()
                    .find(|selection| selection.identity == model)
                    .map(|selection| selection.identity.as_str())
            })
    }

    /// The object type declarations of the model alias `model`, by artifact
    /// id, when one package binds the alias.
    pub fn model_objects(&self, model: &str) -> Option<&BTreeMap<Identifier, DeclarationKey>> {
        sole_binding(&self.content.model_objects, model)
    }

    /// The operation owner declarations of the model alias `model`, by
    /// artifact id, when one package binds the alias.
    pub fn model_owners(&self, model: &str) -> Option<&BTreeMap<Identifier, DeclarationKey>> {
        sole_binding(&self.content.model_owners, model)
    }

    /// Each operation owner's effective identity.
    pub fn owner_types(&self) -> &BTreeMap<DeclarationKey, EffectiveId> {
        &self.content.owner_types
    }

    /// Each object type's effective identity.
    pub fn object_types(&self) -> &BTreeMap<DeclarationKey, EffectiveId> {
        &self.content.object_types
    }

    /// Each object type's or operation owner's model node.
    pub fn object_nodes(&self) -> &BTreeMap<DeclarationKey, NodeKey> {
        &self.content.object_nodes
    }

    /// The declaration of the object type `id`.
    pub fn object_type_key(&self, id: &EffectiveId) -> Option<&DeclarationKey> {
        self.content
            .object_types
            .iter()
            .find_map(|(key, known)| (known == id).then_some(key))
    }

    /// The names of the object type `owner`'s own fields in ascending UTF-8
    /// byte order: its data attributes and the clock-count fields its time
    /// declarations stand for. `None` when `owner` is no admitted object
    /// type.
    pub fn own_field_names(&self, owner: &EffectiveId) -> Option<Vec<String>> {
        let mut names: Vec<String> = self
            .scope()
            .types()
            .object_type(owner.clone())?
            .attributes()
            .iter()
            .map(|field| String::from(field.name()))
            .collect();
        for timed in self.timed_models() {
            for clock in timed.clocks() {
                if clock.owner() != owner {
                    continue;
                }
                if let Some(ClockPlaceStep::Field(name)) = clock.path().first() {
                    names.push(name.clone());
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        Some(names)
    }

    /// The ordinal of the own field `name` in [`Self::own_field_names`].
    pub fn own_field_ordinal(&self, owner: &EffectiveId, name: &str) -> Option<usize> {
        self.own_field_names(owner)?
            .binary_search_by(|own| own.as_str().cmp(name))
            .ok()
    }

    /// The populations the requirement record of `claim` references, or
    /// `None` when `claim` names no record.
    pub fn claim_populations(
        &self,
        claim: &OccurrenceKey,
    ) -> Option<Result<&BTreeSet<DeclarationKey>, &InternalFault>> {
        self.binding
            .claim_populations
            .get(claim)
            .map(Result::as_ref)
    }

    /// Each selected model's terminal node key. A declaration's ordinal is
    /// within its model identity's declarations sorted by node key. A model
    /// with no declaration is left out.
    pub fn terminal_keys(&self) -> TerminalKeys {
        let mut nodes = self
            .terminals()
            .iter()
            .filter_map(|terminal| {
                Some((
                    String::from(terminal.package()),
                    terminal.occurrence()?.node().clone(),
                ))
            })
            .collect::<Vec<_>>();
        nodes.sort();
        let mut ordinals = BTreeMap::<String, usize>::new();
        TerminalKeys::of(nodes.into_iter().map(|(identity, node)| {
            let ordinal = ordinals.entry(identity.clone()).or_default();
            let key = (identity, *ordinal);
            *ordinal += 1;
            (key, node)
        }))
    }
}
