// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause request (FR-406, "Inputs"), carried by `InterpInput::Clause`.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::NodeId;
use filament_checked::CheckedBody;
use filament_exact::{ObjectReference, Value};
use filament_semantic_value::location::ExpressionLocation;

use super::contract::{ClauseEnvironment, TrailRecorder};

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
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReadMap {
    reads: BTreeMap<ExpressionLocation, Observation>,
}

impl ReadMap {
    /// The observation recorded for the node at `location`, if any.
    #[must_use]
    pub fn of(&self, location: &ExpressionLocation) -> Option<Observation> {
        self.reads.get(location).copied()
    }
}

impl FromIterator<(ExpressionLocation, Observation)> for ReadMap {
    fn from_iter<I: IntoIterator<Item = (ExpressionLocation, Observation)>>(reads: I) -> Self {
        Self {
            reads: reads.into_iter().collect(),
        }
    }
}

/// The receiver correspondence: the reference `self` has in the body's own
/// observation and, optionally, its reference in the pre observation.
#[derive(Clone, Debug)]
pub struct Receiver {
    /// The reference in the body's own observation.
    pub own: ObjectReference,
    /// The reference in the pre observation.
    pub pre: Option<ObjectReference>,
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
    /// The frame's initial values, one entry per slot from the first. The
    /// frame is extended with unbound slots to `slots`.
    pub frame: Vec<Option<Value>>,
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
    pub(super) receiver: Option<Receiver>,
    pub(super) environment: Option<Arc<dyn ClauseEnvironment>>,
    pub(super) recorder: Option<Arc<dyn TrailRecorder>>,
}

impl ClauseRequest {
    /// A request for `form` in `regime`, with an empty read map and no
    /// receiver, environment or recorder.
    #[must_use]
    pub fn new(form: ClauseForm, regime: Regime) -> Self {
        Self {
            form,
            regime,
            read_map: ReadMap::default(),
            receiver: None,
            environment: None,
            recorder: None,
        }
    }

    /// The request with `read_map` as its read map.
    #[must_use]
    pub fn with_read_map(mut self, read_map: ReadMap) -> Self {
        self.read_map = read_map;
        self
    }

    /// The request with `receiver` as its receiver correspondence.
    #[must_use]
    pub fn with_receiver(mut self, receiver: Receiver) -> Self {
        self.receiver = Some(receiver);
        self
    }

    /// The request with `environment` as its clause environment.
    #[must_use]
    pub fn with_environment(mut self, environment: Arc<dyn ClauseEnvironment>) -> Self {
        self.environment = Some(environment);
        self
    }

    /// The request with `recorder` as its trail recorder.
    #[must_use]
    pub fn with_recorder(mut self, recorder: Arc<dyn TrailRecorder>) -> Self {
        self.recorder = Some(recorder);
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
}
