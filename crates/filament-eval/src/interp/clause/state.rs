// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause context a clause frame carries between steps, and the saved
//! frame of a clause entry.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use filament_checked::CheckedBody;
use filament_checked::model::expression::CheckedExpression;
use filament_checked::model::observation::Observation;
use filament_checked::node::NodeId;
use filament_exact::Value;
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;
use ix_trace_rs::implements;

use crate::interp::machine::fault;
use crate::origins::OriginScope;

use super::contract::{ClauseEnvironment, Side};
use super::request::{ClauseForm, ClauseRequest, ReadMap, Regime};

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

/// The clause context a clause frame carries between steps: the read map, the
/// environment and the population anchor.
///
/// A callee's body is a separate frame and carries no clause context, so it
/// starts with the anchor at `post`.
#[derive(Debug)]
pub(crate) struct ClauseState {
    regime: Regime,
    read_map: ReadMap,
    environment: Option<Arc<dyn ClauseEnvironment>>,
    anchors: Vec<Anchor>,
}

impl ClauseState {
    /// The context of a frame that evaluates `request`.
    pub(crate) fn new(request: &ClauseRequest, anchor_capacity: usize) -> Self {
        Self {
            regime: request.regime,
            read_map: request.read_map.clone(),
            environment: request.environment.clone(),
            anchors: Vec::with_capacity(anchor_capacity),
        }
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
    /// when the map has no entry. The value regime always observes the current
    /// side and does not consult the map.
    #[implements("FR-017-AC-3")]
    pub(crate) fn observation_of(&self, location: &ExpressionLocation) -> Observation {
        match self.regime {
            Regime::Value => Observation::Current,
            Regime::Clause => self.read_map.of(location).unwrap_or(Observation::Current),
        }
    }

    /// The side the read map gives the node at `location`.
    pub(crate) fn read_side(&self, location: &ExpressionLocation) -> Side {
        Side::of(self.observation_of(location))
    }

    /// The clause environment, if the request carries one.
    pub(crate) fn environment(&self) -> Option<Arc<dyn ClauseEnvironment>> {
        self.environment.clone()
    }
}

/// The body a clause frame evaluates.
enum TaskBody {
    Expression(Arc<CheckedExpression>),
    Body { body: Arc<CheckedBody>, unit: usize },
}

/// The saved frame of a clause entry: the body it evaluates, its root node and
/// its slot count, its initial frame and its clause context.
pub(crate) struct ClauseTask {
    body: TaskBody,
    root: NodeId,
    slots: usize,
    frame: Arc<[Option<Value>]>,
    state: Box<ClauseState>,
}

impl ClauseTask {
    /// The task of an admitted `request`.
    pub(super) fn of(request: &ClauseRequest, anchor_capacity: usize) -> Self {
        let (body, root, slots, frame) = match &request.form {
            ClauseForm::Expression(expression) => (
                TaskBody::Expression(Arc::clone(expression)),
                expression.body().root().id(),
                expression.slots(),
                Arc::from([]),
            ),
            ClauseForm::Body(form) => (
                TaskBody::Body {
                    body: Arc::clone(&form.body),
                    unit: form.unit,
                },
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
            state: Box::new(ClauseState::new(request, anchor_capacity)),
        }
    }

    /// The body and its clause context.
    pub(crate) fn parts(&mut self) -> (&CheckedBody, &mut ClauseState) {
        let body = match &self.body {
            TaskBody::Expression(expression) => expression.body(),
            TaskBody::Body { body, .. } => body,
        };
        (body, &mut *self.state)
    }

    /// The root node evaluated first.
    pub(crate) fn root(&self) -> NodeId {
        self.root
    }

    /// The checked occurrence-map scope of this clause task's source.
    pub(crate) fn origin_scope(&self) -> OriginScope {
        match &self.body {
            TaskBody::Expression(_) => OriginScope::Expression,
            TaskBody::Body { unit, .. } => OriginScope::Unit(*unit),
        }
    }

    /// The frame's initial slots: the request's frame, then `parameters` in
    /// the first slots, with every other slot unbound.
    pub(crate) fn frame(&self, parameters: Vec<Value>) -> Vec<Option<Value>> {
        let capacity = self.slots.max(parameters.len()).max(self.frame.len());
        let mut slots = Vec::with_capacity(capacity);
        slots.extend(self.frame.iter().cloned());
        slots.resize(capacity, None);
        for (slot, value) in slots.iter_mut().zip(parameters) {
            *slot = Some(value);
        }
        slots
    }
}
