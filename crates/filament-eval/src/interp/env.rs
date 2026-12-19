// SPDX-License-Identifier: AGPL-3.0-or-later
//! The environment contract (FR-403): the reads a `Value`-family evaluation
//! and its argument admission make of the objects and populations they run
//! over, and the one implementation `filament-eval` provides itself.
//!
//! Every answer is a C, SV or K value or a boxed `CatalogCoded` /
//! `UndefinedCoded` cause; the contract names no FSL type and exposes no way
//! to change the environment. Population and model admission happen before
//! `Begin`, outside it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use filament_checked::key::DeclarationKey;
use filament_checked::node::AuthoredBound;
use filament_exact::accounting_v2::Cursor;
use filament_exact::{EffectiveId, ObjectReference, Outcome, PopulationId, Value};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::catalog::{CatalogCoded, InternalFault, UndefinedCoded};
use filament_semantic_value::declaration::TypeEnvironment;
use filament_semantic_value::object_closure::ObjectClosure;
use filament_semantic_value::relationship_extent::Resolution;

/// The binding an environment records for a `PopulationId` (read 6).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PopulationBindingRead {
    /// The binding's declared maximum; `None` when it declares none.
    pub declared_maximum: Option<u64>,
}

/// One read an evaluation makes, reported to the environment (read 9).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservedRead {
    /// A field read of an object.
    Field {
        /// The object read.
        object: ObjectReference,
        /// The object's owning effective type.
        owner: EffectiveId,
        /// The attribute name.
        attribute: String,
    },
    /// A population-membership read.
    Membership {
        /// The population's declaration key.
        population: DeclarationKey,
        /// The one object a `lookup` asked for; `None` for a whole-population read.
        object: Option<ObjectReference>,
    },
}

/// The answer of an `allInstances` or `lookup` query (reads 7 and 8).
#[derive(Debug)]
pub enum QueryAnswer {
    /// The query's value.
    Value(Value),
    /// A kernel stop under the session account: incomplete, undefined or refused.
    Stop(Outcome<Value>),
    /// A broken invariant.
    Fault(InternalFault),
    /// An absent key or an uncovered subtype set the family reports as undefined.
    Undefined(Box<dyn UndefinedCoded>),
    /// A refusal the environment's owner defines.
    Refused(Box<dyn CatalogCoded>),
}

/// The nine reads a `Value`-family evaluation makes of its environment.
///
/// Reads take `&self`: an implementation that records read reports keeps that
/// state itself.
pub trait ValueEnvironment {
    /// Read 1: the SV object closure.
    fn object_closure(&self) -> &ObjectClosure;

    /// Read 2: whether the environment's references are unresolved, so that
    /// argument admission skips the dangling-reference check.
    fn references_unresolved(&self) -> bool;

    /// Read 3: whether a field read of `object` is witnessed out of its
    /// declared range (FR-106 check 6.5).
    fn witnessed_out_of_range(&self, object: &ObjectReference, attribute: &str) -> bool;

    /// Read 4a: whether the extent of `relationship` is listed complete.
    fn relationship_complete(&self, relationship: &DeclarationKey) -> bool;

    /// Read 4b: the targets of `source` in `relationship`, in the extent's order.
    fn relationship_targets(
        &self,
        relationship: &DeclarationKey,
        source: &ObjectReference,
    ) -> Vec<ObjectReference>;

    /// Read 4c: the sources of `target` in `relationship`, in the extent's order.
    fn relationship_sources(
        &self,
        relationship: &DeclarationKey,
        target: &ObjectReference,
    ) -> Vec<ObjectReference>;

    /// Read 4d: how `reference` resolves through the closure and the
    /// population manifest a `reaches` query uses.
    fn resolve_reference(&self, reference: &ObjectReference, types: &TypeEnvironment)
    -> Resolution;

    /// Read 5: the size of the population an authored bound names (FR-380).
    fn population_bound_size(&self, bound: &AuthoredBound) -> Option<u64>;

    /// Read 6: the binding recorded for `population`, if any.
    fn population_binding(&self, population: &PopulationId) -> Option<PopulationBindingRead>;

    /// Read 7: `allInstances` over a recorded population under the session
    /// account, with the members in ascending reference-key order.
    fn all_instances(&self, population: &PopulationId, cursor: &mut Cursor<'_>) -> QueryAnswer;

    /// Read 8: `lookup` of `reference` in a recorded population under the
    /// session account.
    fn lookup(
        &self,
        population: &PopulationId,
        reference: &ObjectReference,
        absence: AbsenceMode,
        cursor: &mut Cursor<'_>,
    ) -> QueryAnswer;

    /// Read 9: report one field or membership read.
    fn report(&self, read: ObservedRead);
}

/// The environment `filament-eval` provides over an SV [`ObjectClosure`]
/// alone: no population recorded, no relationship extents, no witnessed
/// range, no population size and no read report.
#[derive(Clone, Debug, Default)]
pub struct ClosureEnvironment {
    closure: ObjectClosure,
    unresolved: bool,
}

impl ClosureEnvironment {
    /// An environment over `closure`, whose references resolve.
    #[must_use]
    pub const fn new(closure: ObjectClosure) -> Self {
        Self {
            closure,
            unresolved: false,
        }
    }

    /// An environment over `closure` that marks its references unresolved.
    #[must_use]
    pub const fn with_unresolved_references(closure: ObjectClosure) -> Self {
        Self {
            closure,
            unresolved: true,
        }
    }
}

impl ValueEnvironment for ClosureEnvironment {
    fn object_closure(&self) -> &ObjectClosure {
        &self.closure
    }

    fn references_unresolved(&self) -> bool {
        self.unresolved
    }

    fn witnessed_out_of_range(&self, _object: &ObjectReference, _attribute: &str) -> bool {
        false
    }

    fn relationship_complete(&self, _relationship: &DeclarationKey) -> bool {
        false
    }

    fn relationship_targets(
        &self,
        _relationship: &DeclarationKey,
        _source: &ObjectReference,
    ) -> Vec<ObjectReference> {
        Vec::new()
    }

    fn relationship_sources(
        &self,
        _relationship: &DeclarationKey,
        _target: &ObjectReference,
    ) -> Vec<ObjectReference> {
        Vec::new()
    }

    fn resolve_reference(
        &self,
        reference: &ObjectReference,
        _types: &TypeEnvironment,
    ) -> Resolution {
        if self.closure.contains(reference) {
            Resolution::Present
        } else {
            Resolution::Undecidable
        }
    }

    fn population_bound_size(&self, _bound: &AuthoredBound) -> Option<u64> {
        None
    }

    fn population_binding(&self, _population: &PopulationId) -> Option<PopulationBindingRead> {
        None
    }

    fn all_instances(&self, _population: &PopulationId, _cursor: &mut Cursor<'_>) -> QueryAnswer {
        QueryAnswer::Fault(InternalFault::new(
            "filament-eval",
            "population-not-recorded",
        ))
    }

    fn lookup(
        &self,
        _population: &PopulationId,
        _reference: &ObjectReference,
        _absence: AbsenceMode,
        _cursor: &mut Cursor<'_>,
    ) -> QueryAnswer {
        QueryAnswer::Fault(InternalFault::new(
            "filament-eval",
            "population-not-recorded",
        ))
    }

    fn report(&self, _read: ObservedRead) {}
}
