// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checked input of the second entry kind (FR-403, FR-406).

use alloc::sync::Arc;

use filament_checked::model::expression::CheckedExpression;

use super::clause::ClauseRequest;

/// What a `Begin` over a checked expression evaluates.
///
/// A `Value`-family entry evaluates a checked expression with its parameter
/// values; the clause entry (FR-406) evaluates a clause request. Both enter
/// through `Registry::begin_expression`, so the clause entry needs no change to
/// the scheduler or the registry.
#[derive(Clone, Debug)]
pub enum InterpInput {
    /// A checked expression and its parameters (FR-403).
    Checked(Arc<CheckedExpression>),
    /// A clause entry request (FR-406).
    Clause(Arc<ClauseRequest>),
}
