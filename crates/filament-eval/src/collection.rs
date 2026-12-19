// SPDX-License-Identifier: AGPL-3.0-or-later
//! One-occurrence removal over canonical checked collections (FR-003).

use alloc::vec::Vec;
use core::cmp::Ordering;
use filament_semantic_value::incomplete::UnavailableObservation;
use ix_trace_rs::implements;

use filament_exact::{
    accounting_v2::{Cursor, EventDescriptor},
    compare_keys, form_grouped_v2, member_equal_v2, CardinalityBound, CollectionKind,
    CollectionType, CollectionV2Error, CollectionValue, EmptyCardinalityBound, IllTyped,
    IllTypedCause, Location, Outcome, Value,
};
use filament_semantic_value::declaration::{EnvironmentFailure, TypeEnvironment};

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
    /// The shared cursor stopped during membership or collection formation.
    #[error("collection accounting stopped: {0:?}")]
    Cursor(CollectionV2Error),
}

/// One-occurrence removal, preserving the unavailable occurrence's index.
/// The source evaluator can append this index to its runtime value path before
/// carrying the same cause in `crate::FamilyResult::Incomplete`.
#[derive(Debug)]
pub enum RemovalOutcome {
    /// A canonical semantic outcome from collection formation.
    Kernel(Outcome<Value>),
    /// A required sequence valuation was unavailable before a match.
    Incomplete(UnavailableObservation),
}

#[implements("FR-003-AC-4")]
fn result_type(
    source: &CollectionType,
    shrink_maximum: bool,
) -> Result<CollectionType, EmptyCardinalityBound> {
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
        .transpose()?;
    Ok(CollectionType::new(
        source.kind(),
        source.element().clone(),
        bound,
    ))
}

/// Drop the first occurrence of a sequence or ordered set.
///
/// The source already admits its members. Canonical formation charges the
/// survivors without re-evaluating or re-admitting them. Other kinds refuse
/// before any charge, and an empty eligible collection stays empty.
#[implements(
    "FR-003-AC-2",
    "FR-003-AC-4",
    "FR-003-AC-6",
    "FR-003-AC-7",
    "FR-003-AC-9",
    "FR-003-AC-10"
)]
pub fn drop_first(
    source: &CollectionValue,
    cursor: &mut Cursor<'_>,
    location: &Location,
    pending_for: impl FnMut(u64) -> EventDescriptor,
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
    let target = result_type(source.collection_type(), true)?;
    form_grouped_v2(
        &target,
        source.elements().iter().skip(1).cloned().collect(),
        cursor,
        location,
        pending_for,
    )
    .map_err(CollectionFailure::Cursor)
}

/// Remove one matching occurrence, retaining the canonical kind and order.
///
/// Admission uses the canonical schema environment, including conformance.
/// Membership charges follow `contains`: a bag visits each distinct member
/// once and the scan stops at the first match. Only then is the result formed.
/// Kernel refusal, undefined and incomplete outcomes pass through unchanged.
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
    "FR-003-AC-10"
)]
pub fn remove_one(
    source: &CollectionValue,
    probe: &Value,
    environment: &TypeEnvironment,
    cursor: &mut Cursor<'_>,
    location: &Location,
    mut pending_for: impl FnMut(u64) -> EventDescriptor,
) -> Result<RemovalOutcome, CollectionFailure> {
    if !environment
        .admits(source.collection_type().element(), probe)
        .map_err(CollectionFailure::Environment)?
    {
        return Err(IllTyped {
            cause: IllTypedCause::TypeMismatch,
        }
        .into());
    }
    let target = result_type(source.collection_type(), false)?;
    let mut removed = None;
    let mut previous = None;
    for (index, member) in source.elements().iter().enumerate() {
        if matches!(member, Value::UnavailableSequenceOccurrence) {
            return Ok(RemovalOutcome::Incomplete(UnavailableObservation::new(
                index,
            )));
        }
        let repeated = source.collection_type().kind() == CollectionKind::Bag
            && previous
                .is_some_and(|previous| compare_keys(previous, member) == Some(Ordering::Equal));
        previous = Some(member);
        if repeated {
            continue;
        }
        match member_equal_v2(probe, member, cursor, &mut pending_for)
            .map_err(CollectionV2Error::from)
            .map_err(CollectionFailure::Cursor)?
        {
            true => {
                removed = Some(index);
                break;
            }
            false => {}
        }
    }
    let survivors: Vec<_> = source
        .elements()
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != removed)
        .map(|(_, value)| value.clone())
        .collect();
    match form_grouped_v2(&target, survivors, cursor, location, pending_for) {
        Ok(outcome) => Ok(RemovalOutcome::Kernel(outcome)),
        Err(error) => Err(CollectionFailure::Cursor(error)),
    }
}
