// SPDX-License-Identifier: AGPL-3.0-or-later
//! A claim's Boolean predicate (FR-400).
//!
//! A clock part's data predicate is a predicate with its own clock parts, so
//! the type nests to any depth. Clone, equality, `Debug` and drop each follow
//! that nest from a heap stack.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;
use core::convert::Infallible;
use core::fmt;
use core::marker::PhantomData;
use core::ops::ControlFlow;

use filament_exact::NodeKey;
use filament_semantic_value::provenance::OccurrenceKey;
use filament_walk::{drop_children, walk, Children, Walk};
use ix_trace_rs::implements;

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
#[derive(Clone, Debug, PartialEq)]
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

    /// The data predicates of this predicate's clock parts, in part order.
    fn data_predicates(&self) -> impl Iterator<Item = &Self> {
        self.clock.iter().flatten().filter_map(ClaimClockPart::data)
    }

    /// A copy of this predicate whose data predicates are the next ones of
    /// `data`, in part order.
    fn copy_over(&self, data: &mut impl Iterator<Item = Self>) -> Self {
        Self {
            body: self.body.clone(),
            package_claim: self.package_claim.clone(),
            package_node: self.package_node.clone(),
            slots: self.slots,
            clock: self.clock.as_ref().map(|parts| {
                parts
                    .iter()
                    .map(|part| ClaimClockPart {
                        data: part.data.as_ref().and_then(|_| data.next()).map(Box::new),
                        clocks: part.clocks.clone(),
                    })
                    .collect()
            }),
        }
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

/// Copies built so far, each predicate's data copies last.
struct Copies<'a> {
    built: Vec<CheckedPredicate>,
    source: PhantomData<&'a CheckedPredicate>,
}

impl<'a> Walk for Copies<'a> {
    type Node = &'a CheckedPredicate;
    type Frame = &'a CheckedPredicate;
    type Stop = Infallible;

    fn enter(
        &mut self,
        node: Self::Node,
        children: &mut Children<'_, Self::Node>,
    ) -> ControlFlow<Self::Stop, Self::Frame> {
        children.extend(node.data_predicates());
        ControlFlow::Continue(node)
    }

    fn exit(&mut self, frame: Self::Frame) -> ControlFlow<Self::Stop> {
        let first = self
            .built
            .len()
            .saturating_sub(frame.data_predicates().count());
        let mut data = self.built.split_off(first).into_iter();
        self.built.push(frame.copy_over(&mut data));
        ControlFlow::Continue(())
    }
}

impl Clone for CheckedPredicate {
    #[implements("FR-400-AC-38")]
    fn clone(&self) -> Self {
        let mut copies = Copies {
            built: Vec::new(),
            source: PhantomData,
        };
        for data in self.data_predicates() {
            let ControlFlow::Continue(()) = walk(&mut copies, data);
        }
        self.copy_over(&mut copies.built.into_iter())
    }
}

impl PartialEq for CheckedPredicate {
    #[implements("FR-400-AC-38")]
    fn eq(&self, other: &Self) -> bool {
        let mut pending = Vec::from([(self, other)]);
        while let Some((left, right)) = pending.pop() {
            if left.slots != right.slots
                || left.body != right.body
                || left.package_claim != right.package_claim
                || left.package_node != right.package_node
            {
                return false;
            }
            let (left, right) = match (&left.clock, &right.clock) {
                (None, None) => continue,
                (Some(left), Some(right)) if left.len() == right.len() => (left, right),
                _ => return false,
            };
            for (left, right) in left.iter().zip(right) {
                if left.clocks != right.clocks {
                    return false;
                }
                match (left.data(), right.data()) {
                    (None, None) => {}
                    (Some(left), Some(right)) => pending.push((left, right)),
                    _ => return false,
                }
            }
        }
        true
    }
}

/// One piece of the derived `Debug` form of the nest, at an indent level.
enum Piece<'a> {
    /// Written in both forms.
    Text(&'static str),
    /// Written in the plain form only.
    Plain(&'static str),
    /// Written in the alternate form only.
    Pretty(&'static str),
    /// A line break and indent, in the alternate form only.
    Line(usize),
    /// A value whose type holds no predicate.
    Value(&'a dyn fmt::Debug, usize),
    Predicate(&'a CheckedPredicate, usize),
    Part(&'a ClaimClockPart, usize),
}

/// The pieces of `Name { field: value, .. }`.
fn record<'a>(
    pieces: &mut Children<'_, Piece<'a>>,
    name: &'static str,
    level: usize,
    fields: impl IntoIterator<Item = (&'static str, Field<'a>)>,
) {
    pieces.push(Piece::Text(name));
    pieces.push(Piece::Text(" {"));
    pieces.push(Piece::Plain(" "));
    for (index, (label, field)) in fields.into_iter().enumerate() {
        if index > 0 {
            pieces.push(Piece::Plain(", "));
            pieces.push(Piece::Pretty(","));
        }
        pieces.push(Piece::Line(level + 1));
        pieces.push(Piece::Text(label));
        pieces.push(Piece::Text(": "));
        field.pieces(pieces, level + 1);
    }
    pieces.push(Piece::Pretty(","));
    pieces.push(Piece::Plain(" "));
    pieces.push(Piece::Line(level));
    pieces.push(Piece::Text("}"));
}

/// A field of the nest's two records.
enum Field<'a> {
    Value(&'a dyn fmt::Debug),
    Data(Option<&'a CheckedPredicate>),
    Parts(Option<&'a [ClaimClockPart]>),
}

impl<'a> Field<'a> {
    fn pieces(self, out: &mut Children<'_, Piece<'a>>, level: usize) {
        match self {
            Self::Value(value) => out.push(Piece::Value(value, level)),
            Self::Data(None) | Self::Parts(None) => out.push(Piece::Text("None")),
            Self::Data(Some(data)) => {
                out.push(Piece::Text("Some("));
                out.push(Piece::Line(level + 1));
                out.push(Piece::Predicate(data, level + 1));
                out.push(Piece::Pretty(","));
                out.push(Piece::Line(level));
                out.push(Piece::Text(")"));
            }
            Self::Parts(Some(parts)) => {
                out.push(Piece::Text("Some("));
                out.push(Piece::Line(level + 1));
                out.push(Piece::Text("["));
                for (index, part) in parts.iter().enumerate() {
                    if index > 0 {
                        out.push(Piece::Plain(", "));
                    }
                    out.push(Piece::Line(level + 2));
                    out.push(Piece::Part(part, level + 2));
                    out.push(Piece::Pretty(","));
                }
                if !parts.is_empty() {
                    out.push(Piece::Line(level + 1));
                }
                out.push(Piece::Text("]"));
                out.push(Piece::Pretty(","));
                out.push(Piece::Line(level));
                out.push(Piece::Text(")"));
            }
        }
    }
}

/// Write `value` in its alternate form, each further line at `level`.
fn indented(f: &mut fmt::Formatter<'_>, value: &dyn fmt::Debug, level: usize) -> fmt::Result {
    for (index, line) in format!("{value:#?}").split('\n').enumerate() {
        if index > 0 {
            line_break(f, level)?;
        }
        f.write_str(line)?;
    }
    Ok(())
}

fn line_break(f: &mut fmt::Formatter<'_>, level: usize) -> fmt::Result {
    f.write_str("\n")?;
    (0..level).try_for_each(|_| f.write_str("    "))
}

struct Writer<'f, 'b, 'a> {
    f: &'f mut fmt::Formatter<'b>,
    source: PhantomData<&'a CheckedPredicate>,
}

impl<'a> Walk for Writer<'_, '_, 'a> {
    type Node = Piece<'a>;
    type Frame = ();
    type Stop = fmt::Error;

    fn enter(
        &mut self,
        node: Self::Node,
        children: &mut Children<'_, Self::Node>,
    ) -> ControlFlow<Self::Stop, Self::Frame> {
        let pretty = self.f.alternate();
        let written = match node {
            Piece::Text(text) => self.f.write_str(text),
            Piece::Plain(text) if !pretty => self.f.write_str(text),
            Piece::Pretty(text) if pretty => self.f.write_str(text),
            Piece::Line(level) if pretty => line_break(self.f, level),
            Piece::Plain(_) | Piece::Pretty(_) | Piece::Line(_) => Ok(()),
            Piece::Value(value, level) if pretty => indented(self.f, value, level),
            Piece::Value(value, _) => value.fmt(self.f),
            Piece::Predicate(predicate, level) => {
                record(
                    children,
                    "CheckedPredicate",
                    level,
                    [
                        ("body", Field::Value(&predicate.body)),
                        ("package_claim", Field::Value(&predicate.package_claim)),
                        ("package_node", Field::Value(&predicate.package_node)),
                        ("slots", Field::Value(&predicate.slots)),
                        ("clock", Field::Parts(predicate.clock.as_deref())),
                    ],
                );
                Ok(())
            }
            Piece::Part(part, level) => {
                record(
                    children,
                    "ClaimClockPart",
                    level,
                    [
                        ("data", Field::Data(part.data())),
                        ("clocks", Field::Value(&part.clocks)),
                    ],
                );
                Ok(())
            }
        };
        match written {
            Ok(()) => ControlFlow::Continue(()),
            Err(error) => ControlFlow::Break(error),
        }
    }

    fn exit(&mut self, (): Self::Frame) -> ControlFlow<Self::Stop> {
        ControlFlow::Continue(())
    }
}

impl fmt::Debug for CheckedPredicate {
    #[implements("FR-400-AC-38")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut writer = Writer {
            f,
            source: PhantomData,
        };
        match walk(&mut writer, Piece::Predicate(self, 0)) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(error) => Err(error),
        }
    }
}
