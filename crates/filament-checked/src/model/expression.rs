// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-free checked expression projections read by evaluators (FR-400).

use super::function::FormedUnits;
use crate::node::CheckedBody;
use alloc::string::String;
use alloc::vec::Vec;
use filament_exact::ValueType;
use ix_trace_rs::implements;

/// One checked expression and its evaluation bindings.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedExpression {
    parameters: Vec<(String, ValueType)>,
    body: CheckedBody,
    slots: usize,
    formed_units: FormedUnits,
}
impl CheckedExpression {
    #[cfg(feature = "construct")]
    pub(crate) fn new(
        parameters: Vec<(String, ValueType)>,
        body: CheckedBody,
        slots: usize,
        formed_units: FormedUnits,
    ) -> Self {
        Self {
            parameters,
            body,
            slots,
            formed_units,
        }
    }
    /// Parameters in evaluation-slot order.
    pub fn parameters(&self) -> &[(String, ValueType)] {
        &self.parameters
    }
    /// Checked expression body.
    pub fn body(&self) -> &CheckedBody {
        &self.body
    }
    /// Number of evaluation slots.
    pub const fn slots(&self) -> usize {
        self.slots
    }
    /// Compound units formed while checking this expression.
    #[implements("FR-400-AC-31")]
    pub fn formed_units(&self) -> &FormedUnits {
        &self.formed_units
    }
}
