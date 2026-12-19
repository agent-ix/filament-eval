// SPDX-License-Identifier: AGPL-3.0-or-later
//! A claim's Boolean predicate (FR-400).
//!
//! A clock part's data predicate is a predicate with its own clock parts, so
//! the type nests to any depth. Clone, equality, `Debug` and drop each follow
//! that nest from a heap stack.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::convert::Infallible;
use core::fmt;
use core::marker::PhantomData;
use core::ops::ControlFlow;

use filament_exact::NodeKey;
use filament_semantic_value::provenance::OccurrenceKey;
use filament_walk::{drop_children, walk, Children, Walk};
use ix_trace_rs::implements;

use crate::debug_nest::{debug_nest, DebugField, DebugNode};
use crate::model::state_graph::StatePredicate;
use crate::model::timed::CheckedClockConstraint;
use crate::node::{CheckedBody, CheckedNode};

/// A checked Boolean predicate used by a probabilistic claim.
pub struct CheckedPredicate {
    body: Option<CheckedBody>,
    package_claim: Option<OccurrenceKey>,
    package_node: Option<NodeKey>,
    slots: usize,
    clock: Option<Vec<ClaimClockPart>>,
}

/// One convex part of a predicate that reads a clock: a data predicate,
/// absent for `true`, and a conjunction of clock constraints.
#[derive(Debug)]
pub struct ClaimClockPart {
    data: Option<Box<CheckedPredicate>>,
    clocks: Vec<CheckedClockConstraint>,
}

impl ClaimClockPart {
    #[cfg(feature = "construct")]
    pub(crate) fn new(data: Option<CheckedPredicate>, clocks: Vec<CheckedClockConstraint>) -> Self {
        Self {
            data: data.map(Box::new),
            clocks,
        }
    }
    /// The part's data predicate; none when it reads no data.
    #[implements("FR-400-AC-37")]
    pub fn data(&self) -> Option<&CheckedPredicate> {
        self.data.as_deref()
    }
    /// The part's clock constraints.
    #[implements("FR-400-AC-37")]
    pub fn clocks(&self) -> &[CheckedClockConstraint] {
        &self.clocks
    }
}

impl CheckedPredicate {
    /// A predicate over the discrete state: a source body, or the claim
    /// occurrence and expression node of a package predicate.
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        body: Option<CheckedBody>,
        package: Option<(OccurrenceKey, NodeKey)>,
        slots: usize,
    ) -> Self {
        let (package_claim, package_node) = package.unzip();
        Self {
            body,
            package_claim,
            package_node,
            slots,
            clock: None,
        }
    }
    /// A predicate read only through its clock parts.
    #[cfg(feature = "construct")]
    pub(crate) fn clocked(slots: usize, parts: Vec<ClaimClockPart>) -> Self {
        Self {
            body: None,
            package_claim: None,
            package_node: None,
            slots,
            clock: Some(parts),
        }
    }
    /// Source-checked body, absent for a package or clock-reading predicate.
    pub fn body(&self) -> Option<&CheckedBody> {
        self.body.as_ref()
    }
    /// The claim occurrence that owns a package predicate.
    #[implements("FR-400-AC-36")]
    pub fn package_claim(&self) -> Option<&OccurrenceKey> {
        self.package_claim.as_ref()
    }
    /// Package expression node, absent for any other predicate.
    pub fn package_node(&self) -> Option<&NodeKey> {
        self.package_node.as_ref()
    }
    /// Evaluation slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// The clock parts of a predicate that reads a clock; none for one over
    /// the discrete state.
    #[implements("FR-400-AC-37")]
    pub fn clock_parts(&self) -> Option<&[ClaimClockPart]> {
        self.clock.as_deref()
    }
    /// Whether the predicate reads a clock.
    pub fn reads_clock(&self) -> bool {
        self.clock.is_some()
    }


}

impl StatePredicate for CheckedPredicate {
    #[implements("FR-400-AC-41")]
    fn body(&self) -> Option<CheckedNode<'_>> {
        self.body.as_ref().map(CheckedBody::root)
    }
    #[implements("FR-400-AC-41")]
    fn package_claim(&self) -> Option<&OccurrenceKey> {
        self.package_claim.as_ref()
    }
    #[implements("FR-400-AC-41")]
    fn package_predicate_node(&self) -> Option<&NodeKey> {
        self.package_node.as_ref()
    }
    #[implements("FR-400-AC-41")]
    fn slots(&self) -> usize {
        self.slots
    }
}

impl Drop for CheckedPredicate {
    #[implements("FR-400-AC-38")]
    fn drop(&mut self) {
        drop_children(self, |predicate, pending| {
            for part in predicate.clock.take().into_iter().flatten() {
                if let Some(data) = part.data {
                    pending.push(*data);
                }
            }
        });
    }
}

/// A node of the nest's derived `Debug` form.
enum Shown<'a> {
    Predicate(&'a CheckedPredicate),
    Part(&'a ClaimClockPart),
    Parts(&'a [ClaimClockPart]),
    Data(&'a CheckedPredicate),
    Absent,
}

impl fmt::Debug for CheckedPredicate {
    #[implements("FR-400-AC-38")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use DebugField::{Node, Nodes, Value};
        debug_nest(f, Shown::Predicate(self), |shown| match shown {
            Shown::Predicate(predicate) => DebugNode::record(
                "CheckedPredicate",
                [
                    ("body", Value(&predicate.body)),
                    ("package_claim", Value(&predicate.package_claim)),
                    ("package_node", Value(&predicate.package_node)),
                    ("slots", Value(&predicate.slots)),
                    (
                        "clock",
                        Node(
                            predicate
                                .clock
                                .as_deref()
                                .map_or(Shown::Absent, Shown::Parts),
                        ),
                    ),
                ],
            ),
            Shown::Part(part) => DebugNode::record(
                "ClaimClockPart",
                [
                    ("data", Node(part.data().map_or(Shown::Absent, Shown::Data))),
                    ("clocks", Value(&part.clocks)),
                ],
            ),
            Shown::Parts(parts) => {
                DebugNode::tuple("Some", [Nodes(parts.iter().map(Shown::Part).collect())])
            }
            Shown::Data(data) => DebugNode::tuple("Some", [Node(Shown::Predicate(data))]),
            Shown::Absent => DebugNode::unit("None"),
        })
    }
}
