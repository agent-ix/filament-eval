// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400's checked temporal formula read values.
#![cfg(feature = "construct")]

use filament_checked::construct;
use filament_checked::model::temporal::{
    CheckedFormula, FormulaNode, FormulaNodeId, UnaryTemporal,
};
use ix_trace_rs::trace;

#[trace("FR-400-AC-8")]
#[test]
fn formula_read_preserves_arena_order_and_root_id() {
    let root = FormulaNodeId::from_arena_index(0);
    let negated = FormulaNodeId::from_arena_index(1);
    let false_literal = FormulaNodeId::from_arena_index(2);
    let true_literal = FormulaNodeId::from_arena_index(3);
    let formula: CheckedFormula = construct::checked_formula(
        vec![
            FormulaNode::And(negated, false_literal),
            FormulaNode::Not(true_literal),
            FormulaNode::Constant(false),
            FormulaNode::Constant(true),
        ],
        root,
    );

    assert_eq!(formula.root(), root);
    assert!(formula.is_safety());
    assert_eq!(
        formula.nodes(),
        &[
            FormulaNode::And(negated, false_literal),
            FormulaNode::Not(true_literal),
            FormulaNode::Constant(false),
            FormulaNode::Constant(true),
        ]
    );
    assert_eq!(formula.node_id(0), Some(root));
    assert_eq!(formula.node_id(1), Some(negated));
    assert_eq!(formula.node_id(3), Some(true_literal));
    assert_eq!(formula.node_id(4), None);
    assert_eq!(
        formula.nodes()[0].operands().collect::<Vec<_>>(),
        [negated, false_literal]
    );

    let open_eventually = construct::checked_formula(
        vec![
            FormulaNode::Unary {
                operator: UnaryTemporal::Eventually,
                interval: None,
                operand: FormulaNodeId::from_arena_index(1),
            },
            FormulaNode::Constant(true),
        ],
        FormulaNodeId::from_arena_index(0),
    );
    assert!(!open_eventually.is_safety());

    let negated_open_eventually = construct::checked_formula(
        vec![
            FormulaNode::Not(FormulaNodeId::from_arena_index(1)),
            FormulaNode::Unary {
                operator: UnaryTemporal::Eventually,
                interval: None,
                operand: FormulaNodeId::from_arena_index(2),
            },
            FormulaNode::Constant(true),
        ],
        FormulaNodeId::from_arena_index(0),
    );
    assert!(negated_open_eventually.is_safety());
}
