// SPDX-License-Identifier: AGPL-3.0-or-later
//! The derived `Debug` form of a recursive type, written from a heap stack.
//!
//! A derived `Debug` recurses once per level of nesting. A type that writes
//! its form through [`debug_nest`] describes one node at a time instead, and
//! the nested nodes wait on an explicit stack. The text is the derived one in
//! the plain, alternate and hexadecimal forms.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;

use ix_trace_rs::implements;

/// One field of a node's derived `Debug` form.
pub(crate) enum DebugField<'a, N> {
    /// A value whose type holds no node, written by its own `Debug`.
    Value(&'a dyn fmt::Debug),
    /// A nested node.
    Node(N),
    /// A list of nested nodes, written as a derived `Vec` is.
    Nodes(Vec<N>),
}

/// One node of a recursive value as its derived `Debug` writes it.
pub(crate) struct DebugNode<'a, N> {
    name: &'static str,
    braced: bool,
    fields: Vec<(&'static str, DebugField<'a, N>)>,
}

impl<'a, N> DebugNode<'a, N> {
    /// A unit variant: `Name`.
    pub(crate) fn unit(name: &'static str) -> Self {
        Self {
            name,
            braced: false,
            fields: Vec::new(),
        }
    }

    /// A tuple variant: `Name(a, b)`.
    pub(crate) fn tuple(
        name: &'static str,
        fields: impl IntoIterator<Item = DebugField<'a, N>>,
    ) -> Self {
        Self {
            name,
            braced: false,
            fields: fields.into_iter().map(|field| ("", field)).collect(),
        }
    }

    /// A struct or struct variant: `Name { a: x, b: y }`.
    pub(crate) fn record(
        name: &'static str,
        fields: impl IntoIterator<Item = (&'static str, DebugField<'a, N>)>,
    ) -> Self {
        Self {
            name,
            braced: true,
            fields: fields.into_iter().collect(),
        }
    }
}

/// What remains to be written.
enum Pending<'a, N> {
    /// Written in both forms.
    Text(&'static str),
    /// Written in the plain form only.
    Plain(&'static str),
    /// Written in the alternate form only.
    Pretty(&'static str),
    /// A line break and indent, in the alternate form only.
    Line(usize),
    Value(&'a dyn fmt::Debug, usize),
    Node(N, usize),
}

/// The pieces of one node's form at `level`, in writing order.
fn pieces<N>(node: DebugNode<'_, N>, level: usize) -> Vec<Pending<'_, N>> {
    let mut out = Vec::from([Pending::Text(node.name)]);
    if node.fields.is_empty() {
        return out;
    }
    let braced = node.braced;
    out.push(Pending::Text(if braced { " {" } else { "(" }));
    if braced {
        out.push(Pending::Plain(" "));
    }
    for (index, (label, field)) in node.fields.into_iter().enumerate() {
        if index > 0 {
            out.push(Pending::Plain(", "));
        }
        out.push(Pending::Line(level + 1));
        if braced {
            out.push(Pending::Text(label));
            out.push(Pending::Text(": "));
        }
        match field {
            DebugField::Value(value) => out.push(Pending::Value(value, level + 1)),
            DebugField::Node(child) => out.push(Pending::Node(child, level + 1)),
            DebugField::Nodes(children) => {
                let empty = children.is_empty();
                out.push(Pending::Text("["));
                for (index, child) in children.into_iter().enumerate() {
                    if index > 0 {
                        out.push(Pending::Plain(", "));
                    }
                    out.push(Pending::Line(level + 2));
                    out.push(Pending::Node(child, level + 2));
                    out.push(Pending::Pretty(","));
                }
                if !empty {
                    out.push(Pending::Line(level + 1));
                }
                out.push(Pending::Text("]"));
            }
        }
        out.push(Pending::Pretty(","));
    }
    if braced {
        out.push(Pending::Plain(" "));
    }
    out.push(Pending::Line(level));
    out.push(Pending::Text(if braced { "}" } else { ")" }));
    out
}

struct FlagProbe(Cell<u32>);

impl fmt::Debug for FlagProbe {
    #[allow(
        deprecated,
        reason = "flags is the stable accessor for the debug radix"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.set(f.flags());
        Ok(())
    }
}

/// The radix a hexadecimal `Debug` format asks of integers.
#[derive(Clone, Copy)]
enum Radix {
    Decimal,
    Lower,
    Upper,
}

impl Radix {
    /// The radix of `f`. A value's alternate form is built in a formatter of
    /// its own, so that its lines can be indented, and needs the radix.
    #[allow(
        deprecated,
        reason = "the dedicated radix getters are unstable; the bit positions are probed"
    )]
    fn of(f: &fmt::Formatter<'_>) -> Result<Self, fmt::Error> {
        let probe = FlagProbe(Cell::new(0));
        let mut sink = String::new();
        fmt::write(&mut sink, format_args!("{probe:?}"))?;
        let plain = probe.0.get();
        fmt::write(&mut sink, format_args!("{probe:x?}"))?;
        let lower = probe.0.get() ^ plain;
        fmt::write(&mut sink, format_args!("{probe:X?}"))?;
        let upper = probe.0.get() ^ plain;
        let flags = f.flags();
        Ok(if flags & lower != 0 {
            Self::Lower
        } else if flags & upper != 0 {
            Self::Upper
        } else {
            Self::Decimal
        })
    }

    fn pretty(self, value: &dyn fmt::Debug) -> Result<String, fmt::Error> {
        let mut text = String::new();
        match self {
            Self::Decimal => fmt::write(&mut text, format_args!("{value:#?}"))?,
            Self::Lower => fmt::write(&mut text, format_args!("{value:#x?}"))?,
            Self::Upper => fmt::write(&mut text, format_args!("{value:#X?}"))?,
        }
        Ok(text)
    }
}

fn line_break(f: &mut fmt::Formatter<'_>, level: usize) -> fmt::Result {
    f.write_str("\n")?;
    (0..level).try_for_each(|_| f.write_str("    "))
}

/// Write `root` in its derived `Debug` form, `describe` giving each node.
#[implements("FR-356-AC-14", "FR-400-AC-38")]
pub(crate) fn debug_nest<'a, N>(
    f: &mut fmt::Formatter<'_>,
    root: N,
    mut describe: impl FnMut(N) -> DebugNode<'a, N>,
) -> fmt::Result {
    let pretty = f.alternate();
    let radix = if pretty {
        Radix::of(f)?
    } else {
        Radix::Decimal
    };
    let mut pending = Vec::from([Pending::Node(root, 0)]);
    while let Some(next) = pending.pop() {
        match next {
            Pending::Text(text) => f.write_str(text)?,
            Pending::Plain(text) if !pretty => f.write_str(text)?,
            Pending::Pretty(text) if pretty => f.write_str(text)?,
            Pending::Line(level) if pretty => line_break(f, level)?,
            Pending::Plain(_) | Pending::Pretty(_) | Pending::Line(_) => {}
            Pending::Value(value, level) if pretty => {
                for (index, line) in radix.pretty(value)?.split('\n').enumerate() {
                    if index > 0 {
                        line_break(f, level)?;
                    }
                    f.write_str(line)?;
                }
            }
            Pending::Value(value, _) => value.fmt(f)?,
            Pending::Node(node, level) => {
                pending.extend(pieces(describe(node), level).into_iter().rev());
            }
        }
    }
    Ok(())
}
