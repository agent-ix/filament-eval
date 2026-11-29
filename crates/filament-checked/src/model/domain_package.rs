// SPDX-License-Identifier: AGPL-3.0-or-later
//! The admitted effect frame carried by a checked operation (FR-400).

use alloc::string::String;
use alloc::vec::Vec;

use crate::key::DeclarationKey;

/// A selected domain package identity recorded in a checked graph (FR-400).
///
/// The selection carries the domain package's identity alone; the package
/// records remain owned by the source package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainPackageRef {
    /// The domain package's own identity (for example, `test/orders`).
    pub identity: String,
}

/// An operation's producer-supplied effect frame.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OperationEffect {
    /// Fields written on every object in the invocation's populations that has them.
    pub modifies: Vec<DeclarationKey>,
    /// Object types created by the operation.
    pub creates: Vec<DeclarationKey>,
    /// Object types deleted by the operation under a type-wide entry.
    pub deletes: Vec<DeclarationKey>,
    /// Fields written only on the invocation's receiver.
    pub receiver_modifies: Vec<DeclarationKey>,
    /// Whether the invocation's receiver is deleted.
    pub deletes_receiver: bool,
    /// Reference parameter names whose bound arguments are deleted.
    pub deletes_arguments: Vec<String>,
}

impl OperationEffect {
    /// Every field this operation writes under either scope.
    pub fn written_fields(&self) -> impl Iterator<Item = &DeclarationKey> {
        self.modifies.iter().chain(&self.receiver_modifies)
    }

    /// Whether the frame grants no write, creation or deletion.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.modifies.is_empty()
            && self.receiver_modifies.is_empty()
            && self.creates.is_empty()
            && self.deletes.is_empty()
            && !self.deletes_receiver
            && self.deletes_arguments.is_empty()
    }
}
