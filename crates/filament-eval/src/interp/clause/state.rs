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
use filament_exact::{Stop, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;
use ix_trace_rs::implements;

use crate::copy_value::copy_value;
use crate::exec::Exec;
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
    pub(crate) fn new(request: &ClauseRequest) -> Self {
        Self {
            regime: request.regime,
            read_map: request.read_map.clone(),
            environment: request.environment.clone(),
            anchors: Vec::new(),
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
    Body(Arc<CheckedBody>),
}

/// The saved frame of a clause entry: the body it evaluates, its root node and
/// its slot count, its initial frame and its clause context.
pub(crate) struct ClauseTask {
    body: TaskBody,
    root: NodeId,
    slots: usize,
    request: Arc<ClauseRequest>,
    state: Box<ClauseState>,
}

impl ClauseTask {
    /// The task of an admitted `request`.
    pub(super) fn of(request: &Arc<ClauseRequest>) -> Self {
        let (body, root, slots) = match &request.form {
            ClauseForm::Expression(expression) => (
                TaskBody::Expression(Arc::clone(expression)),
                expression.body().root().id(),
                expression.slots(),
            ),
            ClauseForm::Body(form) => (
                TaskBody::Body(Arc::clone(&form.body)),
                form.root,
                form.slots,
            ),
        };
        Self {
            body,
            root,
            slots,
            request: Arc::clone(request),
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

    /// The origin scope of the nodes of the body: a standalone expression, or
    /// the root package.
    pub(crate) fn scope(&self) -> OriginScope {
        match &self.body {
            TaskBody::Expression(_) => OriginScope::Expression,
            TaskBody::Body(_) => OriginScope::Unit(0),
        }
    }

    /// The root node evaluated first.
    pub(crate) fn root(&self) -> NodeId {
        self.root
    }

    /// The frame's initial slots: the request's frame, then `parameters` in
    /// the first slots, with every other slot unbound.
    pub(crate) fn frame(
        &self,
        parameters: Vec<Value>,
        exec: &Exec<'_>,
    ) -> Result<Vec<Option<Value>>, Stop> {
        let mut slots = match &self.request.form {
            ClauseForm::Body(form) => form
                .frame
                .iter()
                .map(|slot| {
                    slot.as_ref()
                        .map(|value| copy_value(value, exec.entry_bounds(), exec.builder()))
                        .transpose()
                })
                .collect::<Result<Vec<_>, Stop>>()?,
            ClauseForm::Expression(_) => Vec::new(),
        };
        slots.resize_with(self.slots.max(parameters.len()).max(slots.len()), || None);
        for (slot, value) in slots.iter_mut().zip(parameters) {
            *slot = Some(value);
        }
        Ok(slots)
    }
}
