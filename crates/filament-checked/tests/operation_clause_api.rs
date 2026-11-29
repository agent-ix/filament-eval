// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's checker-created operation clause records.

use filament_checked::key::DeclarationKey;
use filament_checked::model::operation::{
    CheckedOperationFrame, ClauseOperation, OperationDeclaration, OperationSelection,
};
use filament_exact::{EffectiveId, Identifier, NodeKey, Origin};
use ix_trace_rs::trace;

fn clause_operation_readers(operation: &ClauseOperation) -> (&EffectiveId, &OperationDeclaration) {
    (operation.declaring(), operation.declaration())
}

fn selection_readers(selection: &OperationSelection) -> (&DeclarationKey, &Identifier) {
    (selection.object(), selection.operation())
}

fn frame_readers(frame: &CheckedOperationFrame) -> (&ClauseOperation, NodeKey, NodeKey, &Origin) {
    (
        frame.operation(),
        frame.anchor(),
        frame.frame(),
        frame.frame_origin(),
    )
}

#[trace("FR-400-AC-5")]
#[test]
fn operation_clause_records_are_readable_from_checked_provider() {
    let _clause_operation_readers: fn(&ClauseOperation) -> (&EffectiveId, &OperationDeclaration) =
        clause_operation_readers;
    let _selection_readers: fn(&OperationSelection) -> (&DeclarationKey, &Identifier) =
        selection_readers;
    let _frame_readers: fn(
        &CheckedOperationFrame,
    ) -> (&ClauseOperation, NodeKey, NodeKey, &Origin) = frame_readers;
}
