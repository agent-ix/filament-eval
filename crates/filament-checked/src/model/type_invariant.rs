// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked type invariants and the type identities they cover (FR-400).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug, With};
use ix_trace_rs::implements;

use filament_exact::{EffectiveId, NodeKey, ValueType};

use crate::key::DeclarationKey;
use crate::node::{CheckedBody, CheckedNode};

/// A type identity over which a checked type invariant applies.
#[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TypeSlot {
    /// A record value type or event type, identified by its declaration node.
    Composite(NodeKey),
    /// An object type, state machine, or process, identified by its effective identity.
    Object(EffectiveId),
}

impl DebugWith for TypeSlot {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        match self {
            Self::Composite(node) => f
                .debug_tuple("Composite")
                .field(&NodeKeyDebug(node, table))
                .finish(),
            Self::Object(object) => f.debug_tuple("Object").field(object).finish(),
        }
    }
}

impl fmt::Debug for TypeSlot {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

/// One checked type invariant and the types whose values it constrains.
pub struct CheckedTypeInvariant {
    clause: DeclarationKey,
    owner: DeclarationKey,
    applies_to: Vec<TypeSlot>,
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
}

impl DebugWith for CheckedTypeInvariant {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            clause,
            owner,
            applies_to,
            parameters,
            body,
            slots,
        } = self;
        f.debug_struct("CheckedTypeInvariant")
            .field("clause", clause)
            .field("owner", owner)
            .field("applies_to", &With(applies_to, table))
            .field("parameters", parameters)
            .field("body", body)
            .field("slots", slots)
            .finish()
    }
}

impl fmt::Debug for CheckedTypeInvariant {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedTypeInvariant {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        clause: DeclarationKey,
        owner: DeclarationKey,
        applies_to: Vec<TypeSlot>,
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        slots: usize,
    ) -> Self {
        Self {
            clause,
            owner,
            applies_to,
            parameters,
            body,
            slots,
        }
    }

    /// The clause's declaration key.
    pub fn clause(&self) -> &DeclarationKey {
        &self.clause
    }

    /// The declaration key of the type that owns the clause.
    pub fn owner(&self) -> &DeclarationKey {
        &self.owner
    }

    /// Whether the invariant applies to `slot`.
    pub fn applies_to(&self, slot: TypeSlot) -> bool {
        self.applies_to.contains(&slot)
    }

    /// `self` with its type: the one slot the checked body reads.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// The checked Boolean body.
    pub fn body(&self) -> CheckedNode<'_> {
        self.body.root()
    }

    /// The number of evaluation slots required by the body.
    pub fn slots(&self) -> usize {
        self.slots
    }
}
