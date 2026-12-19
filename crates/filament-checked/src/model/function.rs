// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free function views read by checked evaluators (FR-400).

use crate::held::Held;
use crate::node::{CheckedBody, CheckedNode};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use filament_exact::{Bounds, NodeKey, Stop, StorageBudget, ValueType};
use filament_semantic_value::node_table::{standalone, DebugTable, DebugWith, NodeKeyDebug, With};
use filament_semantic_value::quantity::IdentifiedUnit;
use ix_trace_rs::implements;

/// Compound units admitted while checking a function body.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct FormedUnits(Vec<IdentifiedUnit>);

impl FormedUnits {
    #[cfg(feature = "construct")]
    pub(crate) fn new(units: Vec<IdentifiedUnit>) -> Self {
        Self(units)
    }

    /// Copy these units under the caller's bounds and storage budget, the
    /// vector held under one lease while each unit is copied.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-400-AC-5")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        let mut held = Held::new(bounds, storage)?;
        let mut units = held.vector(self.0.len())?;
        for unit in &self.0 {
            held.poll()?;
            units.push(unit.checked_copy(bounds, storage)?);
        }
        Ok(Self(units))
    }

    /// Units in checker-supplied order.
    pub fn units(&self) -> &[IdentifiedUnit] {
        &self.0
    }
}

/// One checked function declaration shared by index and name lookup.
pub struct CheckedFunction {
    identity: NodeKey,
    name: String,
    parameters: Vec<(String, ValueType)>,
    result: ValueType,
    body: CheckedBody,
    slots: usize,
    formed_units: FormedUnits,
    callable_by_name: bool,
    importable: bool,
}

impl DebugWith for CheckedFunction {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        let Self {
            identity,
            name,
            parameters,
            result,
            body,
            slots,
            formed_units,
            callable_by_name,
            importable,
        } = self;
        f.debug_struct("CheckedFunction")
            .field("identity", &NodeKeyDebug(identity, table))
            .field("name", name)
            .field("parameters", parameters)
            .field("result", result)
            .field("body", body)
            .field("slots", slots)
            .field("formed_units", formed_units)
            .field("callable_by_name", callable_by_name)
            .field("importable", importable)
            .finish()
    }
}

impl fmt::Debug for CheckedFunction {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedFunction {
    #[cfg(feature = "construct")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        identity: NodeKey,
        name: String,
        parameters: Vec<(String, ValueType)>,
        result: ValueType,
        body: CheckedBody,
        slots: usize,
        formed_units: FormedUnits,
        callable_by_name: bool,
        importable: bool,
    ) -> Self {
        Self {
            identity,
            name,
            parameters,
            result,
            body,
            slots,
            formed_units,
            callable_by_name,
            importable,
        }
    }

    /// Function's stable checked identity.
    pub fn identity(&self) -> &NodeKey {
        &self.identity
    }

    /// Declared function name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Parameters in argument order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }

    /// Declared result type.
    pub fn result(&self) -> &ValueType {
        &self.result
    }

    /// Checked function body.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }

    /// Evaluation slot count.
    pub const fn slots(&self) -> usize {
        self.slots
    }

    /// Units formed by this function's checked body.
    pub fn formed_units(&self) -> &FormedUnits {
        &self.formed_units
    }

    /// Whether a plain named call can resolve this function.
    pub const fn callable_by_name(&self) -> bool {
        self.callable_by_name
    }

    /// Whether its signature can be called from an imported package.
    pub const fn importable(&self) -> bool {
        self.importable
    }
}

/// Evaluation-visible state of one checked function body.
#[derive(Clone, Copy, Debug)]
pub struct FunctionState<'a> {
    name: &'a str,
    parameters: &'a [(String, ValueType)],
    body: CheckedNode<'a>,
    slots: usize,
    formed_units: &'a FormedUnits,
}

impl<'a> FunctionState<'a> {
    fn new(function: &'a CheckedFunction) -> Self {
        Self {
            name: function.name(),
            parameters: function.parameters(),
            body: function.body().root(),
            slots: function.slots(),
            formed_units: function.formed_units(),
        }
    }

    /// Function name.
    pub const fn name(self) -> &'a str {
        self.name
    }

    /// Parameters in argument order.
    pub const fn parameters(self) -> &'a [(String, ValueType)] {
        self.parameters
    }

    /// Checked body root.
    pub const fn body(self) -> CheckedNode<'a> {
        self.body
    }

    /// Evaluation slot count.
    pub const fn slots(self) -> usize {
        self.slots
    }

    /// Units formed by the function body.
    pub const fn formed_units(self) -> &'a FormedUnits {
        self.formed_units
    }
}

/// Named-call identity and signature for an admitted callable function.
#[derive(Clone, Copy, Debug)]
pub struct CallableFunction<'a> {
    identity: &'a NodeKey,
    parameters: &'a [(String, ValueType)],
    result: &'a ValueType,
    importable: bool,
}

impl<'a> CallableFunction<'a> {
    fn new(function: &'a CheckedFunction) -> Self {
        Self {
            identity: function.identity(),
            parameters: function.parameters(),
            result: function.result(),
            importable: function.importable(),
        }
    }

    /// Minted function identity.
    pub const fn identity(self) -> &'a NodeKey {
        self.identity
    }

    /// Parameters in argument order.
    pub const fn parameters(self) -> &'a [(String, ValueType)] {
        self.parameters
    }

    /// Declared result type.
    pub const fn result(self) -> &'a ValueType {
        self.result
    }

    /// Whether an importing package may call this signature.
    pub const fn is_importable(self) -> bool {
        self.importable
    }
}

/// Ordered checked function collection with evaluator lookup projections.
#[derive(Default)]
pub struct CheckedFunctions(Vec<CheckedFunction>);

impl DebugWith for CheckedFunctions {
    #[implements("FR-400-AC-61")]
    fn fmt_with(&self, f: &mut fmt::Formatter<'_>, table: &DebugTable) -> fmt::Result {
        f.debug_tuple("CheckedFunctions")
            .field(&With(&self.0, table))
            .finish()
    }
}

impl fmt::Debug for CheckedFunctions {
    #[implements("FR-400-AC-61")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        standalone(f, self)
    }
}

impl CheckedFunctions {
    #[cfg(feature = "construct")]
    pub(crate) fn new(functions: Vec<CheckedFunction>) -> Self {
        Self(functions)
    }

    /// Functions in the index order used by checked call nodes.
    pub fn functions(&self) -> &[CheckedFunction] {
        &self.0
    }

    /// Evaluation-visible state for a function index.
    pub fn function_state(&self, index: usize) -> Option<FunctionState<'_>> {
        self.0.get(index).map(FunctionState::new)
    }

    /// Function identity at its checked index.
    pub fn function_identity_at(&self, index: usize) -> Option<&NodeKey> {
        self.0.get(index).map(CheckedFunction::identity)
    }

    /// State for a function with the selected identity.
    pub fn function_by_identity(&self, identity: &NodeKey) -> Option<FunctionState<'_>> {
        self.0
            .iter()
            .find(|function| function.identity() == identity)
            .map(FunctionState::new)
    }

    /// Identity of the first function with this declared name.
    pub fn function_identity(&self, name: &str) -> Option<&NodeKey> {
        self.0
            .iter()
            .find(|function| function.name() == name)
            .map(CheckedFunction::identity)
    }

    /// Named-call signature, excluding functions unavailable to plain calls.
    pub fn callable(&self, name: &str) -> Option<CallableFunction<'_>> {
        self.0
            .iter()
            .find(|function| function.name() == name && function.callable_by_name())
            .map(CallableFunction::new)
    }

    /// Callable signature selected by its stable identity.
    pub fn callable_by_identity(&self, identity: &NodeKey) -> Option<CallableFunction<'_>> {
        self.0
            .iter()
            .find(|function| function.identity() == identity && function.callable_by_name())
            .map(CallableFunction::new)
    }
}
