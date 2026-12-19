// SPDX-License-Identifier: AGPL-3.0-or-later
//! Admitted operations of checked object types (FR-400).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug};
use ix_trace_rs::implements;

use filament_exact::{
    Bounds, EffectiveId, Identifier, Needed, NodeKey, Origin, PhysicalStop, Stop, StorageBudget,
    ValueType,
};
use filament_semantic_value::declaration::TypeEnvironment;

use crate::held::Held;
use crate::key::DeclarationKey;

use super::domain_package::OperationEffect;

/// One admitted operation declaration of an object type.
#[derive(Debug, Eq, PartialEq)]
pub struct OperationDeclaration {
    name: String,
    parameters: Vec<(String, ValueType)>,
    optional_parameters: Vec<bool>,
    required_arity: usize,
    result: Option<ValueType>,
    effect: OperationEffect,
    clock_parameters: Vec<(usize, String)>,
    clock_result: bool,
}

impl OperationDeclaration {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        name: impl Into<String>,
        parameters: Vec<(String, ValueType)>,
        result: Option<ValueType>,
        effect: OperationEffect,
    ) -> Self {
        Self {
            name: name.into(),
            optional_parameters: alloc::vec![false; parameters.len()],
            required_arity: parameters.len(),
            parameters,
            result,
            effect,
            clock_parameters: Vec::new(),
            clock_result: false,
        }
    }

    #[cfg(feature = "construct")]
    pub(crate) fn with_optional_parameters(mut self, optional: &[bool]) -> Self {
        self.optional_parameters = optional.to_vec();
        self.required_arity = optional
            .iter()
            .rposition(|is_optional| !is_optional)
            .map_or(0, |position| position + 1);
        self
    }

    #[cfg(feature = "construct")]
    pub(crate) fn with_clocks(
        mut self,
        clock_parameters: Vec<(usize, String)>,
        clock_result: bool,
    ) -> Self {
        self.clock_parameters = clock_parameters;
        self.clock_result = clock_result;
        self
    }

    /// The number of leading arguments every call must supply.
    pub fn required_arity(&self) -> usize {
        self.required_arity
    }

    /// Whether the data parameter at `index` may be omitted or explicitly absent.
    pub fn parameter_is_optional(&self, index: usize) -> bool {
        self.optional_parameters
            .get(index)
            .copied()
            .unwrap_or(false)
    }

    /// The clock parameters, by position among every declared parameter and name.
    pub fn clock_parameters(&self) -> &[(usize, String)] {
        &self.clock_parameters
    }

    /// Whether the operation's result is a clock.
    pub fn clock_result(&self) -> bool {
        self.clock_result
    }

    /// The declared name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The declared data parameters, in declaration order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// The declared result type, or `None` when the operation has no result.
    pub fn result(&self) -> Option<&ValueType> {
        self.result.as_ref()
    }

    /// The declared effect frame.
    pub fn effect(&self) -> &OperationEffect {
        &self.effect
    }
}

/// An operation named by a checked state clause or protocol attempt.
#[derive(Debug, Eq, PartialEq)]
pub struct ClauseOperation {
    declaring: EffectiveId,
    declaration: OperationDeclaration,
}

impl ClauseOperation {
    #[cfg(feature = "construct")]
    pub(crate) fn new(declaring: EffectiveId, declaration: OperationDeclaration) -> Self {
        Self {
            declaring,
            declaration,
        }
    }

    /// The object type that declares the operation.
    pub fn declaring(&self) -> &EffectiveId {
        &self.declaring
    }

    /// The operation declaration.
    pub fn declaration(&self) -> &OperationDeclaration {
        &self.declaration
    }

    /// Copy this operation and its declaration under the caller's bounds and
    /// storage budget. The containers and strings are held under one lease
    /// reserved before they grow; each nested type keeps its own lease for as
    /// long as the copy lives. Cancellation is polled before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-10")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        let mut held = Held::new(bounds, storage)?;
        Ok(Self {
            declaring: self.declaring.clone(),
            declaration: self.declaration.copy_in(&mut held)?,
        })
    }

    /// Copy this operation and its declaration under the caller's bounds and
    /// storage budget. The containers and strings are held under one lease
    /// reserved before they grow; each nested type keeps its own lease for as
    /// long as the copy lives. Cancellation is polled before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-10")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        let mut held = Held::new(bounds, storage)?;
        Ok(Self {
            declaring: self.declaring.clone(),
            declaration: self.declaration.copy_in(&mut held)?,
        })
    }
}

/// A checked package selection of an object type's operation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationSelection {
    object: DeclarationKey,
    operation: Identifier,
}

impl OperationSelection {
    #[cfg(feature = "construct")]
    pub(crate) fn new(object: DeclarationKey, operation: Identifier) -> Self {
        Self { object, operation }
    }

    /// The object type's declaration key.
    pub fn object(&self) -> &DeclarationKey {
        &self.object
    }

    /// The operation's identifier.
    pub fn operation(&self) -> &Identifier {
        &self.operation
    }
}

/// The identity of an operation: its declaring object type and name.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct OperationKey {
    /// The object type that declares the operation.
    pub declaring: DeclarationKey,
    /// The operation's identifier.
    pub operation: Identifier,
}

/// The operation frame emitted for a named checked operation.
#[derive(Eq, PartialEq)]
pub struct CheckedOperationFrame {
    operation: ClauseOperation,
    anchor: NodeKey,
    frame: NodeKey,
    frame_origin: Origin,
}

impl DebugWith for CheckedOperationFrame {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            operation,
            anchor,
            frame,
            frame_origin,
        } = self;
        f.debug_struct("CheckedOperationFrame")
            .field("operation", operation)
            .field("anchor", &NodeKeyDebug(anchor, table))
            .field("frame", &NodeKeyDebug(frame, table))
            .field("frame_origin", frame_origin)
            .finish()
    }
}

impl fmt::Debug for CheckedOperationFrame {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedOperationFrame {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        operation: ClauseOperation,
        anchor: NodeKey,
        frame: NodeKey,
        frame_origin: Origin,
    ) -> Self {
        Self {
            operation,
            anchor,
            frame,
            frame_origin,
        }
    }

    /// The resolved operation.
    pub fn operation(&self) -> &ClauseOperation {
        &self.operation
    }

    /// The operation's `state`/`operation_anchor` node identity.
    pub fn anchor(&self) -> NodeKey {
        self.anchor.clone()
    }

    /// The operation's `state`/`frame` node identity.
    pub fn frame(&self) -> NodeKey {
        self.frame.clone()
    }

    /// The `Origin` of the frame node's own generated occurrence.
    pub fn frame_origin(&self) -> &Origin {
        &self.frame_origin
    }
}

/// Where an operation name resolves in an admitted object's effective view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OperationLookup<'a> {
    /// The operation and the object type that declares it.
    Declared {
        /// The declaring object type.
        declaring: EffectiveId,
        /// The operation.
        operation: &'a OperationDeclaration,
    },
    /// No type in the view declares this operation name.
    Missing,
    /// Several declarations, none more derived than every other declaration.
    Ambiguous(Vec<EffectiveId>),
}

/// Each object type's own declared operations, keyed by its effective identity.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct OperationTable(BTreeMap<EffectiveId, Vec<OperationDeclaration>>);

impl OperationTable {
    #[cfg(feature = "construct")]
    pub(crate) fn new() -> Self {
        Self(BTreeMap::new())
    }

    #[cfg(feature = "construct")]
    pub(crate) fn declare(&mut self, owner: EffectiveId, operations: Vec<OperationDeclaration>) {
        self.0.insert(owner, operations);
    }

    /// Copy this table, every declaration and its effect frame, under the
    /// caller's bounds and storage budget. The copied bytes are held under one
    /// lease, so the live total is their sum; cancellation is polled before each
    /// growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-8")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        type Entry = (EffectiveId, Vec<OperationDeclaration>);
        let mut held = Held::new(bounds, storage)?;
        let mut entries: Vec<Entry> = held.vector(self.0.len())?;
        for (owner, operations) in &self.0 {
            let mut copied = held.vector(operations.len())?;
            for operation in operations {
                let operation = operation.copy_in(&mut held)?;
                copied.push(operation);
            }
            entries.push((owner.clone(), copied));
        }
        // The map allocates infallibly, so its nodes are reserved before they
        // are made. A non-root node holds at least 5 of the 11 entries a node
        // takes (B = 6), so `entries` need at most ceil(entries / 5) + 1
        // nodes; each is charged at the size of a full internal node: 11
        // key-value slots, 12 child pointers and a 16-byte header.
        let node = 11 * core::mem::size_of::<Entry>() + 12 * core::mem::size_of::<usize>() + 16;
        let nodes = entries.len().div_ceil(5) + 1;
        held.grow(
            nodes
                .checked_mul(node)
                .ok_or(Stop::Physical(PhysicalStop::Capacity {
                    requested: Needed::Unrepresentable,
                }))?,
        )?;
        Ok(Self(entries.into_iter().collect()))
    }

    /// The object's own declared operations, in declaration order.
    pub fn declared_by(&self, owner: EffectiveId) -> &[OperationDeclaration] {
        self.0.get(&owner).map_or(&[], Vec::as_slice)
    }

    /// Every unambiguous operation of the object's effective view, by name order.
    pub fn effective(
        &self,
        types: &TypeEnvironment,
        object_type: EffectiveId,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Vec<(EffectiveId, &OperationDeclaration)>, Stop> {
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (declaring, operations) in &self.0 {
            if types.conforms(&object_type, declaring, bounds, storage)? {
                names.extend(operations.iter().map(OperationDeclaration::name));
            }
        }
        let mut out = Vec::new();
        for name in names {
            if let OperationLookup::Declared {
                declaring,
                operation,
            } = self.resolve(types, object_type.clone(), name, bounds, storage)?
            {
                out.push((declaring, operation));
            }
        }
        Ok(out)
    }

    /// Resolve `name` in the object's effective view, preserving declaration identity.
    pub fn resolve(
        &self,
        types: &TypeEnvironment,
        object_type: EffectiveId,
        name: &str,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<OperationLookup<'_>, Stop> {
        let mut candidates: Vec<(EffectiveId, &OperationDeclaration)> = Vec::new();
        for (declaring, operations) in &self.0 {
            if types.object_type((*declaring).clone()).is_some()
                && types.conforms(&object_type, declaring, bounds, storage)?
            {
                candidates.extend(
                    operations
                        .iter()
                        .filter(|operation| operation.name() == name)
                        .map(|operation| (declaring.clone(), operation)),
                );
            }
        }
        let mut nearest: Vec<(EffectiveId, &OperationDeclaration)> = Vec::new();
        for (declaring, operation) in &candidates {
            let mut shadowed = false;
            for (other, _) in &candidates {
                if other != declaring && types.conforms(other, declaring, bounds, storage)? {
                    shadowed = true;
                    break;
                }
            }
            if !shadowed {
                nearest.push((declaring.clone(), *operation));
            }
        }
        Ok(match nearest.as_slice() {
            [] => OperationLookup::Missing,
            [(declaring, operation)] => OperationLookup::Declared {
                declaring: declaring.clone(),
                operation,
            },
            many => OperationLookup::Ambiguous(
                many.iter()
                    .map(|(declaring, _)| declaring.clone())
                    .collect(),
            ),
        })
    }
}

impl OperationDeclaration {
    /// Copy this declaration under the caller's bounds and storage budget. The
    /// containers and strings are held under one lease reserved before they
    /// grow, so the live total of those is their sum; each nested type keeps
    /// its own lease for as long as the copy lives. Cancellation is polled
    /// before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-10")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        self.copy_in(&mut Held::new(bounds, storage)?)
    }

    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        let mut parameters = held.vector(self.parameters.len())?;
        for (name, ty) in &self.parameters {
            let entry = (held.text(name)?, held.value_type(ty)?);
            parameters.push(entry);
        }
        let mut optional_parameters = held.vector(self.optional_parameters.len())?;
        optional_parameters.extend_from_slice(&self.optional_parameters);
        let mut clock_parameters = held.vector(self.clock_parameters.len())?;
        for (position, name) in &self.clock_parameters {
            let entry = (*position, held.text(name)?);
            clock_parameters.push(entry);
        }
        Ok(Self {
            name: held.text(&self.name)?,
            parameters,
            optional_parameters,
            required_arity: self.required_arity,
            result: self
                .result
                .as_ref()
                .map(|ty| held.value_type(ty))
                .transpose()?,
            effect: self.effect.copy_in(held)?,
            clock_parameters,
            clock_result: self.clock_result,
        })
    }
}

impl OperationEffect {
    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        Ok(Self {
            modifies: copy_keys(&self.modifies, held)?,
            creates: copy_keys(&self.creates, held)?,
            deletes: copy_keys(&self.deletes, held)?,
            receiver_modifies: copy_keys(&self.receiver_modifies, held)?,
            deletes_receiver: self.deletes_receiver,
            deletes_arguments: held.texts(&self.deletes_arguments)?,
        })
    }
}

fn copy_keys(keys: &[DeclarationKey], held: &mut Held<'_>) -> Result<Vec<DeclarationKey>, Stop> {
    let mut copy = held.vector(keys.len())?;
    for key in keys {
        let key = DeclarationKey {
            package: held.text(&key.package)?,
            node: held.text(&key.node)?,
        };
        copy.push(key);
    }
    Ok(copy)
}
