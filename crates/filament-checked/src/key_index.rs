// SPDX-License-Identifier: AGPL-3.0-or-later
//! Positions found by node key without a hash map: buckets by the key's
//! cached structural hash, confirmed by equality.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use filament_exact::NodeKey;
use core::hash::{Hash, Hasher};

/// The cached structural word a node key writes into a hasher.
fn structural_hash(key: &NodeKey) -> u64 {
    struct Word(u64);
    impl Hasher for Word {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for byte in bytes {
                self.0 = self.0.rotate_left(8) ^ u64::from(*byte);
            }
        }
        fn write_u64(&mut self, word: u64) {
            self.0 ^= word;
        }
    }
    let mut word = Word(0);
    key.hash(&mut word);
    word.finish()
}

/// Table positions by the structural hash of the node key each holds.
///
/// A lookup compares node keys only against positions of equal hash, so a
/// key's nesting depth is not multiplied by the size of the table.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct KeyIndex {
    buckets: BTreeMap<u64, Vec<usize>>,
}

impl KeyIndex {
    /// Add `position` under `key`.
    #[cfg(feature = "construct")]
    pub(crate) fn insert(&mut self, key: &NodeKey, position: usize) {
        self.buckets
            .entry(structural_hash(key))
            .or_default()
            .push(position);
    }

    /// The first position under `key`'s hash that `holds_key` confirms.
    pub(crate) fn find(&self, key: &NodeKey, holds_key: impl Fn(usize) -> bool) -> Option<usize> {
        self.buckets
            .get(&structural_hash(key))?
            .iter()
            .copied()
            .find(|position| holds_key(*position))
    }
}
