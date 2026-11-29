// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free dispatch descriptors in the checked scope view (FR-400).

use alloc::string::String;
use alloc::vec::Vec;

use filament_exact::{EffectiveId, ValueType};

/// One FR-151 dispatch-eligible operation in a checked scope view.
///
/// This descriptor records the admitted signature and selected table. It
/// carries no source, checking, or dispatch behavior.
#[derive(Clone, Debug)]
pub struct DispatchOperation {
    /// The receiver's required static type, by its effective identity.
    pub receiver_type: EffectiveId,
    /// The unqualified member name a dispatch call site names.
    pub member: String,
    /// The declared parameter types, in order.
    pub parameters: Vec<ValueType>,
    /// Minimum number of positional arguments accepted by this signature.
    pub required_arity: usize,
    /// The declared result type.
    pub result: ValueType,
    /// The declaring model type selected for this operation family.
    pub selected_operation_owner: EffectiveId,
    /// The producer-selected operation member name.
    pub selected_operation: String,
    /// The dispatch table this operation's call sites resolve to.
    pub table: usize,
}
