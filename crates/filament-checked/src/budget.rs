// SPDX-License-Identifier: AGPL-3.0-or-later
//! The caller-funded work a checked graph lookup admits before it runs
//! (FR-226).

use filament_exact::NodeKey;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::implements;

/// The allowance a checked graph lookup charges. The caller owns the grant
/// and its counters; a lookup stops at the first refusal.
pub trait GraphBudget {
    /// The caller's refusal, returned unchanged.
    type Error;

    /// Admit `units` of lookup work.
    ///
    /// # Errors
    ///
    /// The caller's refusal, before the work is done.
    fn work(&mut self, units: u64) -> Result<(), Self::Error>;

    /// Admit `count` comparisons of the node keys `left` and `right`. The
    /// keys are passed so the caller can charge by their structure.
    ///
    /// # Errors
    ///
    /// The caller's refusal, before the keys are compared.
    fn compare(&mut self, left: &NodeKey, right: &NodeKey, count: u64) -> Result<(), Self::Error>;
}

/// Admit the work of comparing two locations, then compare them. Each side is
/// charged one unit, one per byte of its owner's name and one per path step,
/// which bounds [`ExpressionLocation`]'s own equality.
///
/// # Errors
///
/// The caller's first refusal, before the next unit of work.
#[implements("FR-155-AC-5", "FR-226-AC-13")]
pub fn location_equal_with_work<E>(
    left: &ExpressionLocation,
    right: &ExpressionLocation,
    work: &mut impl FnMut(u64) -> Result<(), E>,
) -> Result<bool, E> {
    for location in [left, right] {
        work(1)?;
        let text = match &location.origin {
            ExpressionOwner::Body { function, .. } | ExpressionOwner::Measure { function, .. } => {
                Some(function.as_str())
            }
            ExpressionOwner::TypeDeclaration { name } => Some(name.as_str()),
            ExpressionOwner::StateClause { clause, .. } => Some(clause.as_str()),
            ExpressionOwner::ModelOperationClause { operation, .. } => Some(operation.as_str()),
            ExpressionOwner::Expression | ExpressionOwner::ProtocolAttempt { .. } => None,
        };
        if let Some(text) = text {
            // One admission per byte: no narrowing cast and no invented
            // overflow refusal.
            for _ in 0..text.len() {
                work(1)?;
            }
        }
        for _ in 0..location.depth() {
            work(1)?;
        }
    }
    Ok(left == right)
}

/// Admit one equality lookup of `location` against a location not yet known.
/// Equality reads at most this location's owner name and path, so visiting
/// them twice bounds the comparison with any candidate.
///
/// # Errors
///
/// The caller's first refusal, before the next unit of work.
#[implements("FR-226-AC-13")]
pub fn admit_location_match_with_work<E>(
    location: &ExpressionLocation,
    work: &mut impl FnMut(u64) -> Result<(), E>,
) -> Result<(), E> {
    location_equal_with_work(location, location, work).map(|_| ())
}
