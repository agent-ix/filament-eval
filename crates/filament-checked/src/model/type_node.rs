// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked type declarations read from a checked graph (FR-400).

use alloc::vec::Vec;
use core::fmt;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};
use ix_trace_rs::implements;

use filament_exact::{
    DecimalType, FloatType, Identifier, IntegerInterval, NodeKey, RationalDomain, TextType, UnitId,
};

/// A `scalar_type` checked node's own declared shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScalarShape {
    /// `Boolean`.
    Boolean,
    /// The unbounded mathematical `Integer`.
    Integer,
    /// A `Rational[..]` domain.
    Rational(RationalDomain),
    /// A `Decimal[..]` domain.
    Decimal(DecimalType),
    /// `Float32` or `Float64`.
    Float(FloatType),
    /// A quantity in exactly this unit.
    Quantity(UnitId),
    /// A `Text[..]` domain.
    Text(TextType),
}

/// One declared member of a sum type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SumVariant {
    name: Identifier,
}

impl SumVariant {
    #[cfg(feature = "construct")]
    pub(crate) fn new(name: Identifier) -> Self {
        Self { name }
    }

    /// This variant's declared name.
    pub fn name(&self) -> &str {
        self.name.as_str()
    }
}

/// The declared variants of one sum type and its ordered-enum selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SumVariants {
    ordered: bool,
    variants: Vec<SumVariant>,
}

impl SumVariants {
    #[cfg(feature = "construct")]
    pub(crate) fn from_admitted(variants: Vec<SumVariant>, ordered: bool) -> Self {
        Self { ordered, variants }
    }

    /// The declared variants, in the order admitted by the checker.
    pub fn iter(&self) -> impl Iterator<Item = &SumVariant> {
        self.variants.iter()
    }

    /// Whether this sum selects ordered-enum semantics.
    pub fn is_ordered(&self) -> bool {
        self.ordered
    }

    /// The declared variant count.
    pub fn len(&self) -> usize {
        self.variants.len()
    }

    /// Whether this sum declares no variant.
    pub fn is_empty(&self) -> bool {
        self.variants.is_empty()
    }
}

/// Which composite a checked composite declaration represents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompositeForm {
    /// A record with named fields.
    Record,
    /// A tuple with positional fields.
    Tuple,
    /// A union of alternatives.
    Union,
}

/// A checked package type declaration and its admitted form.
///
/// The variant payloads are non-exhaustive so other crates may read the
/// record but can construct it only through the checker-gated
/// `construct` module.
#[derive(Clone, Eq, PartialEq)]
pub enum CheckedTypeNode {
    /// A scalar type declaration.
    #[non_exhaustive]
    Scalar {
        /// This declaration's checked node identity.
        node: NodeKey,
        /// The declared scalar shape.
        shape: ScalarShape,
    },
    /// A record, tuple, or union declaration.
    #[non_exhaustive]
    Composite {
        /// This declaration's checked node identity.
        node: NodeKey,
        /// The declaration's kernel type identity.
        declaration: NodeKey,
        /// Which composite the declaration is.
        form: CompositeForm,
    },
    /// A declared bounded integer domain.
    #[non_exhaustive]
    BoundedDomain {
        /// This declaration's checked node identity.
        node: NodeKey,
        /// The declared integer bounds.
        bound: IntegerInterval,
    },
    /// A sum-type declaration.
    #[non_exhaustive]
    Sum {
        /// This declaration's checked node identity.
        node: NodeKey,
        /// The declared variants and enum ordering.
        variants: SumVariants,
    },
}

impl DebugWith for CheckedTypeNode {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        match self {
            Self::Scalar { node, shape } => f
                .debug_struct("Scalar")
                .field("node", &NodeKeyDebug(node, table))
                .field("shape", shape)
                .finish(),
            Self::Composite {
                node,
                declaration,
                form,
            } => f
                .debug_struct("Composite")
                .field("node", &NodeKeyDebug(node, table))
                .field("declaration", &NodeKeyDebug(declaration, table))
                .field("form", form)
                .finish(),
            Self::BoundedDomain { node, bound } => f
                .debug_struct("BoundedDomain")
                .field("node", &NodeKeyDebug(node, table))
                .field("bound", bound)
                .finish(),
            Self::Sum { node, variants } => f
                .debug_struct("Sum")
                .field("node", &NodeKeyDebug(node, table))
                .field("variants", variants)
                .finish(),
        }
    }
}

impl fmt::Debug for CheckedTypeNode {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedTypeNode {
    /// This declaration's checked node identity, whichever form it has.
    pub fn node(&self) -> NodeKey {
        match self {
            Self::Scalar { node, .. }
            | Self::Composite { node, .. }
            | Self::BoundedDomain { node, .. }
            | Self::Sum { node, .. } => node.clone(),
        }
    }
}
