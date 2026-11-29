// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's dispatch operation descriptor.

use filament_checked::model::dispatch::DispatchOperation;
use filament_exact::{EffectiveId, OriginalDeclarationKey, ValueType};
use ix_trace_rs::trace;

#[trace("FR-400-AC-5")]
#[test]
fn dispatch_operation_preserves_its_scope_view_fields() {
    let identity = EffectiveId::new(
        None,
        OriginalDeclarationKey::new("acme", "ix://acme/Order"),
    );
    let operation = DispatchOperation {
        receiver_type: identity.clone(),
        member: "note".to_owned(),
        parameters: vec![ValueType::Integer],
        required_arity: 1,
        result: ValueType::Boolean,
        selected_operation_owner: identity.clone(),
        selected_operation: "note".to_owned(),
        table: 3,
    };

    assert_eq!(operation.receiver_type, identity);
    assert_eq!(operation.member, "note");
    assert_eq!(operation.parameters, [ValueType::Integer]);
    assert_eq!(operation.required_arity, 1);
    assert_eq!(operation.result, ValueType::Boolean);
    assert_eq!(operation.selected_operation_owner, operation.receiver_type);
    assert_eq!(operation.selected_operation, "note");
    assert_eq!(operation.table, 3);
}
