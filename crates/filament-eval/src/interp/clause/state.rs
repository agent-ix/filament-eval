// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause context a clause frame carries between steps, and the saved
//! frame of a clause entry.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::NodeId;
use filament_checked::CheckedBody;
use filament_exact::Value;
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;

use crate::interp::machine::fault;

use super::contract::{ClauseEnvironment, Side, TrailEvent, TrailRecorder};
use super::request::{ClauseForm, ClauseRequest, ReadMap, Receiver, Regime};

/// The population anchor a population read observes: `Post` by default, and
/// `Pre` inside `pre(...)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Anchor {
    /// The post observation.
    Post,
    /// The pre observation.
    Pre,
}

impl Anchor {
    /// The observation a membership read under this anchor reports.
    pub(crate) const fn observation(self) -> Observation {
        match self {
            Self::Post => Observation::Post,
            Self::Pre => Observation::Pre,
        }
    }
}

/// The clause context a clause frame carries between steps: the regime, the
/// read map, the receiver correspondence, the environment and recorder, and
/// the population anchor.
///
/// A callee's body is a separate frame and carries no clause context, so it
/// starts with the anchor at `post`.
#[derive(Debug)]
pub(crate) struct ClauseState {
    regime: Regime,
    read_map: ReadMap,
    receiver: Option<Receiver>,
    environment: Option<Arc<dyn ClauseEnvironment>>,
    recorder: Option<Arc<dyn TrailRecorder>>,
    anchors: Vec<Anchor>,
}

impl ClauseState {
    /// The context of a frame that evaluates `request`.
    pub(crate) fn new(request: &ClauseRequest) -> Self {
        Self {
            regime: request.regime,
            read_map: request.read_map.clone(),
            receiver: request.receiver.clone(),
            environment: request.environment.clone(),
            recorder: request.recorder.clone(),
            anchors: Vec::new(),
        }
    }

    /// The request's regime.
    pub(crate) const fn regime(&self) -> Regime {
        self.regime
    }

    /// The anchor population reads observe now.
    pub(crate) fn anchor(&self) -> Anchor {
        self.anchors.last().copied().unwrap_or(Anchor::Post)
    }

    /// Set the anchor to `pre` until the matching [`Self::leave_pre`].
    pub(crate) fn enter_pre(&mut self) {
        self.anchors.push(Anchor::Pre);
    }

    /// Restore the anchor `enter_pre` replaced.
    ///
    /// # Errors
    ///
    /// A broken invariant when no `pre` is open.
    pub(crate) fn leave_pre(&mut self) -> Result<(), InternalFault> {
        self.anchors
            .pop()
            .map(|_| ())
            .ok_or_else(|| fault("anchor-stack-empty"))
    }

    /// The observation the read map gives the node at `location`; `Current`
    /// when the map has no entry.
    pub(crate) fn observation_of(&self, location: &ExpressionLocation) -> Observation {
        self.read_map.of(location).unwrap_or(Observation::Current)
    }

    /// The side the read map gives the node at `location`.
    pub(crate) fn read_side(&self, location: &ExpressionLocation) -> Side {
        Side::of(self.observation_of(location))
    }

    /// The side a field read at `location` is answered from: the read map's
    /// in the `Clause` regime, and always the own side in the `Value` regime,
    /// which consults no read map.
    pub(crate) fn field_side(&self, location: &ExpressionLocation) -> Side {
        match self.regime {
            Regime::Clause => self.read_side(location),
            Regime::Value => Side::Own,
        }
    }

    /// The receiver correspondence, if the request carries one.
    pub(crate) const fn receiver(&self) -> Option<&Receiver> {
        self.receiver.as_ref()
    }

    /// The clause environment, if the request carries one.
    pub(crate) fn environment(&self) -> Option<Arc<dyn ClauseEnvironment>> {
        self.environment.clone()
    }

    /// Report `event` to the recorder, when the request carries one.
    ///
    /// # Errors
    ///
    /// The recorder's fault.
    pub(crate) fn record(&self, event: impl FnOnce() -> TrailEvent) -> Result<(), InternalFault> {
        match &self.recorder {
            Some(recorder) => recorder.record(event()),
            None => Ok(()),
        }
    }
}

/// The body a clause frame evaluates.
enum TaskBody {
    Expression(Arc<CheckedExpression>),
    Body(Arc<CheckedBody>),
}

/// The saved frame of a clause entry: the body it evaluates, its root node and
/// its slot count, its initial frame and its clause context.
pub(crate) struct ClauseTask {
    body: TaskBody,
    root: NodeId,
    slots: usize,
    frame: Vec<Option<Value>>,
    state: Box<ClauseState>,
}

impl ClauseTask {
    /// The task of an admitted `request`.
    pub(super) fn of(request: &ClauseRequest) -> Self {
        let (body, root, slots, frame) = match &request.form {
            ClauseForm::Expression(expression) => (
                TaskBody::Expression(Arc::clone(expression)),
                expression.body().root().id(),
                expression.slots(),
                Vec::new(),
            ),
            ClauseForm::Body(form) => (
                TaskBody::Body(Arc::clone(&form.body)),
                form.root,
                form.slots,
                form.frame.clone(),
            ),
        };
        Self {
            body,
            root,
            slots,
            frame,
            state: Box::new(ClauseState::new(request)),
        }
    }

    /// The body and its clause context.
    pub(crate) fn parts(&mut self) -> (&CheckedBody, &mut ClauseState) {
        let body = match &self.body {
            TaskBody::Expression(expression) => expression.body(),
            TaskBody::Body(body) => body,
        };
        (body, &mut *self.state)
    }

    /// The root node evaluated first.
    pub(crate) fn root(&self) -> NodeId {
        self.root
    }

    /// The frame's slot count.
    pub(crate) fn slots(&self) -> usize {
        self.slots
    }

    /// The frame's initial slots: the request's frame, then `parameters` in
    /// the first slots, with every other slot unbound.
    pub(crate) fn frame(&self, parameters: Vec<Value>) -> Vec<Option<Value>> {
        let mut slots = self.frame.clone();
        slots.resize(self.slots.max(parameters.len()).max(slots.len()), None);
        for (slot, value) in slots.iter_mut().zip(parameters) {
            *slot = Some(value);
        }
        slots
    }
}
