// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's checked clause-record provider boundary.

use filament_checked::model::state_clause::{CheckedStateClause, Observation, Observations};
use filament_checked::model::temporal::{
    Activation, BinaryTemporal, CheckedFormula, CheckedInterval, CheckedTemporalClause,
    FormulaNode, FormulaNodeId, ModelTimeBinding, TemporalClaim, TemporalClauseNode,
    TemporalProfile, UnaryTemporal,
};
use ix_trace_rs::trace;

#[trace("FR-400-AC-5")]
#[test]
fn evaluator_clause_record_values_are_owned_by_checked_provider() {
    let _ = core::mem::size_of::<CheckedStateClause>();
    let _ = core::mem::size_of::<Observation>();
    let _ = core::mem::size_of::<Observations>();
    let _ = core::mem::size_of::<Activation>();
    let _ = core::mem::size_of::<BinaryTemporal>();
    let _ = core::mem::size_of::<CheckedFormula>();
    let _ = core::mem::size_of::<CheckedInterval>();
    let _ = core::mem::size_of::<CheckedTemporalClause>();
    let _ = core::mem::size_of::<FormulaNode>();
    let _ = core::mem::size_of::<FormulaNodeId>();
    let _ = core::mem::size_of::<ModelTimeBinding>();
    let _ = core::mem::size_of::<TemporalClaim>();
    let _ = core::mem::size_of::<TemporalClauseNode>();
    let _ = core::mem::size_of::<TemporalProfile>();
    let _ = core::mem::size_of::<UnaryTemporal>();
}
