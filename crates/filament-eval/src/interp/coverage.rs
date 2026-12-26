// SPDX-License-Identifier: AGPL-3.0-or-later
//! The coverage scan: which checked node kinds the evaluator does not yet
//! evaluate, found before any charge.
//!
//! The scan is temporary scaffolding. Admission refuses an entry that reaches
//! an unhandled kind as a typed `CallFailure::Unsupported`, so a case the
//! evaluator cannot run is a loud divergence and never a silent skip. It is
//! deleted with the last unhandled kind.
//!
//! "Clause-node order" is pre-order over the entry's body, the children of a
//! node in `CheckedNode::children` order, entering a callee body at its
//! `Call` or `ImportedCall` node after the node's operands, each callable once.
//! The scan keeps an explicit stack, so a deep body costs no native stack.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use filament_checked::node::CheckedNode;
use filament_checked::{CheckedBody, NodeKind};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::implements;

use crate::unsupported::{
    ExecutionBackendChoice, UnsupportedCause, UnsupportedEntry, UntranslatableConstruct,
    UntranslatableLocation,
};

use super::closure::Callables;
use super::dispatch::{self, Family};
use super::view::UnitView;

/// The first construct of an entry the evaluator does not handle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Unhandled {
    pub(crate) form: &'static str,
    pub(crate) location: ExpressionLocation,
}

impl Unhandled {
    /// The typed `Unsupported` entry that reports this construct.
    #[implements("FR-007-AC-2")]
    pub(crate) fn entry(&self) -> UnsupportedEntry {
        UnsupportedEntry {
            backend: ExecutionBackendChoice::Interpreter,
            cause: UnsupportedCause::Untranslatable {
                construct: UntranslatableConstruct::ExpressionForm(self.form.into()),
                location: UntranslatableLocation::Expression(self.location.clone()),
            },
        }
    }
}

/// Where a scan starts.
#[derive(Clone, Copy)]
pub(crate) enum Entry<'a> {
    /// A function of a unit, by its index.
    Function { unit: usize, function: usize },
    /// A checked expression body of a unit.
    Body { unit: usize, body: &'a CheckedBody },
}

enum Item<'a> {
    Node {
        unit: usize,
        node: CheckedNode<'a>,
    },
    Callee {
        unit: usize,
        function: usize,
        site: ExpressionLocation,
    },
}

/// The first node of `entry`, in clause-node order, whose kind the evaluator
/// does not handle.
pub(crate) fn first_unhandled(
    units: &[UnitView<'_>],
    callables: &Callables,
    entry: Entry<'_>,
) -> Option<Unhandled> {
    let mut entered = BTreeSet::new();
    let mut pending = Vec::new();
    match entry {
        Entry::Function { unit, function } => pending.push(Item::Callee {
            unit,
            function,
            site: ExpressionLocation::root(ExpressionOwner::Expression),
        }),
        Entry::Body { unit, body } => pending.push(Item::Node {
            unit,
            node: body.root(),
        }),
    }
    while let Some(item) = pending.pop() {
        match item {
            Item::Callee {
                unit,
                function,
                site,
            } => {
                if !entered.insert((unit, function)) {
                    continue;
                }
                let Some(state) = units
                    .get(unit)
                    .and_then(|view| view.functions.function_state(function))
                else {
                    return Some(unresolved(site));
                };
                pending.push(Item::Node {
                    unit,
                    node: state.body(),
                });
            }
            Item::Node { unit, node } => {
                let kind = node.kind();
                if !dispatch::handles(kind) {
                    return Some(Unhandled {
                        form: dispatch::form_name(kind),
                        location: node.location().clone(),
                    });
                }
                match kind {
                    NodeKind::Call { function, .. } => {
                        pending.push(Item::Callee {
                            unit,
                            function: *function,
                            site: node.location().clone(),
                        });
                    }
                    NodeKind::ImportedCall { callee, .. } => match callables.resolve(callee) {
                        Some(located) => pending.push(Item::Callee {
                            unit: located.unit,
                            function: located.function,
                            site: node.location().clone(),
                        }),
                        None => return Some(unresolved(node.location().clone())),
                    },
                    _ => {}
                }
                pending.extend(
                    node.children()
                        .into_iter()
                        .rev()
                        .map(|node| Item::Node { unit, node }),
                );
            }
        }
    }
    None
}

/// Whether the body of a `Value`-family expression holds a node that only the
/// clause entry evaluates: `Pre`, `NamedPopulation`, `PopulationObjects` or
/// `History`.
pub(crate) fn outside_value_family(body: &CheckedBody) -> bool {
    let mut pending = alloc::vec![body.root()];
    while let Some(node) = pending.pop() {
        if dispatch::family(node.kind()) == Family::Clause {
            return true;
        }
        pending.extend(node.children());
    }
    false
}

/// A callee or function that resolves to no function of the closure. It is
/// refused before any charge like an unhandled kind, so an unresolvable callee
/// never counts as covered.
fn unresolved(site: ExpressionLocation) -> Unhandled {
    Unhandled {
        form: "call",
        location: site,
    }
}
