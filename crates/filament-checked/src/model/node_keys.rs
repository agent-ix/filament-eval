// SPDX-License-Identifier: AGPL-3.0-or-later
//! The expression identities the checker retained for its checked bodies
//! (FR-400), found by each body's identity token.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use filament_exact::NodeKey;
use ix_trace_rs::implements;

use crate::node::{BodyIdentity, BodyLookupKey, CheckedBody, CheckedNode};

/// One body's retained keys, with the token that owns them.
#[derive(Clone)]
struct BodyKeys {
    owner: BodyIdentity,
    keys: Vec<Option<NodeKey>>,
}

/// The node key of each expression of the bodies one check produced.
///
/// It is ordered by [`BodyLookupKey`], which differs between runs, so it
/// offers no iteration and no `Debug` text.
#[derive(Clone)]
pub struct NodeKeyTable {
    bodies: BTreeMap<BodyLookupKey, BodyKeys>,
}

impl NodeKeyTable {
    #[cfg(feature = "construct")]
    pub(crate) fn new(bodies: Vec<(BodyIdentity, Vec<Option<NodeKey>>)>) -> Self {
        Self {
            bodies: bodies
                .into_iter()
                .map(|(owner, keys)| (owner.lookup_key(), BodyKeys { owner, keys }))
                .collect(),
        }
    }

    /// The key retained for `node`. Bodies this check did not produce, and
    /// nodes it gave no key, return `None`.
    pub fn node_key(&self, node: CheckedNode<'_>) -> Option<&NodeKey> {
        let identity = node.body().identity();
        let retained = self.bodies.get(&identity.lookup_key())?;
        if !identity.ptr_eq(&retained.owner) {
            return None;
        }
        retained.keys.get(node.id().index())?.as_ref()
    }

    /// Whether the table holds `body`'s own identity token. The charge is one
    /// unit, then one per held body, before the lookup.
    ///
    /// # Errors
    ///
    /// The caller's first refusal.
    #[implements("FR-226-AC-13")]
    pub fn authenticates_with_work<E>(
        &self,
        body: &CheckedBody,
        work: &mut impl FnMut(u64) -> Result<(), E>,
    ) -> Result<bool, E> {
        work(1)?;
        let identity = body.identity();
        let owner = identity.lookup_key();
        for _ in 0..self.bodies.len() {
            work(1)?;
        }
        let Some(retained) = self.bodies.get(&owner) else {
            return Ok(false);
        };
        Ok(identity.ptr_eq(&retained.owner))
    }
}
