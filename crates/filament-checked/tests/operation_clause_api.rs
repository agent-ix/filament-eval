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
    let _ = clause_operation_readers as fn(&ClauseOperation) -> _;
    let _ = selection_readers as fn(&OperationSelection) -> _;
    let _ = frame_readers as fn(&CheckedOperationFrame) -> _;
}
