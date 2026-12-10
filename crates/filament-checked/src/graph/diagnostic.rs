// SPDX-License-Identifier: AGPL-3.0-or-later
//! Graph lookups a diagnostic run funds itself (FR-226). Each admits its work
//! before it reads, and borrows what it returns.

use filament_exact::{NodeKey, Origin};
use filament_semantic_value::location::ExpressionLocation;
use ix_trace_rs::implements;

use super::CheckedGraph;
use crate::budget::{admit_location_match_with_work, location_equal_with_work, GraphBudget};
use crate::model::protocol::CheckedProtocolNodeKeys;
use crate::node::CheckedNode;

impl CheckedGraph {
    /// The protocol node keys of the protocol named `name`, after admitting
    /// the name comparisons the lookup can make.
    ///
    /// # Errors
    ///
    /// The caller's first refusal.
    #[implements("FR-226-AC-13")]
    pub fn diagnostic_protocol_keys_with_work<E>(
        &self,
        name: &str,
        work: &mut impl FnMut(u64) -> Result<(), E>,
    ) -> Result<Option<&CheckedProtocolNodeKeys>, E> {
        work(1)?;
        let mut keys = self.content.protocol_node_keys.keys();
        loop {
            work(1)?;
            let Some(candidate) = keys.next() else { break };
            work(1)?;
            for text in [candidate.as_str(), name] {
                for _ in 0..text.len() {
                    work(1)?;
                }
            }
        }
        Ok(self.protocol_node_keys(name))
    }

    /// The body of the first function with identity `identity`. The charge is
    /// one unit, then per held identity one unit and two comparisons, and one
    /// unit for the end of the identities.
    ///
    /// # Errors
    ///
    /// The caller's first work or comparison refusal.
    #[implements("FR-226-AC-13", "FR-226-AC-16")]
    pub fn diagnostic_join_function_with_work<E>(
        &self,
        identity: &NodeKey,
        work: &mut impl FnMut(u64) -> Result<(), E>,
        comparison: &mut impl FnMut(&NodeKey, &NodeKey) -> Result<(), E>,
    ) -> Result<Option<CheckedNode<'_>>, E> {
        work(1)?;
        let mut keys = self.content.functions_by_identity.keys();
        loop {
            work(1)?;
            let Some(held) = keys.next() else { break };
            comparison(held, identity)?;
            comparison(held, identity)?;
        }
        Ok(self
            .content
            .functions_by_identity
            .get(identity)
            .and_then(|index| self.content.functions.functions().get(*index))
            .map(|function| function.body().root()))
    }

    /// The occurrence evaluation reports at `location`: the first whose node
    /// is an application, else the first. `None` when none is recorded there.
    ///
    /// # Errors
    ///
    /// The caller's first refusal.
    #[implements("FR-226-AC-13", "FR-226-AC-16")]
    pub fn diagnostic_point_at_with_budget<'a, B: GraphBudget + ?Sized>(
        &'a self,
        location: &ExpressionLocation,
        budget: &mut B,
    ) -> Result<Option<(&'a NodeKey, &'a Origin)>, B::Error> {
        admit_location_match_with_work(location, &mut |units| budget.work(units))?;
        budget.work(1)?;
        let mut locations = self.occurrences().locations();
        loop {
            budget.work(1)?;
            let Some((candidate, _)) = locations.next() else {
                break;
            };
            location_equal_with_work(candidate, location, &mut |units| budget.work(units))?;
        }
        let rows = self.occurrences().at(location);
        if rows.is_empty() {
            return Ok(None);
        }
        self.point_in_rows(rows, budget)
    }

    /// Visit every recorded location, ascending, with the occurrence
    /// [`Self::diagnostic_point_at_with_budget`] selects there.
    ///
    /// # Errors
    ///
    /// The caller's first refusal, from the budget or the visit, before the
    /// next row is read.
    #[implements("FR-226-AC-13", "FR-226-AC-16")]
    pub fn try_for_each_diagnostic_point<'a, B, E>(
        &'a self,
        budget: &mut B,
        visit: &mut impl FnMut(
            &'a ExpressionLocation,
            Option<(&'a NodeKey, &'a Origin)>,
            &mut B,
        ) -> Result<(), E>,
    ) -> Result<(), E>
    where
        B: GraphBudget + ?Sized,
        E: From<B::Error>,
    {
        budget.work(1)?;
        let mut locations = self.occurrences().locations();
        loop {
            budget.work(1)?;
            let Some((location, rows)) = locations.next() else {
                break;
            };
            let selected = self.point_in_rows(rows, budget)?;
            visit(location, selected, budget)?;
        }
        Ok(())
    }

    #[implements("FR-226-AC-13", "FR-226-AC-16")]
    fn point_in_rows<'a, B: GraphBudget + ?Sized>(
        &'a self,
        rows: &'a [(NodeKey, Origin)],
        budget: &mut B,
    ) -> Result<Option<(&'a NodeKey, &'a Origin)>, B::Error> {
        let mut remaining = rows.iter();
        loop {
            budget.work(1)?;
            let Some((node, origin)) = remaining.next() else {
                break;
            };
            let projected = self.semantic_graph().node_with_budget(node, budget)?;
            if projected.is_some_and(|projected| projected.application().is_some()) {
                return Ok(Some((node, origin)));
            }
        }
        Ok(rows.first().map(|(node, origin)| (node, origin)))
    }
}
