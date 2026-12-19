// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause environment contract and the trail event contract (FR-406).
//!
//! Both are traits `filament-eval` defines and names no FSL type in: every
//! answer and every payload is a C, SV or K value.

use alloc::vec::Vec;
use core::fmt::Debug;

use filament_checked::key::DeclarationKey;
use filament_checked::model::observation::Observation;
use filament_exact::accounting_v2::Cursor;
use filament_exact::{ObjectReference, PopulationId, Value};

use crate::interp::env::{ObservedRead, QueryAnswer, ValueEnvironment};

/// The side of the clause environment a read is answered from: the body's own
/// observation or the optional pre observation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Side {
    /// The body's own observation.
    Own,
    /// The pre observation.
    Pre,
}

impl Side {
    /// The side a read-map observation selects: `Pre` reads the pre side,
    /// `Current` and `Post` read the body's own.
    #[must_use]
    pub const fn of(observation: Observation) -> Self {
        match observation {
            Observation::Pre => Self::Pre,
            Observation::Current | Observation::Post => Self::Own,
        }
    }
}

/// What a side's observation lists for one population (contract item C3).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PopulationRead {
    /// The observation lists no row for the population.
    NotListed,
    /// The observation lists the population.
    Listed {
        /// Whether the row is marked `complete`.
        complete: bool,
        /// The members in ascending reference-key order.
        members: Vec<ObjectReference>,
    },
}

/// The reads a clause makes beyond FR-403's nine, which the session's
/// environment answers for the `own` side (FR-406, "The clause environment
/// contract").
///
/// Reads take `&self`: an implementation that records read reports keeps that
/// state itself. The contract exposes no way to change the environment.
pub trait ClauseEnvironment: Debug + Send + Sync {
    /// C1: whether a pre side exists.
    fn has_pre(&self) -> bool;

    /// C2: FR-403's items 1 to 5 for the pre side, when one exists. The own
    /// side is the session's environment.
    fn pre_side(&self) -> Option<&dyn ValueEnvironment>;

    /// C3: what `side`'s observation lists for `population`.
    fn population(&self, side: Side, population: &DeclarationKey) -> PopulationRead;

    /// C4: the value of history field `field` of `object` on `side`, or
    /// `None` when the field has no value there.
    fn history(&self, side: Side, object: &ObjectReference, field: &str) -> Option<Value>;

    /// C5, first half: whether the binding of `population` has a pre anchor.
    fn pre_anchored(&self, population: &PopulationId) -> bool;

    /// C5, second half: FR-403's read 7 over the pre anchor, under the
    /// session account.
    fn pre_all_instances(&self, population: &PopulationId, cursor: &mut Cursor<'_>) -> QueryAnswer;

    /// C5, second half: FR-403's read 8 over the pre anchor, under the
    /// session account.
    fn pre_lookup(
        &self,
        population: &PopulationId,
        reference: &ObjectReference,
        absence: filament_semantic_value::absence::AbsenceMode,
        cursor: &mut Cursor<'_>,
    ) -> QueryAnswer;

    /// C7: report one field or membership read, with the side it was
    /// answered from and the observation it observes.
    fn report(&self, side: Side, observation: Observation, read: ObservedRead);
}
