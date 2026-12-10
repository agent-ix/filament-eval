// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bounded evaluator read view of a checked scope (FR-400).

use crate::graph::CheckedGraph;
use crate::key::DeclarationKey;
use crate::model::dispatch::DispatchOperation;
use crate::model::operation::OperationTable;
use crate::node::RecordField;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{EffectiveId, NodeKey, VariantId};
use filament_semantic_value::declaration::TypeEnvironment;
use filament_semantic_value::enumeration::{EnumMemberIndex, EnumValue};
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};
use ix_trace_rs::implements;

/// A checked enum binding with only the identity and member data readers use.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedEnumBinding {
    name: String,
    declaration: NodeKey,
    ordered: bool,
    members: Vec<EnumValue>,
}

impl CheckedEnumBinding {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: String,
        declaration: NodeKey,
        ordered: bool,
        members: Vec<EnumValue>,
    ) -> Self {
        Self {
            name,
            declaration,
            ordered,
            members,
        }
    }
    /// Qualified source name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Admitted enum declaration identity.
    pub fn declaration(&self) -> &NodeKey {
        &self.declaration
    }
    /// Whether member order is semantically significant.
    pub const fn ordered(&self) -> bool {
        self.ordered
    }
    /// Members in canonical order.
    pub fn members(&self) -> &[EnumValue] {
        &self.members
    }
}

/// One case in a checked variant type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedVariantCase {
    key: EffectiveId,
    name: String,
    variant: VariantId,
}

impl CheckedVariantCase {
    #[cfg(feature = "construct")]
    pub(crate) fn new(key: EffectiveId, name: String, variant: VariantId) -> Self {
        Self { key, name, variant }
    }
    /// Effective identity of the case.
    pub fn key(&self) -> &EffectiveId {
        &self.key
    }
    /// Case name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Stable enum member identity.
    pub fn variant(&self) -> &VariantId {
        &self.variant
    }
}

/// Evaluator-readable variant type declaration.
#[derive(Clone, Eq, PartialEq)]
pub struct CheckedVariantType {
    key: EffectiveId,
    name: String,
    declaration: DeclarationKey,
    node: NodeKey,
    cases: Vec<CheckedVariantCase>,
}

impl DebugWith for CheckedVariantType {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            key,
            name,
            declaration,
            node,
            cases,
        } = self;
        f.debug_struct("CheckedVariantType")
            .field("key", key)
            .field("name", name)
            .field("declaration", declaration)
            .field("node", &NodeKeyDebug(node, table))
            .field("cases", cases)
            .finish()
    }
}

impl fmt::Debug for CheckedVariantType {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedVariantType {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        key: EffectiveId,
        name: String,
        declaration: DeclarationKey,
        node: NodeKey,
        cases: Vec<CheckedVariantCase>,
    ) -> Self {
        Self {
            key,
            name,
            declaration,
            node,
            cases,
        }
    }
    /// Effective type identity.
    pub fn key(&self) -> &EffectiveId {
        &self.key
    }
    /// Qualified type name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Declaring model record key.
    pub fn declaration(&self) -> &DeclarationKey {
        &self.declaration
    }
    /// Checked variant type node identity.
    pub fn node(&self) -> &NodeKey {
        &self.node
    }
    /// Cases in canonical order.
    pub fn cases(&self) -> &[CheckedVariantCase] {
        &self.cases
    }
}

/// One admitted import: the library's checked graph and the structural
/// identities of the functions it exports.
#[derive(Clone)]
pub struct ImportedGraph {
    graph: Arc<CheckedGraph>,
    exports: Vec<NodeKey>,
}

impl ImportedGraph {
    #[cfg(feature = "construct")]
    pub(crate) fn new(graph: Arc<CheckedGraph>, exports: Vec<NodeKey>) -> Self {
        Self { graph, exports }
    }
}

/// Names the imported package and its exports, not the imported graph's
/// content, which a package imported twice would repeat.
impl fmt::Debug for ImportedGraph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportedGraph")
            .field("package_name", &self.graph.package_name())
            .field("exports", &self.exports)
            .finish()
    }
}

/// Bounded scope projection containing the evaluator's checked lookup data.
#[derive(Clone, Debug, Default)]
pub struct CheckedScopeView {
    types: TypeEnvironment,
    variant_types: Vec<CheckedVariantType>,
    enums: Vec<CheckedEnumBinding>,
    operations: OperationTable,
    record_slots: BTreeMap<(NodeKey, RecordField), usize>,
    ieee_profile: bool,
    enum_member_index: EnumMemberIndex,
    dispatch_operations: Vec<DispatchOperation>,
    imports: Vec<ImportedGraph>,
}

impl CheckedScopeView {
    #[cfg(feature = "construct")]
    #[allow(
        clippy::too_many_arguments,
        reason = "field-for-field checked projection constructor; grouping would duplicate the record schema"
    )]
    pub(crate) fn new(
        types: TypeEnvironment,
        variant_types: Vec<CheckedVariantType>,
        enums: Vec<CheckedEnumBinding>,
        operations: OperationTable,
        record_slots: BTreeMap<(NodeKey, RecordField), usize>,
        ieee_profile: bool,
        enum_member_index: EnumMemberIndex,
        dispatch_operations: Vec<DispatchOperation>,
        imports: Vec<ImportedGraph>,
    ) -> Self {
        Self {
            types,
            variant_types,
            enums,
            operations,
            record_slots,
            ieee_profile,
            enum_member_index,
            dispatch_operations,
            imports,
        }
    }

    /// The checked graph of each admitted import, once per library, in
    /// qualifier order.
    #[implements("FR-109-AC-16")]
    pub fn imported_graphs(&self) -> impl Iterator<Item = &CheckedGraph> {
        self.imports.iter().map(|import| import.graph.as_ref())
    }

    /// The checked graph of the first import, in qualifier order, that
    /// exports `callee`, where an imported call to it is evaluated.
    pub fn imported_graph(&self, callee: &NodeKey) -> Option<&CheckedGraph> {
        self.imports
            .iter()
            .find(|import| import.exports.contains(callee))
            .map(|import| import.graph.as_ref())
    }

    /// Admitted type environment.
    pub fn types(&self) -> &TypeEnvironment {
        &self.types
    }
    /// Variant declarations in checker-supplied order.
    pub fn variant_types(&self) -> &[CheckedVariantType] {
        &self.variant_types
    }
    /// Enum bindings in checker-supplied order.
    pub fn enums(&self) -> &[CheckedEnumBinding] {
        &self.enums
    }
    /// Model operation declarations.
    pub fn operations(&self) -> &OperationTable {
        &self.operations
    }
    /// Position of a checked field identity in its declaring record.
    pub fn record_slot(&self, declaration: &NodeKey, field: &RecordField) -> Option<usize> {
        self.record_slots
            .get(&(declaration.clone(), field.clone()))
            .copied()
    }
    /// Whether the package admitted an IEEE profile.
    pub const fn has_ieee_profile(&self) -> bool {
        self.ieee_profile
    }
    /// Enum member identity index.
    pub fn enum_member_index(&self) -> &EnumMemberIndex {
        &self.enum_member_index
    }
    /// Dispatch operations in the order assigned to checked call nodes.
    pub fn dispatch_operations(&self) -> &[DispatchOperation] {
        &self.dispatch_operations
    }
}
