// SPDX-License-Identifier: AGPL-3.0-or-later
//! The session and its scheduler: one explicit heap task stack driving
//! interpreted frames and registered host bodies through one transition at a
//! time.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;

use filament_exact::accounting_v2::{Cursor, EventDescriptor, EventKind, PaidSnapshot, POLICY_ID};
use filament_exact::{Integer, Location, NodeKey, Outcome, Value};
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::implements;

use crate::accounting::{self, AccountingStop};
use crate::body::{Body, ChildRequest, ContinuationFootprint, Resume, Transition};
use crate::closure::{CheckedClosure, ReferenceCursorBounds, RequestRefusal};
use crate::live_context::LiveContext;
use crate::origins::{CheckedOrigin, CheckedOrigins};
use crate::registry::{Bindings, Qualifications};
use crate::result::{CallFailure, Evaluation, FamilyOutcome};

/// The default live-occurrence limit of a session: 1,048,576, the default of
/// FSL's `evaluation.live_occurrences` setting (FR-011).
pub const DEFAULT_LIVE_OCCURRENCES: u64 = 1_048_576;

/// The bounds a session enforces itself, bound to it for life at `Begin`
/// (FR-011). The caller supplies them; this crate reads no ambient setting.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionLimits {
    /// The largest live-occurrence count the session may hold: the sum, over
    /// its frames, of one per frame plus the occurrences (`occ`) of the values
    /// bound in it at entry. Every value is a valid limit; 0 stops the first
    /// call.
    pub live_occurrences: u64,
    /// The count already held by an enclosing application when this session
    /// begins (FR-013). Use zero for an independent application.
    pub held: u64,
}

impl Default for SessionLimits {
    fn default() -> Self {
        Self {
            live_occurrences: DEFAULT_LIVE_OCCURRENCES,
            held: 0,
        }
    }
}

/// What the scheduler enters next, before any frame of it exists.
pub(crate) enum Entry<C: CheckedClosure> {
    /// The root call, which `Begin` already validated.
    Root {
        callable: NodeKey,
        arguments: Vec<Value>,
        origin: CheckedOrigin,
    },
    /// A body's saved request, validated when it is entered.
    Request(ChildRequest),
    /// Evaluate a checked expression root.
    Expression {
        expression: C::Expression,
        parameters: Vec<Value>,
        origin: CheckedOrigin,
    },
}

enum Engine<C: CheckedClosure> {
    Interpreted(C::Task),
    Host(Box<dyn Body>),
}

/// One suspended or running body, and what it is resumed with next.
struct Frame<C: CheckedClosure> {
    engine: Engine<C>,
    input: Resume,
    origin: CheckedOrigin,
    reference: ReferenceCursorBounds,
    /// This frame's live occurrences, counted while it is on the stack.
    occurrences: u64,
    /// Occurrences opened by this frame inside its transitions and still live.
    carried_occurrences: u64,
    /// Frames opened by this frame inside its transitions and still live.
    carried_frames: u64,
}

/// Representable per-frame structural reservation for the concrete closure.
/// The inline scheduler stride includes an interpreted task or the host
/// pointer and any union slack. A host's boxed body allocation is additional.
/// The declared binding-slot reservation and owned heap bound are counted
/// once. Pending ordinary value entries remain attributed to their paid spans
/// or live occurrences rather than duplicated here.
pub(crate) fn frame_bytes<C: CheckedClosure>(
    footprint: &ContinuationFootprint,
    host: bool,
) -> Option<usize> {
    let slots = footprint
        .binding_slots
        .checked_mul(mem::size_of::<Option<Value>>())?;
    let boxed_body = if host {
        footprint.continuation_bytes
    } else {
        0
    };
    mem::size_of::<Frame<C>>()
        .checked_add(boxed_body)?
        .checked_add(slots)?
        .checked_add(footprint.heap.fixed_bytes()?)
}

/// The result of one [`Session::step`].
#[must_use = "dropping a runnable session abandons the application"]
pub enum Progress<'a, 'account, C: CheckedClosure> {
    /// The application is still runnable: step the session again.
    Runnable(Session<'a, 'account, C>),
    /// The application ended with an evaluation or a non-accounting call
    /// failure. The session is gone; suspended frames were released without
    /// executing their continuations.
    Terminal(Result<Evaluation, CallFailure>),
    /// The accounting stream stopped. The session and all suspended frames
    /// are released without executing continuations or publishing a value.
    Stopped {
        /// The original typed stop, including the denied event or fixed
        /// cancellation descriptor when applicable.
        stop: Box<AccountingStop>,
        /// The committed prefix when the session ended. A failed grant has
        /// not changed this snapshot.
        paid: PaidSnapshot,
        /// The cursor's fixed pending descriptor at termination. This can
        /// differ from the resolved denied event stored in `stop`.
        pending: EventDescriptor,
    },
}

/// The opaque, live session of one application.
///
/// A session retains its task stack, call frames, lexical bindings, source
/// locations, losses and accounting across steps. It is bound for life to the
/// closure and sealed registry it began from, its environment and one
/// exclusive accounting cursor. It cannot be copied or rebound, and
/// [`Self::step`] consumes it, so a session cannot be resumed after a
/// terminal result.
///
/// Dropping a session releases its suspended frames and executes no
/// continuation.
pub struct Session<'a, 'account, C: CheckedClosure> {
    closure: Arc<C>,
    bindings: Arc<Bindings>,
    qualified: Qualifications,
    environment: &'a C::Environment,
    origins: &'a dyn CheckedOrigins,
    cursor: &'a mut Cursor<'account>,
    /// What to enter at the next transition, when set.
    entry: Option<Entry<C>>,
    /// The task stack: the callee is on top, its suspended callers below.
    frames: Vec<Frame<C>>,
    limits: SessionLimits,
    /// The live-occurrence count of `held`, `frames` and their in-transition
    /// frames.
    live: u64,
    /// The largest live count reached by this session or nested transitions.
    peak: u64,
}

impl<'a, 'account, C: CheckedClosure> Session<'a, 'account, C> {
    pub(crate) fn new(
        closure: Arc<C>,
        bindings: Arc<Bindings>,
        qualified: Qualifications,
        entry: Entry<C>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        origins: &'a dyn CheckedOrigins,
        cursor: &'a mut Cursor<'account>,
    ) -> Self {
        Self {
            closure,
            bindings,
            qualified,
            environment,
            origins,
            cursor,
            entry: Some(entry),
            frames: Vec::new(),
            limits,
            live: limits.held,
            peak: limits.held,
        }
    }

    /// The current live-occurrence count, including `held` and frames opened
    /// inside transitions.
    #[must_use]
    pub const fn live_occurrences(&self) -> u64 {
        self.live
    }

    /// The limits bound to this session at `Begin`.
    #[must_use]
    pub const fn limits(&self) -> SessionLimits {
        self.limits
    }

    /// Advance the application by one finite saved transition.
    ///
    /// A transition commits its state before returning. Yielding, saving a
    /// continuation, pushing or popping a frame and delivering a child add
    /// no charge; logical grants are committed by their owning scheduler or
    /// body checkpoint through the session cursor.
    pub fn step(mut self) -> Progress<'a, 'account, C> {
        match self.transition() {
            Ok(None) => Progress::Runnable(self),
            Ok(Some(mut evaluation)) => {
                evaluation.peak_live_occurrences = self.peak;
                Progress::Terminal(Ok(evaluation))
            }
            Err(CallFailure::Accounting(stop)) => Progress::Stopped {
                stop,
                paid: self.cursor.snapshot(),
                pending: self.cursor.pending().clone(),
            },
            Err(failure) => Progress::Terminal(Err(failure)),
        }
    }

    /// Drive the application to its terminal result, as the synchronous
    /// `call` and `evaluate` do.
    ///
    /// # Errors
    ///
    /// The call failure that ended the application.
    pub fn run(self) -> Result<Evaluation, CallFailure> {
        let mut session = self;
        loop {
            match session.step() {
                Progress::Runnable(next) => session = next,
                Progress::Terminal(result) => return result,
                Progress::Stopped { stop, .. } => return Err(CallFailure::Accounting(stop)),
            }
        }
    }

    #[implements("FR-016-AC-3", "FR-015-AC-13", "FR-015-AC-15")]
    fn transition(&mut self) -> Result<Option<Evaluation>, CallFailure> {
        accounting::check_cancellation(self.cursor)?;
        if let Some(entry) = self.entry.take() {
            return self.enter(entry);
        }
        let live = self.live;
        let limit = self.limits.live_occurrences;
        let Some(frame) = self.frames.last_mut() else {
            return Err(fault("session-without-frame").into());
        };
        let mut context = LiveContext::for_transition(
            live,
            limit,
            frame.carried_frames,
            frame.carried_occurrences,
        );
        let input = mem::replace(&mut frame.input, Resume::Again);
        let transition = match &mut frame.engine {
            Engine::Interpreted(task) => {
                let delivered = match input {
                    Resume::Child(evaluation) => Some(*evaluation),
                    Resume::Again => None,
                    Resume::Start(_) => {
                        return Err(fault("interpreted-frame-resumed-with-start").into());
                    }
                };
                self.closure.advance(
                    task,
                    delivered,
                    &mut context,
                    self.environment,
                    self.cursor,
                    &frame.origin,
                    &frame.reference,
                    self.limits,
                    self.origins,
                )?
            }
            Engine::Host(body) => body.resume(
                input,
                &mut context,
                self.cursor,
                &frame.origin,
                self.origins,
                &frame.reference,
                self.limits,
            )?,
        };
        self.live = context.live();
        self.peak = self.peak.max(context.peak());
        frame.carried_frames = context.open_frames();
        frame.carried_occurrences = context.open_occurrences();
        match transition {
            Transition::Continue => {}
            Transition::Call(request) => {
                // The request is saved; the next transition validates,
                // admits and pushes the callee.
                self.entry = Some(Entry::Request(request));
            }
            Transition::Done(mut evaluation) => {
                accounting::check_cancellation(self.cursor)?;
                let completed = is_completed(&evaluation);
                if completed {
                    evaluation.frame_depth = 0;
                }
                self.pop();
                match self.frames.last_mut() {
                    Some(caller) => {
                        if !completed {
                            evaluation.frame_depth = evaluation.frame_depth.saturating_add(1);
                        }
                        evaluation.peak_live_occurrences = self.peak;
                        caller.input = Resume::Child(Box::new(evaluation));
                    }
                    None => return Ok(Some(evaluation)),
                }
            }
            Transition::Stopped(stop) => return Err(CallFailure::Accounting(stop)),
        }
        Ok(None)
    }

    /// Enter an application: validate, grant `function.call`, bind and push
    /// its frame, in that order. An expression root has no call grant.
    fn enter(&mut self, entry: Entry<C>) -> Result<Option<Evaluation>, CallFailure> {
        match entry {
            Entry::Root {
                callable,
                arguments,
                origin,
            } => self.enter_call(callable, arguments, origin.root.clone(), origin),
            Entry::Request(ChildRequest {
                callee,
                arguments,
                site,
            }) => {
                // The caller's own input was admitted at `Begin`, so a request
                // that fails admission is a broken body, not an input refusal.
                let admission = self
                    .closure
                    .admit_request(&callee, &arguments, self.environment);
                accounting::check_cancellation(self.cursor)?;
                match admission {
                    Ok(()) => {}
                    Err(RequestRefusal::NotAdmitted) => {
                        return Err(fault("child-request-not-admitted").into());
                    }
                    Err(RequestRefusal::Storage { parameter, failure }) => {
                        return Err(CallFailure::Storage { parameter, failure });
                    }
                }
                let origin = self
                    .closure
                    .root_call_site(&callee, self.origins)
                    .filter(|origin| origin.is_checked(self.origins))
                    .ok_or_else(|| fault("root-call-site-absent"))?;
                self.enter_call(callee, arguments, site, origin)
            }
            Entry::Expression {
                expression,
                parameters,
                origin,
            } => {
                // An expression root makes no call, so its frame is counted
                // but not tested; each call it reaches is tested with it
                // included. A count past `u64::MAX` saturates there, which
                // still exceeds every limit at the first call.
                let occurrences = frame_occurrences(&parameters).to_u64().unwrap_or(u64::MAX);
                let task = self.closure.bind_expression(
                    &expression,
                    parameters,
                    self.environment,
                    &origin,
                )?;
                let reference = self
                    .closure
                    .expression_reference_bounds(&expression, self.origins, self.limits)
                    .ok_or(CallFailure::ExpressionContinuationFootprint)?;
                self.push(Frame {
                    engine: Engine::Interpreted(task),
                    input: Resume::Again,
                    origin,
                    reference,
                    occurrences,
                    carried_occurrences: 0,
                    carried_frames: 0,
                });
                Ok(None)
            }
        }
    }

    /// Preflight and commit the application event, then run the live-occurrence
    /// gate before constructing and binding a frame. Checked linked dispatch
    /// is a separate event owned by the body that performs that selection.
    fn enter_call(
        &mut self,
        callable: NodeKey,
        arguments: Vec<Value>,
        site: Location,
        origin: CheckedOrigin,
    ) -> Result<Option<Evaluation>, CallFailure> {
        accounting::check_cancellation(self.cursor)?;
        let next_ordinal = accounting::next_ordinal(self.cursor)?;
        let unbounded = || CallFailure::ContinuationFootprint {
            callable: callable.clone(),
        };
        let proof = self
            .qualified
            .get(&callable)
            .filter(|proof| proof.admits_slots(arguments.len()))
            .ok_or_else(unbounded)?;
        let host = self.bindings.get(&callable);
        let next_pending = if let Some(factory) = host {
            factory.first_pending(&site, &origin, next_ordinal)
        } else {
            accounting::checked_event(EventKind::Span, origin.root.clone(), next_ordinal)
        };
        let event = accounting::grant_checkpoint(
            self.cursor,
            EventKind::FunctionCall,
            site,
            next_pending,
            Vec::new(),
        )?;

        let next_charge = frame_occurrences(&arguments);
        accounting::check_cancellation(self.cursor)?;
        let Some(occurrences) = self.admit_frame(&next_charge) else {
            let stop = AccountingStop::LiveOccurrences {
                policy: POLICY_ID,
                event,
                pending: self.cursor.pending().clone(),
                limit: self.limits.live_occurrences,
                consumed: self.live,
                next: next_charge,
                paid: self.cursor.snapshot(),
            };
            return Err(stop.into());
        };
        let reference = self
            .closure
            .callable_reference_bounds(&callable, self.origins, self.limits)
            .ok_or_else(unbounded)?;
        let frame = match host {
            Some(factory) => {
                let body = factory.begin(&origin);
                if !proof.matches_body(body.as_ref()) {
                    return Err(unbounded());
                }
                Frame {
                    engine: Engine::Host(body),
                    input: Resume::Start(arguments),
                    origin,
                    reference,
                    occurrences,
                    carried_occurrences: 0,
                    carried_frames: 0,
                }
            }
            None => Frame {
                engine: Engine::Interpreted(self.closure.bind_call(
                    &callable,
                    arguments,
                    self.environment,
                    &origin,
                )?),
                input: Resume::Again,
                origin,
                reference,
                occurrences,
                carried_occurrences: 0,
                carried_frames: 0,
            },
        };
        self.push(frame);
        Ok(None)
    }

    /// The new frame's occurrences when adding them keeps the live count
    /// within the limit, or `None` when it would exceed it. The arithmetic
    /// is checked: a count past `u64::MAX` exceeds every limit.
    fn admit_frame(&self, occurrences: &Integer) -> Option<u64> {
        let occurrences = occurrences.to_u64()?;
        let total = self.live.checked_add(occurrences)?;
        (total <= self.limits.live_occurrences).then_some(occurrences)
    }

    /// Push `frame`, adding its occurrences to the live count.
    fn push(&mut self, frame: Frame<C>) {
        self.live = self.live.saturating_add(frame.occurrences);
        self.peak = self.peak.max(self.live);
        self.frames.push(frame);
    }

    /// Pop the top frame, removing its occurrences from the live count. The
    /// live count is the sum of the pushed frames, so it never saturates.
    fn pop(&mut self) {
        if let Some(frame) = self.frames.pop() {
            self.live = self
                .live
                .saturating_sub(frame.occurrences)
                .saturating_sub(frame.carried_occurrences);
        }
    }
}

/// One for the frame plus `occ` of each value bound in it at entry (FR-011).
fn frame_occurrences(values: &[Value]) -> Integer {
    values
        .iter()
        .fold(Integer::one(), |sum, value| sum.add(&value.occ()))
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use crate::body::Transition;
    use crate::closure::{CheckedClosure, RequestRefusal};
    use crate::interp::{env::ClosureEnvironment, FunctionClosure, InterpTask};
    use crate::live_context::LiveContext;
    use crate::result::CallFailure;
    use crate::signature::Signature;
    use core::mem::size_of;
    use filament_exact::accounting_v2::Cursor;
    use filament_semantic_value::catalog::InternalFault;
    use ix_trace_rs::trace;

    struct HostOnlyClosure;

    impl CheckedClosure for HostOnlyClosure {
        type Expression = ();
        type Environment = ();
        type Task = ();

        fn signature(&self, _: &NodeKey) -> Option<Signature> {
            None
        }

        fn root_call_site(&self, _: &NodeKey, _: &dyn CheckedOrigins) -> Option<CheckedOrigin> {
            None
        }

        fn callable_identities(&self) -> impl Iterator<Item = &NodeKey> {
            core::iter::empty()
        }

        fn admit_call(
            &self,
            _: &NodeKey,
            _: &[Value],
            _: &(),
            _: &mut Cursor<'_>,
        ) -> Result<(), CallFailure> {
            Err(InternalFault::new("filament-eval", "layout-probe").into())
        }

        fn admit_request(&self, _: &NodeKey, _: &[Value], _: &()) -> Result<(), RequestRefusal> {
            Err(RequestRefusal::NotAdmitted)
        }

        fn admit_expression(
            &self,
            _: &(),
            _: &[Value],
            _: &(),
            _: &mut Cursor<'_>,
        ) -> Result<(), CallFailure> {
            Err(InternalFault::new("filament-eval", "layout-probe").into())
        }

        fn bind_call(
            &self,
            _: &NodeKey,
            _: Vec<Value>,
            _: &(),
            _: &CheckedOrigin,
        ) -> Result<(), InternalFault> {
            Err(InternalFault::new("filament-eval", "layout-probe"))
        }

        fn bind_expression(
            &self,
            _: &(),
            _: Vec<Value>,
            _: &(),
            _: &CheckedOrigin,
        ) -> Result<(), InternalFault> {
            Err(InternalFault::new("filament-eval", "layout-probe"))
        }

        fn advance(
            &self,
            _: &mut (),
            _: Option<Evaluation>,
            _: &mut LiveContext,
            _: &(),
            _: &mut Cursor<'_>,
            _: &CheckedOrigin,
            _: &ReferenceCursorBounds,
            _: SessionLimits,
            _: &dyn CheckedOrigins,
        ) -> Result<Transition, crate::body::BodyFailure> {
            Err(InternalFault::new("filament-eval", "layout-probe").into())
        }
    }

    #[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
    const INTERPRETER_FRAME: usize = 208;
    #[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
    const HOST_FRAME: usize = 64;
    #[cfg(target_arch = "arm")]
    const INTERPRETER_FRAME: usize = 120;
    #[cfg(target_arch = "arm")]
    const HOST_FRAME: usize = 48;

    #[trace("FR-015-AC-17")]
    #[test]
    fn scheduler_frame_layout_matches_published_targets() {
        type Interpreter = FunctionClosure<'static, ClosureEnvironment>;
        assert_eq!(size_of::<Frame<Interpreter>>(), INTERPRETER_FRAME);
        assert_eq!(size_of::<Frame<HostOnlyClosure>>(), HOST_FRAME);
        assert_eq!(
            size_of::<Frame<Interpreter>>() - size_of::<InterpTask>(),
            if cfg!(target_arch = "arm") { 40 } else { 48 }
        );
    }
}

fn is_completed(evaluation: &Evaluation) -> bool {
    matches!(
        &evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(_))
    )
}

/// A broken scheduler invariant, never a caller-input refusal.
fn fault(invariant: &'static str) -> InternalFault {
    InternalFault::new("filament-eval", invariant)
}
