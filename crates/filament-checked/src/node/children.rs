// SPDX-License-Identifier: AGPL-3.0-or-later
//! Allocation-free, double-ended iteration over a node's operands.

use core::array;
use core::iter::FusedIterator;
use core::slice;

use ix_trace_rs::implements;

use super::{CaseArm, CheckedNode, NodeId, NodeKind, RecordSlot};

/// An allocation-free, double-ended iterator over a checked node's operands.
#[derive(Clone)]
pub struct CheckedChildren<'a> {
    parent: CheckedNode<'a>,
    ids: NodeChildIds<'a, NodeId>,
}

impl<'a> CheckedChildren<'a> {
    pub(super) fn new(parent: CheckedNode<'a>) -> Self {
        Self {
            parent,
            ids: NodeChildIds::new(parent.kind()),
        }
    }
}

impl<'a> Iterator for CheckedChildren<'a> {
    type Item = CheckedNode<'a>;

    #[implements("NFR-141-AC-6")]
    fn next(&mut self) -> Option<Self::Item> {
        self.ids.next().map(|id| self.parent.at(id))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.ids.size_hint()
    }
}

impl DoubleEndedIterator for CheckedChildren<'_> {
    #[implements("NFR-141-AC-6")]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.ids.next_back().map(|id| self.parent.at(id))
    }
}

impl ExactSizeIterator for CheckedChildren<'_> {}

impl FusedIterator for CheckedChildren<'_> {}

/// Allocation-free operand identifiers for a checked node kind.
#[derive(Clone)]
pub struct NodeChildIds<'a, C> {
    prefix: array::IntoIter<Option<C>, 3>,
    tail: NodeChildTail<'a, C>,
    remaining: usize,
}

impl<'a, C: Copy> NodeChildIds<'a, C> {
    /// Iterate the direct operands of `kind` in evaluation order.
    #[implements("NFR-141-AC-6")]
    pub fn new<L>(kind: &'a NodeKind<C, L>) -> Self {
        use NodeKind::*;

        match kind {
            Literal(_)
            | ReferenceLiteral { .. }
            | Local(_)
            | ProtocolReference { .. }
            | StepRead { .. }
            | PopulationObjects { .. }
            | NamedPopulation { .. } => Self::with_children([None; 3], NodeChildTail::Empty),
            Seq {
                low, high, body, ..
            } => Self::with_children([Some(*low), Some(*high), Some(*body)], NodeChildTail::Empty),
            Coerce(operand, _)
            | Negate(operand)
            | QuantityNegate(operand)
            | Not(operand)
            | Field { operand, .. }
            | Attribute {
                reference: operand, ..
            }
            | History {
                reference: operand, ..
            }
            | Navigate {
                reference: operand, ..
            }
            | Present(operand)
            | PlacePresence {
                reference: operand, ..
            }
            | SlotPresence {
                reference: operand, ..
            }
            | Value(operand)
            | OptionSome(operand)
            | ConvertCollection { operand, .. }
            | ConvertScalar(_, operand)
            | ConvertText(_, operand)
            | IeeeToRational(operand, _)
            | RationalNegate(operand, _)
            | DecimalNegate(operand, _)
            | ConvertDecimal(operand, _)
            | Flatten(operand)
            | Size(operand)
            | BytesLength(operand)
            | DropFirst(operand)
            | Pre(operand)
            | TupleProject { operand, .. }
            | StepIdentityProject { operand, .. }
            | IeeeSquareRoot(_, operand) => {
                Self::with_children([Some(*operand), None, None], NodeChildTail::Empty)
            }
            PlaceReference {
                reference, slots, ..
            } => Self::with_children([Some(*reference), None, None], NodeChildTail::nodes(slots)),
            Let { value, body, .. } => {
                Self::with_children([Some(*value), Some(*body), None], NodeChildTail::Empty)
            }
            If {
                condition,
                then,
                otherwise,
            } => Self::with_children(
                [Some(*condition), Some(*then), Some(*otherwise)],
                NodeChildTail::Empty,
            ),
            Arithmetic(_, left, right)
            | IntegerDivision { left, right, .. }
            | Divide { left, right, .. }
            | Rational { left, right, .. }
            | Decimal { left, right, .. }
            | Ieee(_, _, left, right)
            | Quantity(_, left, right)
            | QuantityScale {
                quantity: left,
                factor: right,
            }
            | QuantityScaleDiv {
                quantity: left,
                factor: right,
            }
            | Index {
                collection: left,
                index: right,
                ..
            }
            | QuantityPower(left, right)
            | Order(_, _, left, right)
            | Equality(_, _, left, right)
            | IeeeNumericEquality(left, right)
            | IeeeTotalOrder(_, left, right)
            | IeeeBitIdentical(left, right)
            | BytesConcat(left, right)
            | Connective(_, _, left, right)
            | Contains(left, right)
            | RemoveOne(left, right)
            | Reaches {
                source: left,
                target: right,
                ..
            }
            | ReachesEnd {
                source: left,
                target: right,
                ..
            } => Self::with_children([Some(*left), Some(*right), None], NodeChildTail::Empty),
            IeeeFloat32Fma(_, first, second, third) | IeeeFloat64Fma(_, first, second, third) => {
                Self::with_children(
                    [Some(*first), Some(*second), Some(*third)],
                    NodeChildTail::Empty,
                )
            }
            Call { arguments, .. }
            | ImportedCall { arguments, .. }
            | Tuple { arguments, .. }
            | UnionValue { arguments, .. }
            | Collection {
                elements: arguments,
                ..
            } => Self::with_children([None; 3], NodeChildTail::nodes(arguments)),
            Map { entries, .. } => {
                Self::with_children([None; 3], NodeChildTail::map_entries(entries))
            }
            Record { slots, .. } => {
                Self::with_children([None; 3], NodeChildTail::record_slots(slots))
            }
            Query { source, body, .. } => {
                Self::with_children([Some(*source), Some(*body), None], NodeChildTail::Empty)
            }
            Fold {
                source,
                step,
                identity,
                ..
            } => Self::with_children(
                [Some(*source), *identity, Some(*step)],
                NodeChildTail::Empty,
            ),
            AllInstances { population } => {
                Self::with_children([Some(*population), None, None], NodeChildTail::Empty)
            }
            Case {
                scrutinee, arms, ..
            } => Self::with_children(
                [Some(*scrutinee), None, None],
                NodeChildTail::case_arms(arms),
            ),
            Lookup {
                population,
                reference,
                ..
            } => Self::with_children(
                [Some(*population), Some(*reference), None],
                NodeChildTail::Empty,
            ),
            Dispatch {
                receiver,
                arguments,
                ..
            } => Self::with_children(
                [Some(*receiver), None, None],
                NodeChildTail::nodes(arguments),
            ),
            #[cfg(seam_probe)]
            __SeamProbe => unreachable!("never constructed outside the probe build"),
        }
    }

    fn with_children(prefix: [Option<C>; 3], tail: NodeChildTail<'a, C>) -> Self {
        let prefix_len = prefix.iter().flatten().count();
        let remaining = prefix_len + tail.len();
        Self {
            prefix: prefix.into_iter(),
            tail,
            remaining,
        }
    }
}

impl<C: Copy> Iterator for NodeChildIds<'_, C> {
    type Item = C;

    #[implements("NFR-141-AC-6")]
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(child) = self.prefix.by_ref().flatten().next() {
            self.remaining -= 1;
            return Some(child);
        }
        self.tail.next().inspect(|_| self.remaining -= 1)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<C: Copy> DoubleEndedIterator for NodeChildIds<'_, C> {
    #[implements("NFR-141-AC-6")]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.tail
            .next_back()
            .or_else(|| self.prefix.by_ref().rev().flatten().next())
            .inspect(|_| self.remaining -= 1)
    }
}

impl<C: Copy> ExactSizeIterator for NodeChildIds<'_, C> {}

impl<C: Copy> FusedIterator for NodeChildIds<'_, C> {}

#[derive(Clone)]
enum NodeChildTail<'a, C> {
    Empty,
    Nodes(slice::Iter<'a, C>),
    MapEntries {
        entries: &'a [(C, C)],
        front: usize,
        back: usize,
    },
    RecordSlots {
        slots: slice::Iter<'a, RecordSlot<C>>,
        remaining: usize,
    },
    CaseArms(slice::Iter<'a, CaseArm<C>>),
}

impl<'a, C: Copy> NodeChildTail<'a, C> {
    fn nodes(children: &'a [C]) -> Self {
        Self::Nodes(children.iter())
    }

    fn map_entries(entries: &'a [(C, C)]) -> Self {
        Self::MapEntries {
            entries,
            front: 0,
            back: entries.len() * 2,
        }
    }

    fn record_slots(slots: &'a [RecordSlot<C>]) -> Self {
        let remaining = slots
            .iter()
            .filter(|slot| matches!(slot, RecordSlot::Present(_)))
            .count();
        Self::RecordSlots {
            slots: slots.iter(),
            remaining,
        }
    }

    fn case_arms(arms: &'a [CaseArm<C>]) -> Self {
        Self::CaseArms(arms.iter())
    }

    fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Nodes(children) => children.len(),
            Self::MapEntries { front, back, .. } => back - front,
            Self::RecordSlots { remaining, .. } => *remaining,
            Self::CaseArms(arms) => arms.len(),
        }
    }
}

impl<C: Copy> Iterator for NodeChildTail<'_, C> {
    type Item = C;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Empty => None,
            Self::Nodes(children) => children.next().copied(),
            Self::MapEntries {
                entries,
                front,
                back,
            } => {
                if front == back {
                    return None;
                }
                let index = *front;
                *front += 1;
                let (key, value) = entries[index / 2];
                Some(if index % 2 == 0 { key } else { value })
            }
            Self::RecordSlots { slots, remaining } => loop {
                match slots.next()? {
                    RecordSlot::Present(child) => {
                        *remaining -= 1;
                        return Some(*child);
                    }
                    RecordSlot::Absent | RecordSlot::Null => {}
                }
            },
            Self::CaseArms(arms) => arms.next().map(|arm| arm.body),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.len();
        (remaining, Some(remaining))
    }
}

impl<C: Copy> DoubleEndedIterator for NodeChildTail<'_, C> {
    fn next_back(&mut self) -> Option<Self::Item> {
        match self {
            Self::Empty => None,
            Self::Nodes(children) => children.next_back().copied(),
            Self::MapEntries {
                entries,
                front,
                back,
            } => {
                if front == back {
                    return None;
                }
                *back -= 1;
                let index = *back;
                let (key, value) = entries[index / 2];
                Some(if index % 2 == 0 { key } else { value })
            }
            Self::RecordSlots { slots, remaining } => loop {
                match slots.next_back()? {
                    RecordSlot::Present(child) => {
                        *remaining -= 1;
                        return Some(*child);
                    }
                    RecordSlot::Absent | RecordSlot::Null => {}
                }
            },
            Self::CaseArms(arms) => arms.next_back().map(|arm| arm.body),
        }
    }
}

impl<C: Copy> ExactSizeIterator for NodeChildTail<'_, C> {}

impl<C: Copy> FusedIterator for NodeChildTail<'_, C> {}
