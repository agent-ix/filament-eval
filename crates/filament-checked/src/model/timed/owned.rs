// SPDX-License-Identifier: AGPL-3.0-or-later
//! The owned operations of the two recursive clock records.
//!
//! A guard part nests through its families, and a collection write through
//! its sources, as deep as the checked expression does. Drop and `Debug` of
//! both, and clone and equality of a write, follow that nest from a heap
//! stack.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::convert::Infallible;
use core::fmt;
use core::marker::PhantomData;
use core::ops::ControlFlow;

use filament_walk::{drop_children, walk, Children, Walk};
use ix_trace_rs::implements;

use super::{CheckedClockFamily, CheckedClockGuardPart, CheckedClockWritten};
use crate::debug_nest::{debug_nest, DebugField, DebugNode};

impl Drop for CheckedClockGuardPart {
    #[implements("FR-356-AC-8")]
    fn drop(&mut self) {
        drop_children(self, |part, pending| {
            for mut family in part.families.drain(..) {
                pending.append(&mut family.parts);
            }
        });
    }
}

/// A node of a guard part's or a family's derived `Debug` form.
enum Guard<'a> {
    Part(&'a CheckedClockGuardPart),
    Family(&'a CheckedClockFamily),
}

#[implements("FR-356-AC-14")]
fn show_guard(f: &mut fmt::Formatter<'_>, root: Guard<'_>) -> fmt::Result {
    use DebugField::{Nodes, Value};
    debug_nest(f, root, |node| match node {
        Guard::Part(part) => DebugNode::record(
            "CheckedClockGuardPart",
            [
                ("data", Value(&part.data)),
                ("presences", Value(&part.presences)),
                ("element_presences", Value(&part.element_presences)),
                ("elements", Value(&part.elements)),
                ("binders", Value(&part.binders)),
                (
                    "empty_collection_branch",
                    Value(&part.empty_collection_branch),
                ),
                ("clocks", Value(&part.clocks)),
                (
                    "families",
                    Nodes(part.families.iter().map(Guard::Family).collect()),
                ),
            ],
        ),
        Guard::Family(family) => DebugNode::record(
            "CheckedClockFamily",
            [
                ("path", Value(&family.path)),
                ("each", Value(&family.each)),
                (
                    "parts",
                    Nodes(family.parts.iter().map(Guard::Part).collect()),
                ),
            ],
        ),
    })
}

impl fmt::Debug for CheckedClockGuardPart {
    #[implements("FR-356-AC-14")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        show_guard(f, Guard::Part(self))
    }
}

impl fmt::Debug for CheckedClockFamily {
    #[implements("FR-356-AC-14")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        show_guard(f, Guard::Family(self))
    }
}

impl Drop for CheckedClockWritten {
    #[implements("FR-356-AC-8")]
    fn drop(&mut self) {
        let leaf = || Self::Element(String::new());
        drop_children(self, |written, pending| match written {
            Self::Field { .. } | Self::Element(_) | Self::Fresh(_) => {}
            Self::Literal { occurrences, .. } => pending.append(occurrences),
            Self::Filter(source) | Self::Flatten(source) | Self::Convert(source) => {
                pending.push(core::mem::replace(&mut **source, leaf()));
            }
            Self::Map { source, body } => {
                pending.push(core::mem::replace(&mut **source, leaf()));
                pending.push(core::mem::replace(&mut **body, leaf()));
            }
        });
    }
}

/// Copies built so far, the children of the node being exited last.
struct Copies<'a> {
    built: Vec<CheckedClockWritten>,
    source: PhantomData<&'a CheckedClockWritten>,
}

impl Copies<'_> {
    /// The last copy built.
    fn copied(&mut self) -> CheckedClockWritten {
        self.built.pop().expect("each written child was copied")
    }
}

impl<'a> Walk for Copies<'a> {
    type Node = &'a CheckedClockWritten;
    type Frame = &'a CheckedClockWritten;
    type Stop = Infallible;

    #[implements("FR-356-AC-14")]
    fn enter(
        &mut self,
        node: Self::Node,
        children: &mut Children<'_, Self::Node>,
    ) -> ControlFlow<Self::Stop, Self::Frame> {
        use CheckedClockWritten as Written;
        match node {
            Written::Field { .. } | Written::Element(_) | Written::Fresh(_) => {}
            Written::Literal { occurrences, .. } => children.extend(occurrences),
            Written::Filter(source) | Written::Flatten(source) | Written::Convert(source) => {
                children.push(source);
            }
            Written::Map { source, body } => {
                children.push(source);
                children.push(body);
            }
        }
        ControlFlow::Continue(node)
    }

    #[implements("FR-356-AC-14")]
    fn exit(&mut self, frame: Self::Frame) -> ControlFlow<Self::Stop> {
        use CheckedClockWritten as Written;
        let copy = match frame {
            Written::Field { field, pre } => Written::Field {
                field: field.clone(),
                pre: *pre,
            },
            Written::Element(name) => Written::Element(name.clone()),
            Written::Fresh(clocks) => Written::Fresh(clocks.clone()),
            Written::Literal { kind, occurrences } => {
                let first = self.built.len().saturating_sub(occurrences.len());
                Written::Literal {
                    kind: *kind,
                    occurrences: self.built.split_off(first),
                }
            }
            Written::Filter(_) => Written::Filter(Box::new(self.copied())),
            Written::Flatten(_) => Written::Flatten(Box::new(self.copied())),
            Written::Convert(_) => Written::Convert(Box::new(self.copied())),
            Written::Map { .. } => {
                let body = Box::new(self.copied());
                let source = Box::new(self.copied());
                Written::Map { source, body }
            }
        };
        self.built.push(copy);
        ControlFlow::Continue(())
    }
}

impl Clone for CheckedClockWritten {
    #[implements("FR-356-AC-14")]
    fn clone(&self) -> Self {
        let mut copies = Copies {
            built: Vec::new(),
            source: PhantomData,
        };
        let ControlFlow::Continue(()) = walk(&mut copies, self);
        copies.copied()
    }
}

impl PartialEq for CheckedClockWritten {
    #[implements("FR-356-AC-14")]
    fn eq(&self, other: &Self) -> bool {
        let mut pending = Vec::from([(self, other)]);
        while let Some((left, right)) = pending.pop() {
            match (left, right) {
                (
                    Self::Field {
                        field: left,
                        pre: left_pre,
                    },
                    Self::Field {
                        field: right,
                        pre: right_pre,
                    },
                ) if left == right && left_pre == right_pre => {}
                (Self::Element(left), Self::Element(right)) if left == right => {}
                (Self::Fresh(left), Self::Fresh(right)) if left == right => {}
                (
                    Self::Literal {
                        kind: left_kind,
                        occurrences: left,
                    },
                    Self::Literal {
                        kind: right_kind,
                        occurrences: right,
                    },
                ) if left_kind == right_kind && left.len() == right.len() => {
                    pending.extend(left.iter().zip(right).rev());
                }
                (Self::Filter(left), Self::Filter(right))
                | (Self::Flatten(left), Self::Flatten(right))
                | (Self::Convert(left), Self::Convert(right)) => pending.push((left, right)),
                (
                    Self::Map {
                        source: left_source,
                        body: left_body,
                    },
                    Self::Map {
                        source: right_source,
                        body: right_body,
                    },
                ) => {
                    pending.push((left_body, right_body));
                    pending.push((left_source, right_source));
                }
                _ => return false,
            }
        }
        true
    }
}

impl fmt::Debug for CheckedClockWritten {
    #[implements("FR-356-AC-14")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use DebugField::{Node, Nodes, Value};
        debug_nest(f, self, |written| match written {
            Self::Field { field, pre } => {
                DebugNode::record("Field", [("field", Value(field)), ("pre", Value(pre))])
            }
            Self::Element(name) => DebugNode::tuple("Element", [Value(name)]),
            Self::Fresh(clocks) => DebugNode::tuple("Fresh", [Value(clocks)]),
            Self::Literal { kind, occurrences } => DebugNode::record(
                "Literal",
                [
                    ("kind", Value(kind)),
                    ("occurrences", Nodes(occurrences.iter().collect())),
                ],
            ),
            Self::Filter(source) => DebugNode::tuple("Filter", [Node(&**source)]),
            Self::Flatten(source) => DebugNode::tuple("Flatten", [Node(&**source)]),
            Self::Convert(source) => DebugNode::tuple("Convert", [Node(&**source)]),
            Self::Map { source, body } => DebugNode::record(
                "Map",
                [("source", Node(&**source)), ("body", Node(&**body))],
            ),
        })
    }
}
