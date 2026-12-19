// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause request (FR-406, "Inputs"), carried by `InterpInput::Clause`.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;

use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::NodeId;
use filament_checked::CheckedBody;
use filament_exact::Value;
use filament_semantic_value::location::ExpressionLocation;

use super::contract::ClauseEnvironment;
use crate::origins::{CheckedOrigin, CheckedOrigins};

/// The regime selects the read and charge rules of field reads: `Clause` is
/// the regime of FR-107's `ProtocolClause` family, `Value` the regime of the
/// bodies the reference evaluates outside it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Regime {
    /// A field read is FR-403's, on the own side, and consults no read map.
    Value,
    /// A field read goes through the read map and is reported to the
    /// environment.
    Clause,
}

/// The read map: a model-read node's location to the observation it reads.
/// It is empty for a body whose reads all observe the body's own observation.
/// The admitted input map is immutable and shared with every continuation
/// that retains it. Cloning this handle does not allocate map nodes, clone
/// expression-path backing or copy the keys' owned declaration names.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReadMap {
    reads: Arc<BTreeMap<ExpressionLocation, Observation>>,
}

impl ReadMap {
    /// Number of checked observation records retained by the map.
    #[must_use]
    pub fn len(&self) -> usize {
        self.reads.len()
    }

    /// Whether this map contains no observation records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.reads.is_empty()
    }

    /// The actual entries of the admitted input map, including borrowed
    /// location paths and declaration names for continuation qualification.
    pub fn iter(&self) -> impl Iterator<Item = (&ExpressionLocation, &Observation)> {
        self.reads.iter()
    }

    /// Verify that every key belongs to the checked declaration and resolves
    /// in its admitted occurrence-map scope. A subnode entry may retain the
    /// full map for that declaration. A map for another declaration or an
    /// unadmitted path is refused before constructing a continuation.
    #[must_use]
    pub fn is_checked(&self, origin: &CheckedOrigin, origins: &dyn CheckedOrigins) -> bool {
        self.iter().all(|(path, _)| {
            path.origin == origin.root_path.origin && !origins.at(origin.scope, path).is_empty()
        })
    }

    /// The observation recorded for the node at `location`, if any.
    #[must_use]
    pub fn of(&self, location: &ExpressionLocation) -> Option<Observation> {
        self.reads.get(location).copied()
    }
}

impl FromIterator<(ExpressionLocation, Observation)> for ReadMap {
    fn from_iter<I: IntoIterator<Item = (ExpressionLocation, Observation)>>(reads: I) -> Self {
        Self {
            reads: Arc::new(reads.into_iter().collect()),
        }
    }
}

/// A body-form input: a node of one body of the closure and its frame.
#[derive(Clone, Debug)]
pub struct ClauseBody {
    /// The package of the closure the body belongs to: `0` is the closure's
    /// own package, any other index an imported library's.
    pub unit: usize,
    /// The body whose arena the root indexes.
    pub body: Arc<CheckedBody>,
    /// The node evaluated first: a clause body's root or a subnode of one.
    pub root: NodeId,
    /// The slot count of the frame.
    pub slots: usize,
    /// The admitted initial frame, one entry per slot from the first. The
    /// request and its continuation share this immutable backing; only the
    /// evaluator's mutable binding slots are reserved in its frame envelope.
    pub frame: Arc<[Option<Value>]>,
}

/// What a clause request evaluates.
#[derive(Clone, Debug)]
pub enum ClauseForm {
    /// A node of the closure's own package and its frame.
    Body(ClauseBody),
    /// A checked expression over completed parameter values.
    Expression(Arc<CheckedExpression>),
}

/// One clause entry request.
#[derive(Clone, Debug)]
pub struct ClauseRequest {
    pub(super) form: ClauseForm,
    pub(super) regime: Regime,
    pub(super) read_map: ReadMap,
    pub(super) environment: Option<Arc<dyn ClauseEnvironment>>,
}

/// Input-side bounds retained by a clause request. The frame and read map are
/// admitted shared inputs, so their backing is not charged to the body's heap
/// footprint; exposing their exact sizes lets the independent qualifier prove
/// that ownership boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClauseRequestFootprint {
    /// Mutable binding-slot cap declared by a body clause, if this is one.
    pub frame_slots: Option<usize>,
    /// Entries in the caller-owned initial frame backing.
    pub frame_entries: usize,
    /// Checked read-map records retained by the request.
    pub read_map_entries: usize,
}

impl ClauseRequest {
    /// A request for `form` in `regime`, with an empty read map and no
    /// environment.
    #[must_use]
    pub fn new(form: ClauseForm, regime: Regime) -> Self {
        Self {
            form,
            regime,
            read_map: ReadMap::default(),
            environment: None,
        }
    }

    /// The request with `read_map` as its read map.
    #[must_use]
    pub fn with_read_map(mut self, read_map: ReadMap) -> Self {
        self.read_map = read_map;
        self
    }

    /// The request with `environment` as its clause environment.
    #[must_use]
    pub fn with_environment(mut self, environment: Arc<dyn ClauseEnvironment>) -> Self {
        self.environment = Some(environment);
        self
    }

    /// What the request evaluates.
    #[must_use]
    pub const fn form(&self) -> &ClauseForm {
        &self.form
    }

    /// The request's regime.
    #[must_use]
    pub const fn regime(&self) -> Regime {
        self.regime
    }

    /// The actual checked read map the reference cursor retains in a clause.
    #[must_use]
    pub fn read_map(&self) -> &ReadMap {
        &self.read_map
    }

    /// The mutable binding-slot cap for a body request, if applicable.
    #[must_use]
    pub fn frame_cap(&self) -> Option<usize> {
        match &self.form {
            ClauseForm::Body(body) => Some(body.slots),
            ClauseForm::Expression(_) => None,
        }
    }

    /// Exact input-side sizes retained by this request for continuation
    /// qualification. Shared frame and map backing are excluded from H.
    #[must_use]
    pub fn footprint(&self) -> ClauseRequestFootprint {
        let frame_entries = match &self.form {
            ClauseForm::Body(body) => body.frame.len(),
            ClauseForm::Expression(_) => 0,
        };
        ClauseRequestFootprint {
            frame_slots: self.frame_cap(),
            frame_entries,
            read_map_entries: self.read_map.len(),
        }
    }
}
