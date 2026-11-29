// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400's checked temporal formula read values.

use filament_checked::construct;
use filament_checked::model::temporal::{CheckedFormula, FormulaNode, FormulaNodeId};
use ix_trace_rs::trace;

#[trace("FR-400-AC-8")]
#[test]
fn formula_read_preserves_arena_order_and_root_id() {
    let leaf = FormulaNodeId::from_arena_index(0);
    let negated = FormulaNodeId::from_arena_index(1);
    let root = FormulaNodeId::from_arena_index(2);
    let formula: CheckedFormula = construct::checked_formula(
        vec![
            FormulaNode::Constant(true),
            FormulaNode::Not(leaf),
            FormulaNode::And(leaf, negated),
        ],
        root,
    );

    assert_eq!(formula.root(), root);
    assert!(formula.is_safety());
    assert_eq!(
        formula.nodes(),
        &[
            FormulaNode::Constant(true),
            FormulaNode::Not(leaf),
            FormulaNode::And(leaf, negated),
        ]
    );
    assert_eq!(formula.node_id(0), Some(leaf));
    assert_eq!(formula.node_id(1), Some(negated));
    assert_eq!(formula.node_id(3), None);
    assert_eq!(
        formula.nodes()[2].operands().collect::<Vec<_>>(),
        [leaf, negated]
    );
}
