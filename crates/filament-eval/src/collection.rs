// SPDX-License-Identifier: AGPL-3.0-or-later
//! One-occurrence removal over canonical checked collections (FR-003).

use alloc::vec::Vec;
use core::cmp::Ordering;
use filament_semantic_value::incomplete::UnavailableObservation;
use ix_trace_rs::implements;

use filament_exact::{
    compare_keys, form_grouped, member_equal, Bounds, CardinalityBound, CollectionKind,
    CollectionType, CollectionValue, EmptyCardinalityBound, IllTyped, IllTypedCause, Outcome, Stop,
    StorageBudget, Value,
};
use filament_semantic_value::declaration::{EnvironmentError, EnvironmentFailure, TypeEnvironment};

use crate::exec::Exec;

/// A failure before the collection kernel produces an evaluation outcome.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum CollectionFailure {
    /// The canonical static-type refusal, before any operation charge.
    #[error(transparent)]
    IllTyped(#[from] IllTyped),
    /// The caller's canonical schema authority could not decide admission.
    #[error("collection element admission: {0:?}")]
    Environment(EnvironmentFailure),
    /// The derived collection bound could not be constructed.
    #[error(transparent)]
    Bound(#[from] EmptyCardinalityBound),
}

/// One-occurrence removal, preserving the unavailable occurrence's index.
/// The source evaluator can append this index to its runtime value path before
/// carrying the same cause in `crate::FamilyResult::Incomplete`.
#[derive(Debug)]
pub enum RemovalOutcome {
    /// A canonical kernel outcome, including its original stop.
    Kernel(Outcome<Value>),
    /// A required sequence valuation was unavailable before a match.
    Incomplete(UnavailableObservation),
}

/// Why a removal result type could not be formed.
enum ResultTypeFailure {
    Bound(EmptyCardinalityBound),
    Stopped(Stop),
}

#[implements("FR-003-AC-4")]
fn result_type(
    source: &CollectionType,
    shrink_maximum: bool,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<CollectionType, ResultTypeFailure> {
    let bound = source
        .bound()
        .map(|bound| {
            CardinalityBound::new(
                bound.minimum().saturating_sub(1),
                if shrink_maximum {
                    bound.maximum().saturating_sub(1)
                } else {
                    bound.maximum()
                },
            )
        })
        .transpose()
        .map_err(ResultTypeFailure::Bound)?;
    let element = source
        .element()
        .checked_copy(bounds, storage)
        .map_err(ResultTypeFailure::Stopped)?;
    Ok(CollectionType::new(source.kind(), element, bound))
}

fn copy_all<'v>(
    values: impl Iterator<Item = &'v Value>,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<Vec<Value>, Stop> {
    values
        .map(|value| value.checked_copy(bounds, storage))
        .collect()
}

/// Drop the first occurrence under the execution's original bounds and builder.
#[implements("FR-003-AC-11")]
pub fn drop_first(
    source: &CollectionValue,
    exec: &Exec<'_>,
) -> Result<Outcome<Value>, CollectionFailure> {
    drop_first_with_bounds(source, exec.bounds(), exec.builder())
}

/// Drop the first occurrence of a sequence or ordered set.
///
/// The source already admits its members. Canonical formation admits the
/// survivors without re-evaluating or re-admitting them. Other kinds refuse
/// before any kernel operation, and an empty eligible collection stays empty.
#[implements(
    "FR-003-AC-2",
    "FR-003-AC-4",
    "FR-003-AC-6",
    "FR-003-AC-7",
    "FR-003-AC-9",
    "FR-003-AC-10",
    "FR-003-AC-11"
)]
pub fn drop_first_with_bounds(
    source: &CollectionValue,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<Outcome<Value>, CollectionFailure> {
    match source.collection_type().kind() {
        CollectionKind::Sequence | CollectionKind::OrderedSet => {}
        CollectionKind::Set | CollectionKind::Bag => {
            return Err(IllTyped {
                cause: IllTypedCause::OperatorIneligible,
            }
            .into());
        }
    }
    let target = match result_type(source.collection_type(), true, bounds, storage) {
        Ok(target) => target,
        Err(ResultTypeFailure::Bound(bound)) => return Err(bound.into()),
        Err(ResultTypeFailure::Stopped(stop)) => return Ok(Outcome::Stopped(stop)),
    };
    let survivors = match copy_all(source.elements().iter().skip(1), bounds, storage) {
        Ok(survivors) => survivors,
        Err(stop) => return Ok(Outcome::Stopped(stop)),
    };
    Ok(form_grouped(&target, survivors, bounds, storage))
}

/// Remove one matching occurrence under the execution's original bounds and builder.
#[implements("FR-003-AC-11")]
pub fn remove_one(
    source: &CollectionValue,
    probe: &Value,
    environment: &TypeEnvironment,
    exec: &Exec<'_>,
) -> Result<RemovalOutcome, CollectionFailure> {
    remove_one_with_bounds(source, probe, environment, exec.bounds(), exec.builder())
}

/// Remove one matching occurrence, retaining the canonical kind and order.
///
/// Admission uses the canonical schema environment, including conformance.
/// Membership follows `contains`: a bag visits each distinct member
/// once and the scan stops at the first match. Only then is the result formed.
/// A kernel stop passes through unchanged.
/// An unavailable occurrence stops the scan with its concrete semantic cause
/// and index; no membership comparison or result formation reads that marker.
#[implements(
    "FR-003-AC-3",
    "FR-003-AC-4",
    "FR-003-AC-5",
    "FR-003-AC-6",
    "FR-003-AC-7",
    "FR-003-AC-8",
    "FR-003-AC-9",
    "FR-003-AC-10",
    "FR-003-AC-11"
)]
pub fn remove_one_with_bounds(
    source: &CollectionValue,
    probe: &Value,
    environment: &TypeEnvironment,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<RemovalOutcome, CollectionFailure> {
    let admitted =
        match environment.admits(source.collection_type().element(), probe, bounds, storage) {
            Ok(admitted) => admitted,
            Err(EnvironmentError::Failure(failure)) => {
                return Err(CollectionFailure::Environment(failure));
            }
            Err(EnvironmentError::Stopped(stop)) => {
                return Ok(RemovalOutcome::Kernel(Outcome::Stopped(stop)));
            }
        };
    if !admitted {
        return Err(IllTyped {
            cause: IllTypedCause::TypeMismatch,
        }
        .into());
    }
    remove_one_admitted(source, probe, bounds, storage)
}

/// Remove one occurrence after the caller has checked the probe against the
/// original source element type. Keeps the same scan, bound and typed outcomes
/// as [`remove_one_with_bounds`] without repeating admission.
///
/// # Errors
///
/// Returns [`CollectionFailure::Bound`] if the checked result bound cannot
/// be formed. Kernel stops and incomplete observations remain outcomes.
#[implements(
    "FR-003-AC-4",
    "FR-003-AC-5",
    "FR-003-AC-6",
    "FR-003-AC-7",
    "FR-003-AC-8",
    "FR-003-AC-9",
    "FR-003-AC-10",
    "FR-003-AC-12"
)]
pub fn remove_one_admitted(
    source: &CollectionValue,
    probe: &Value,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<RemovalOutcome, CollectionFailure> {
    let target = match result_type(source.collection_type(), false, bounds, storage) {
        Ok(target) => target,
        Err(ResultTypeFailure::Bound(bound)) => return Err(bound.into()),
        Err(ResultTypeFailure::Stopped(stop)) => {
            return Ok(RemovalOutcome::Kernel(Outcome::Stopped(stop)));
        }
    };
    let mut removed = None;
    let mut previous = None;
    for (index, member) in source.elements().iter().enumerate() {
        if matches!(member, Value::UnavailableSequenceOccurrence) {
            return Ok(RemovalOutcome::Incomplete(UnavailableObservation::new(
                index,
            )));
        }
        let mut repeated = false;
        if let (CollectionKind::Bag, Some(previous)) = (source.collection_type().kind(), previous) {
            match compare_keys(previous, member, bounds, storage) {
                Ok(order) => repeated = order == Some(Ordering::Equal),
                Err(stop) => return Ok(RemovalOutcome::Kernel(Outcome::Stopped(stop))),
            }
        }
        previous = Some(member);
        if repeated {
            continue;
        }
        match member_equal(probe, member, bounds, storage) {
            Outcome::Completed(true) => {
                removed = Some(index);
                break;
            }
            Outcome::Completed(false) => {}
            Outcome::Stopped(stop) => return Ok(RemovalOutcome::Kernel(Outcome::Stopped(stop))),
        }
    }
    let survivors = match copy_all(
        source
            .elements()
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != removed)
            .map(|(_, value)| value),
        bounds,
        storage,
    ) {
        Ok(survivors) => survivors,
        Err(stop) => return Ok(RemovalOutcome::Kernel(Outcome::Stopped(stop))),
    };
    Ok(RemovalOutcome::Kernel(form_grouped(
        &target, survivors, bounds, storage,
    )))
}
