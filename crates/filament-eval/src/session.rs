// SPDX-License-Identifier: AGPL-3.0-or-later
//! The session and its scheduler: one explicit heap task stack driving
//! interpreted frames and registered host bodies through one transition at a
//! time.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;

use filament_exact::{
    Integer, IntegerArithmetic, LimitKind, Location, NodeKey, Outcome, Stop, StorageLease, Value,
    evaluate_integer_arithmetic,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::location::ExpressionLocation;

use crate::body::{Body, BodyFailure, ChildRequest, Resume, Transition, settle};
use crate::closure::{BindFailure, CheckedClosure, RequestRefusal};
use crate::exec::{Exec, FrameRecord};
use crate::live_context::{LiveContext, live_need};
use crate::registry::Bindings;
use crate::result::{CallFailure, Evaluation, FamilyOutcome};

/// The default live-occurrence limit of a session: 1,048,576, the default of
/// FSL's `evaluation.live_occurrences` setting (FR-011).
pub const DEFAULT_LIVE_OCCURRENCES: u64 = 1_048_576;

/// The bounds a session enforces itself, bound to it for life at `Begin`
/// (FR-011). The caller supplies them; this crate reads no ambient setting.
/// The storage bounds belong to the [`Exec`], not to a session.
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
    /// The frames the enclosing application's body holds open in the transition
    /// that begins this session (FR-012). Use zero for an independent application.
    pub held_frames: u64,
}

impl Default for SessionLimits {
    fn default() -> Self {
        Self {
            live_occurrences: DEFAULT_LIVE_OCCURRENCES,
            held: 0,
            held_frames: 0,
        }
    }
}

/// What the scheduler enters next, before any frame of it exists.
pub(crate) enum Entry<C: CheckedClosure> {
    /// The root call, which `Begin` already validated.
    Root {
        callable: NodeKey,
        arguments: Vec<Value>,
        site: ExpressionLocation,
    },
    /// A body's saved request, validated when it is entered, with the checked
    /// location of its call site when the machine resolved one.
    Request(ChildRequest, Option<Location>),
    /// Evaluate a checked expression root.
    Expression {
        expression: C::Expression,
        parameters: Vec<Value>,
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
    /// This frame's live occurrences, counted while it is on the stack.
    occurrences: u64,
    /// Occurrences opened by this frame inside its transitions and still live.
    carried_occurrences: u64,
    /// The call site that entered the frame, where a stop of a host body is
    /// located.
    site: Option<ExpressionLocation>,
    /// The frame's own storage on the pending budget, released when the frame
    /// is popped or dropped.
    _lease: StorageLease,
}

/// The result of one [`Session::step`].
#[must_use = "dropping a runnable session abandons the application"]
pub enum Progress<'a, 'e, C: CheckedClosure> {
    /// The application is still runnable: step the session again.
    Runnable(Session<'a, 'e, C>),
    /// The application ended, with the evaluation or the call failure. The
    /// session is gone; suspended frames were released without executing
    /// their continuations.
    Terminal(Result<Evaluation, CallFailure>),
}

/// The opaque, live session of one application.
///
/// A session retains its task stack, call frames, lexical bindings, source
/// locations and losses across steps. It is bound for life to the closure and
/// sealed registry it began from, and to its environment and execution
/// context. It cannot be copied or rebound, and [`Self::step`] consumes it, so
/// a session cannot be resumed after a terminal result.
///
/// Dropping a session releases its suspended frames and executes no
/// continuation. It also removes its frames from the execution's frame stack,
/// as does every terminal result.
pub struct Session<'a, 'e, C: CheckedClosure> {
    closure: Arc<C>,
    bindings: Arc<Bindings>,
    environment: &'a C::Environment,
    exec: &'a mut Exec<'e>,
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
    /// The height of the execution's frame stack when this session began.
    base: usize,
}

impl<C: CheckedClosure> Drop for Session<'_, '_, C> {
    fn drop(&mut self) {
        self.exec.truncate_frames(self.base);
    }
}

impl<'a, 'e, C: CheckedClosure> Session<'a, 'e, C> {
    pub(crate) fn new(
        closure: Arc<C>,
        bindings: Arc<Bindings>,
        entry: Entry<C>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        exec: &'a mut Exec<'e>,
    ) -> Self {
        let base = exec.frame_height();
        exec.set_top_carried(limits.held_frames);
        Self {
            closure,
            bindings,
            environment,
            exec,
            entry: Some(entry),
            frames: Vec::new(),
            limits,
            live: limits.held,
            peak: limits.held,
            base,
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
    /// continuation, pushing or popping a frame and delivering a child are not
    /// dispatches; a dispatch is one node step of an interpreted body or one
    /// resume of a host body (FR-020).
    pub fn step(mut self) -> Progress<'a, 'e, C> {
        match self.transition() {
            Ok(None) => Progress::Runnable(self),
            Ok(Some(mut evaluation)) => {
                evaluation.peak_live_occurrences = self.peak;
                Progress::Terminal(Ok(evaluation))
            }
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
            }
        }
    }

    fn transition(&mut self) -> Result<Option<Evaluation>, CallFailure> {
        if let Some(entry) = self.entry.take() {
            return self.enter(entry);
        }
        let live = self.live;
        let limit = self.limits.live_occurrences;
        let Some(top) = self.frames.len().checked_sub(1) else {
            return Err(fault("session-without-frame").into());
        };
        let index = self.base + top;
        let carried_frames = self.exec.carried(index);
        let Some(frame) = self.frames.last_mut() else {
            return Err(fault("session-without-frame").into());
        };
        let mut context =
            LiveContext::for_transition(live, limit, carried_frames, frame.carried_occurrences);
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
                self.closure
                    .advance(task, delivered, &mut context, self.environment, self.exec)?
            }
            Engine::Host(body) => match self.exec.begin_dispatch() {
                Ok(step) => {
                    let next = body.resume(input, &mut context, self.exec)?;
                    // A nested session inside the resume advanced the counter;
                    // a stop the body raises itself belongs to this resume.
                    self.exec.set_current_step(step);
                    next
                }
                // A stopped child unwinds through its callers unchanged: the
                // first stop keeps its record.
                Err(_) if matches!(&input, Resume::Child(child) if !is_completed(child)) => {
                    match input {
                        Resume::Child(child) => Transition::Done(*child),
                        _ => {
                            return Err(CallFailure::Fault(InternalFault::new(
                                "filament-eval",
                                "unwinding-input-changed",
                            )));
                        }
                    }
                }
                Err(stop) => {
                    let site = self.exec.innermost_site();
                    Transition::Done(located(self.exec, stop, frame.site.clone(), site))
                }
            },
        };
        self.live = context.live();
        self.peak = self.peak.max(context.peak());
        self.exec.set_carried(index, context.open_frames());
        frame.carried_occurrences = context.open_occurrences();
        let call_site = self.exec.take_call_site();
        match transition {
            Transition::Continue => {}
            Transition::Call(request) => {
                // The request is saved; the next transition validates and
                // pushes the callee.
                self.entry = Some(Entry::Request(request, call_site));
            }
            Transition::Done(mut evaluation) => {
                if evaluation.stop.is_none() {
                    let stop = match &evaluation.outcome {
                        FamilyOutcome::Evaluated(Outcome::Stopped(stop)) => Some(stop.clone()),
                        _ => None,
                    };
                    if let Some(stop) = stop {
                        // The frames the body held open when its stop arose, not
                        // those it closed before returning.
                        self.exec.set_carried(index, context.frames_at_stop());
                        let site = self.exec.innermost_site();
                        evaluation.stop = self.exec.stop_record(stop, site).map(Box::new);
                    }
                }
                if is_live_occurrence_stop(&evaluation) {
                    // FR-013 item 9: the stop ends the application, with the
                    // frames above the selected frame counted in its depth.
                    evaluation.peak_live_occurrences = self.peak;
                    return Ok(Some(evaluation));
                }
                self.pop();
                match self.frames.last_mut() {
                    Some(caller) => {
                        evaluation.peak_live_occurrences = self.peak;
                        caller.input = Resume::Child(Box::new(evaluation));
                    }
                    None => return Ok(Some(evaluation)),
                }
            }
        }
        Ok(None)
    }

    /// Enter an application: validate, test its frame against the
    /// live-occurrence limit, bind and push its frame, in that order. Entering
    /// is not a dispatch: the callee's first dispatch polls cancellation.
    fn enter(&mut self, entry: Entry<C>) -> Result<Option<Evaluation>, CallFailure> {
        match entry {
            Entry::Root {
                callable,
                arguments,
                site,
            } => self.enter_call(callable, arguments, Some(site), None),
            Entry::Request(
                ChildRequest {
                    callee,
                    arguments,
                    site,
                },
                site_location,
            ) => {
                // The caller's own input was admitted at `Begin`, so a request
                // that fails admission is a broken body, not an input refusal.
                match self
                    .closure
                    .admit_request(&callee, &arguments, self.environment, self.exec)
                {
                    Ok(()) => {}
                    Err(RequestRefusal::NotAdmitted) => {
                        return Err(fault("child-request-not-admitted").into());
                    }
                    Err(RequestRefusal::Environment(failure)) => {
                        return Err(BodyFailure::FsvEnvironment { failure }.into());
                    }
                    Err(RequestRefusal::Stopped { stop }) => {
                        return match settle(stop) {
                            Ok(stop) => {
                                Ok(Some(located(self.exec, stop, Some(site), site_location)))
                            }
                            Err(failure) => Err(failure.into()),
                        };
                    }
                }
                self.enter_call(callee, arguments, Some(site), site_location)
            }
            Entry::Expression {
                expression,
                parameters,
            } => {
                // An expression root makes no call, so its frame is counted
                // but not tested; each call it reaches is tested with it
                // included. A count past `u64::MAX` saturates there, which
                // still exceeds every limit at the first call.
                let occurrences = match frame_occurrences(self.exec, &parameters) {
                    Ok(occurrences) => occurrences.to_u64().unwrap_or(u64::MAX),
                    Err(stop) => return self.entry_stop(stop, None, None),
                };
                let lease = match self.exec.pending().reserve(frame_bytes::<C>(0)) {
                    Ok(lease) => lease,
                    Err(stop) => return self.entry_stop(stop, None, None),
                };
                let task = match self.closure.bind_expression(
                    &expression,
                    parameters,
                    self.environment,
                    self.exec,
                ) {
                    Ok(task) => task,
                    Err(BindFailure::Stopped(stop)) => return self.entry_stop(stop, None, None),
                    Err(BindFailure::Fault(fault)) => return Err(fault.into()),
                };
                self.push(
                    Frame {
                        engine: Engine::Interpreted(task),
                        input: Resume::Again,
                        occurrences,
                        carried_occurrences: 0,
                        site: None,
                        _lease: lease,
                    },
                    FrameRecord {
                        callee: None,
                        site: None,
                    },
                );
                Ok(None)
            }
        }
    }

    /// Test the frame of an admitted application against the live-occurrence
    /// limit, then bind and push it: a registered host body when `callable`
    /// has one, otherwise the closure's interpreted body.
    fn enter_call(
        &mut self,
        callable: NodeKey,
        arguments: Vec<Value>,
        site: Option<ExpressionLocation>,
        site_location: Option<Location>,
    ) -> Result<Option<Evaluation>, CallFailure> {
        let needed = match frame_occurrences(self.exec, &arguments) {
            Ok(needed) => needed,
            Err(stop) => return self.entry_stop(stop, site, site_location),
        };
        let Some(occurrences) = self.admit_frame(&needed) else {
            let stop = Stop::ValueLimit {
                limit: LimitKind::LiveOccurrences,
                bound: self.limits.live_occurrences,
                needed: live_need(self.live, &needed),
            };
            return Ok(Some(located(self.exec, stop, site, site_location)));
        };
        let record = FrameRecord {
            callee: Some(callable.clone()),
            site: site_location.clone(),
        };
        let frame = match self.bindings.get(&callable) {
            Some(factory) => {
                let lease = match self
                    .exec
                    .pending()
                    .reserve(frame_bytes::<C>(arguments.len()))
                {
                    Ok(lease) => lease,
                    Err(stop) => return self.entry_stop(stop, site, site_location),
                };
                Frame {
                    engine: Engine::Host(factory.begin()),
                    input: Resume::Start(arguments),
                    occurrences,
                    carried_occurrences: 0,
                    site,
                    _lease: lease,
                }
            }
            None => {
                let lease = match self.exec.pending().reserve(frame_bytes::<C>(0)) {
                    Ok(lease) => lease,
                    Err(stop) => return self.entry_stop(stop, site, site_location),
                };
                Frame {
                    engine: Engine::Interpreted(self.closure.bind_call(
                        &callable,
                        arguments,
                        self.environment,
                    )?),
                    input: Resume::Again,
                    occurrences,
                    carried_occurrences: 0,
                    site,
                    _lease: lease,
                }
            }
        };
        self.push(frame, record);
        Ok(None)
    }

    /// End the application with a stop raised while entering a call.
    fn entry_stop(
        &mut self,
        stop: Stop,
        site: Option<ExpressionLocation>,
        site_location: Option<Location>,
    ) -> Result<Option<Evaluation>, CallFailure> {
        let stop = settle(stop)?;
        Ok(Some(located(self.exec, stop, site, site_location)))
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
    fn push(&mut self, frame: Frame<C>, record: FrameRecord) {
        self.live = self.live.saturating_add(frame.occurrences);
        self.peak = self.peak.max(self.live);
        self.frames.push(frame);
        self.exec.push_frame(record);
    }

    /// Pop the top frame, removing its occurrences from the live count. The
    /// live count is the sum of the pushed frames, so it never saturates.
    fn pop(&mut self) {
        if let Some(frame) = self.frames.pop() {
            self.live = self
                .live
                .saturating_sub(frame.occurrences)
                .saturating_sub(frame.carried_occurrences);
            self.exec.pop_frame();
        }
    }
}

/// The bytes a frame holds on the pending budget: the frame itself and, for a
/// host body, its starting arguments.
fn frame_bytes<C: CheckedClosure>(arguments: usize) -> u64 {
    let bytes = mem::size_of::<Frame<C>>()
        .saturating_add(arguments.saturating_mul(mem::size_of::<Value>()));
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// The evaluation of a stop raised in the innermost frame, located at
/// `location` and carrying the execution's stop record.
fn located(
    exec: &Exec<'_>,
    stop: Stop,
    site: Option<ExpressionLocation>,
    location: Option<Location>,
) -> Evaluation {
    let stop_record = exec.stop_record(stop.clone(), location).map(Box::new);
    Evaluation {
        outcome: FamilyOutcome::Evaluated(Outcome::Stopped(stop)),
        location: site,
        losses: Vec::new(),
        stop: stop_record,
        peak_live_occurrences: 0,
    }
}

/// One for the frame plus `occ` of each value bound in it at entry (FR-011).
fn frame_occurrences(exec: &Exec<'_>, values: &[Value]) -> Result<Integer, Stop> {
    values.iter().try_fold(Integer::one(), |sum, value| {
        let occurrences = value.occ(exec.entry_bounds(), exec.builder())?;
        let total = evaluate_integer_arithmetic(
            IntegerArithmetic::Add(&sum, &occurrences),
            None,
            exec.entry_bounds(),
            exec.builder(),
        );
        match total {
            Outcome::Completed(total) => Ok(total),
            Outcome::Stopped(stop) => Err(stop),
        }
    })
}

fn is_completed(evaluation: &Evaluation) -> bool {
    matches!(
        &evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(_))
    )
}

fn is_live_occurrence_stop(evaluation: &Evaluation) -> bool {
    matches!(
        &evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::LiveOccurrences,
            ..
        }))
    )
}

/// A broken scheduler invariant, never a caller-input refusal.
fn fault(invariant: &'static str) -> InternalFault {
    InternalFault::new("filament-eval", invariant)
}
