// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause environment contract and the trail event contract (FR-406).
//!
//! Both are traits `filament-eval` defines and names no FSL type in: every
//! answer and every payload is a C, SV or K value.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Debug;

use filament_checked::key::DeclarationKey;
use filament_checked::model::observation::Observation;
use filament_exact::{Meter, ObjectReference, PopulationId, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;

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
    /// session meter.
    fn pre_all_instances(&self, population: &PopulationId, meter: &mut Meter) -> QueryAnswer;

    /// C5, second half: FR-403's read 8 over the pre anchor, under the
    /// session meter.
    fn pre_lookup(
        &self,
        population: &PopulationId,
        reference: &ObjectReference,
        absence: filament_semantic_value::absence::AbsenceMode,
        meter: &mut Meter,
    ) -> QueryAnswer;

    /// C7: report one field or membership read, with the side it was
    /// answered from and the observation it observes.
    fn report(&self, side: Side, observation: Observation, read: ObservedRead);
}

/// How a selection event's step reads its operand.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SelectionStep {
    /// A field of a record.
    Field(String),
    /// An attribute of an object.
    Attribute(String),
}

/// One trail event (FR-406, "The trail event contract"), with the payload the
/// contract states for it. A value in a payload is the evaluator's own value,
/// so a recorder can tell two reads of one stored collection apart by
/// identity.
#[derive(Clone, Debug)]
pub enum TrailEvent {
    /// The left operand of `and`, `or` or `implies`, or the condition of an
    /// `if`, evaluated to a Boolean.
    Decided {
        /// The deciding node.
        location: ExpressionLocation,
        /// The Boolean.
        value: bool,
    },
    /// A collection literal formed a collection.
    Built {
        /// The literal's node.
        location: ExpressionLocation,
        /// The collection.
        collection: Value,
    },
    /// A field read of an object read a collection, record or optional value.
    Member {
        /// The read's node.
        location: ExpressionLocation,
        /// The object read.
        object: ObjectReference,
        /// The member name.
        member: String,
        /// The side the read was answered from.
        side: Side,
        /// The value read.
        value: Value,
    },
    /// A field or member selection met its charges and read its value.
    Selection {
        /// The selection node.
        node: ExpressionLocation,
        /// Its operand node.
        operand: ExpressionLocation,
        /// The step and its name.
        step: SelectionStep,
        /// The object an attribute read.
        object: Option<ObjectReference>,
        /// Whether the selection is in the clause frame.
        in_clause_frame: bool,
    },
    /// A query or fold bound an element of its domain to its binder slot.
    Element {
        /// The domain's source node.
        domain: ExpressionLocation,
        /// The domain collection.
        collection: Value,
        /// The binder slot.
        slot: usize,
        /// The element's position.
        position: usize,
    },
    /// A `let`, a `case` payload or a fold's accumulator or binder bound a
    /// slot.
    Bound {
        /// The slot.
        slot: usize,
    },
    /// A projection of field `index` of a record read a collection, record or
    /// optional value.
    Field {
        /// The record.
        record: Value,
        /// The field's position.
        index: usize,
        /// The value read.
        value: Value,
    },
    /// `value(e)` read a present payload that is a collection, record or
    /// optional value.
    Unwrapped {
        /// The optional value.
        optional: Value,
        /// Its payload.
        payload: Value,
    },
    /// A collection conversion formed a collection.
    Converted {
        /// The source collection.
        source: Value,
        /// The kept elements in source order.
        kept: Vec<Value>,
        /// The result.
        result: Value,
    },
    /// A `map` or `filter` formed its result.
    Computed {
        /// The source collection.
        source: Value,
        /// The source node.
        source_node: ExpressionLocation,
        /// Each result's source position.
        positions: Vec<usize>,
        /// The results.
        results: Vec<Value>,
        /// The formed collection.
        formed: Value,
    },
    /// A `forall` stopped at an element whose body is `false`, or an `exists`
    /// at one whose body is `true`, before its last element.
    Stopped {
        /// The quantifier node.
        quantifier: ExpressionLocation,
        /// The domain collection.
        domain: Value,
        /// The element's position.
        position: usize,
        /// The element.
        element: Value,
    },
}

/// The recorder of the trail events, in evaluation order.
///
/// An event returns success or an [`InternalFault`], and a fault ends the
/// session with `CallFailure::Fault` carrying it, with no later charge.
pub trait TrailRecorder: Debug + Send + Sync {
    /// Report one event.
    ///
    /// # Errors
    ///
    /// The recorder's fault, which ends the session.
    fn record(&self, event: TrailEvent) -> Result<(), InternalFault>;
}
