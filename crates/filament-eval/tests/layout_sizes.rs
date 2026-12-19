// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): the size of an `Evaluation` stays small enough to return
//! by value through every transition.

use filament_eval::Evaluation;
use ix_trace_rs::trace;

/// An upper bound only: the stop record is boxed, so growth of the record does
/// not grow every evaluation.
#[trace("TC-009", "FR-020-AC-7")]
#[test]
fn an_evaluation_stays_within_its_size_bound() {
    assert!(core::mem::size_of::<Evaluation>() <= 256);
}
