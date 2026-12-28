// SPDX-License-Identifier: AGPL-3.0-or-later
//! The execution context (FR-020): the one value every evaluation entry takes
//! in place of a meter.
//!
//! An [`Exec`] holds the immutable [`Bounds`], the two storage budgets, the
//! origin tables that locate a stop, the execution's one step counter and the
//! stack of frame records. The root caller builds it once; a nested session
//! begun by a host body reborrows the same value, so the counter, the budgets
//! and the frame stack are each owned exactly once.

use alloc::vec::Vec;
use core::num::NonZeroU64;

use filament_exact::{
    evaluate_integer_arithmetic, Bounds, CallFrame, Cancel, CancelCause, Integer,
    IntegerArithmetic, IntegerInterval, Location, NodeKey, Outcome, PhysicalStop, Stop,
    StopRecord as CanonicalStop, StorageBudget, StorageClass,
};

use crate::origins::CheckedOrigins;
use crate::result::FamilyOutcome;

/// How many of the innermost frames a stop record lists.
pub const MAX_STACK_FRAMES: usize = 128;

/// The byte bounds of the two storage owners an execution reserves against.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct StorageLimits {
    /// Live bytes of suspended frames, pending operands and loss lists.
    pub pending_bytes: u64,
    /// Live bytes of the kernel's construction buffers and the values it
    /// builds for this execution.
    pub builder_bytes: u64,
}

impl Default for StorageLimits {
    fn default() -> Self {
        Self {
            pending_bytes: 256 * 1024 * 1024,
            builder_bytes: 256 * 1024 * 1024,
        }
    }
}

/// A request to stop before dispatch `step`, reporting `cause` exactly as a
/// cancellation observed at that dispatch would. It reproduces a recorded
/// stop on the same build and never touches the caller's cancellation handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StopAtStep {
    /// The dispatch to stop before, numbered from 1.
    pub step: NonZeroU64,
    /// The cancellation cause to report.
    pub cause: CancelCause,
}

/// One call frame of the execution's frame stack, as a stop reports it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameRecord {
    /// The called function, or `None` for an expression root's frame.
    pub callee: Option<NodeKey>,
    /// The checked call site that entered the frame, or `None` for the root
    /// call, a host body's call and a site the origin tables do not resolve.
    pub site: Option<Location>,
}

/// Where and when a non-completed evaluation stopped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StopRecord {
    /// Catalog identity retained at a reached checked operation when the
    /// native diagnostic requires it.
    pub operation: Option<&'static str>,
    /// The checked location of the node of the stopped dispatch, or `None`
    /// when the origin tables do not resolve it.
    pub location: Option<Location>,
    /// The innermost [`MAX_STACK_FRAMES`] frames, innermost first.
    pub frames: Vec<FrameRecord>,
    /// The number of call frames open above the selected application's own
    /// frame when the stop arose (FR-012), counting the outer frames of an
    /// enclosing execution.
    pub depth: u32,
    /// The number of the dispatch the stop belongs to; only a root
    /// live-occurrence denial, which precedes every dispatch, reports 0.
    /// Diagnostic only: it is read to replay one recorded
    /// stop on the same build and for nothing else.
    pub steps: u64,
    /// The FR-286 canonical record of a bound, deadline or cancellation stop;
    /// `None` for a semantic refusal, a physical failure and a family result,
    /// which have no FR-286 cause.
    pub canonical: Option<CanonicalStop>,
}

#[derive(Debug)]
struct FrameEntry {
    record: FrameRecord,
    /// Frames the body of this frame holds open inside its transitions.
    carried: u64,
}

/// The execution's step counter.
#[derive(Debug)]
struct Steps {
    /// The number the next dispatch takes.
    next: u64,
    /// The number of the dispatch in progress or last taken; 0 before any.
    current: u64,
    stop_at: Option<StopAtStep>,
}

/// The execution context. See the module documentation.
pub struct Exec<'e> {
    bounds: &'e Bounds,
    /// The same limits under a handle that is never tripped: the bounds of the
    /// work between dispatches (entering a call), where cancellation is not
    /// observed. The next dispatch's poll observes it.
    entry: Bounds,
    origins: &'e dyn CheckedOrigins,
    builder: StorageBudget,
    pending: StorageBudget,
    steps: Steps,
    frames: Vec<FrameEntry>,
    /// The checked location of the call the machine yielded last, taken by
    /// the session that enters the callee.
    call_site: Option<Location>,
}

impl<'e> Exec<'e> {
    /// A context over `bounds` whose stops are located through `origins`,
    /// with the two storage owners bounded by `storage`.
    #[must_use]
    pub fn new(
        bounds: &'e Bounds,
        origins: &'e dyn CheckedOrigins,
        storage: StorageLimits,
    ) -> Self {
        Self {
            bounds,
            entry: Bounds::new(*bounds.limits(), Cancel::new()),
            origins,
            builder: StorageBudget::new(StorageClass::Builder, storage.builder_bytes),
            pending: StorageBudget::new(StorageClass::Pending, storage.pending_bytes),
            steps: Steps {
                next: 1,
                current: 0,
                stop_at: None,
            },
            frames: Vec::new(),
            call_site: None,
        }
    }

    /// Create an execution context that charges both builder and pending
    /// storage to the caller's one live byte owner.
    ///
    /// `StorageBudget` clones share their ledger, so the evaluator and any
    /// other execution context built from a clone of `storage` contend for
    /// the same bound. This constructor does not create a storage budget.
    #[must_use]
    pub fn new_with_storage(
        bounds: &'e Bounds,
        origins: &'e dyn CheckedOrigins,
        storage: StorageBudget,
    ) -> Self {
        Self {
            bounds,
            entry: Bounds::new(*bounds.limits(), Cancel::new()),
            origins,
            builder: storage.clone(),
            pending: storage,
            steps: Steps {
                next: 1,
                current: 0,
                stop_at: None,
            },
            frames: Vec::new(),
            call_site: None,
        }
    }

    /// Stop before the dispatch `stop_at` names, as a cancellation observed
    /// there would.
    #[must_use]
    pub const fn stopping_at(mut self, stop_at: StopAtStep) -> Self {
        self.steps.stop_at = Some(stop_at);
        self
    }

    /// The immutable value limits and cancellation handle.
    #[must_use]
    pub const fn bounds(&self) -> &'e Bounds {
        self.bounds
    }

    /// The budget kernel entries reserve construction storage from.
    #[must_use]
    pub const fn builder(&self) -> &StorageBudget {
        &self.builder
    }

    /// The budget of suspended frames, pending operands and loss lists.
    #[must_use]
    pub const fn pending(&self) -> &StorageBudget {
        &self.pending
    }

    /// `left + right` through the kernel's bounded entry, admitted into
    /// `domain` when there is one. `right` zero retains `left` into `domain`.
    pub(crate) fn add(
        &self,
        left: &Integer,
        right: &Integer,
        domain: Option<&IntegerInterval>,
    ) -> Outcome<Integer> {
        evaluate_integer_arithmetic(
            IntegerArithmetic::Add(left, right),
            domain,
            self.bounds,
            &self.builder,
        )
    }

    /// The bounds of the work between dispatches: the limits of [`Self::bounds`]
    /// without its cancellation handle (see the field).
    pub(crate) const fn entry_bounds(&self) -> &Bounds {
        &self.entry
    }

    pub(crate) const fn origins(&self) -> &'e dyn CheckedOrigins {
        self.origins
    }

    /// Begin the next dispatch and return its number: take it, stop at it when
    /// a [`StopAtStep`] names it, then poll cancellation. Either stop is
    /// reported before any effect of the dispatch.
    ///
    /// Numbers start at 1 and advance by one per call, including a call that
    /// stops. The count is diagnostic only (it is read to replay one recorded
    /// stop on the same build and for nothing else) and no decision of an
    /// evaluation depends on its value.
    ///
    /// # Errors
    ///
    /// [`Stop::Cancelled`] with the [`StopAtStep`] cause when it names this
    /// dispatch, else the stop the cancellation poll observes.
    pub fn begin_dispatch(&mut self) -> Result<u64, Stop> {
        let step = self.steps.next;
        self.steps.next = step.saturating_add(1);
        self.steps.current = step;
        if let Some(at) = self.steps.stop_at {
            if at.step.get() == step {
                return Err(Stop::Cancelled { cause: at.cause });
            }
        }
        self.bounds.poll()?;
        Ok(step)
    }

    /// Push the frame of a call a host evaluator loop enters. Every push is
    /// matched by one [`Self::pop_frame`] when the call returns, so
    /// [`Self::stop_record`] lists the host's frames with the machine's.
    pub fn push_frame(&mut self, record: FrameRecord) {
        self.frames.push(FrameEntry { record, carried: 0 });
    }

    /// Pop the innermost frame, the counterpart of [`Self::push_frame`].
    pub fn pop_frame(&mut self) {
        self.frames.pop();
    }

    /// Make `step` the dispatch stops are attributed to again.
    ///
    /// A stop raised while dispatch `n` runs is attributed to `n` (FR-020
    /// item 3). A nested evaluation run on this `Exec` between dispatches
    /// takes dispatch numbers of its own and leaves the counter at its last
    /// one, so the host restores the number of its own dispatch with this
    /// call once the nested evaluation returns; otherwise a later stop of the
    /// host is attributed to the nested evaluation's dispatch and does not
    /// replay. Restoring does not move the number the next dispatch takes.
    pub fn set_current_step(&mut self, step: u64) {
        self.steps.current = step;
    }

    /// The number of frames on the stack; a host loop reads it to check that
    /// its pushes and pops balance.
    #[must_use]
    pub fn frame_height(&self) -> usize {
        self.frames.len()
    }

    pub(crate) fn truncate_frames(&mut self, height: usize) {
        self.frames.truncate(height);
    }

    /// Record the frames the frame at stack `index` holds open.
    pub(crate) fn set_carried(&mut self, index: usize, carried: u64) {
        if let Some(entry) = self.frames.get_mut(index) {
            entry.carried = carried;
        }
    }

    /// Record the frames the innermost frame holds open, as a nested session
    /// begins inside its transition.
    pub(crate) fn set_top_carried(&mut self, carried: u64) {
        if let Some(entry) = self.frames.last_mut() {
            entry.carried = carried;
        }
    }

    pub(crate) fn carried(&self, index: usize) -> u64 {
        self.frames.get(index).map_or(0, |entry| entry.carried)
    }

    pub(crate) fn set_call_site(&mut self, site: Option<Location>) {
        self.call_site = site;
    }

    pub(crate) fn take_call_site(&mut self) -> Option<Location> {
        self.call_site.take()
    }

    /// The call site of the innermost frame.
    pub(crate) fn innermost_site(&self) -> Option<Location> {
        self.frames
            .last()
            .and_then(|entry| entry.record.site.clone())
    }

    /// The record of a stop arising now in the innermost frame, located at
    /// `location`: the frames pushed so far, innermost first, and the number
    /// of the dispatch the stop is attributed to: the last one begun, or the
    /// one last restored with [`Self::set_current_step`] (0 before any).
    ///
    /// When `stop` is a bound, deadline or cancellation stop the record also
    /// carries its FR-286 canonical record (cause, setting, bound, needed,
    /// location, call stack outermost first, dispatch). A semantic refusal, a
    /// physical failure, a family result and `None` have none.
    #[must_use]
    pub fn stop_record(&self, stop: Option<&Stop>, location: Option<Location>) -> StopRecord {
        let open = self
            .frames
            .iter()
            .fold(0_u64, |total, entry| total.saturating_add(entry.carried));
        let depth = open.saturating_add(self.frames.len().saturating_sub(1) as u64);
        let canonical = stop.and_then(|stop| self.canonical_record(stop, location.clone()));
        StopRecord {
            operation: None,
            location,
            frames: self
                .frames
                .iter()
                .rev()
                .take(MAX_STACK_FRAMES)
                .map(|entry| entry.record.clone())
                .collect(),
            depth: u32::try_from(depth).unwrap_or(u32::MAX),
            steps: self.steps.current,
            canonical,
        }
    }

    /// Callee names render under the never-tripped entry bounds and a storage
    /// owner of their own, so a stop that tripped the cancellation handle or
    /// exhausted the builder still names every frame.
    fn canonical_record(&self, stop: &Stop, location: Option<Location>) -> Option<CanonicalStop> {
        let mut canonical = common_kernel_stop(stop)?;
        let names = StorageBudget::new(StorageClass::Workspace, u64::MAX / 2);
        let first = self.frames.len().saturating_sub(MAX_STACK_FRAMES);
        canonical.location = location;
        canonical.call_stack = self.frames[first..]
            .iter()
            .map(|entry| CallFrame {
                callee: entry.record.callee.as_ref().map_or_else(
                    || "<expression>".into(),
                    |callee| {
                        callee.to_identity_text(&self.entry, &names).map_or_else(
                            |_| "<unrendered-frame>".into(),
                            |text| text.as_str().into(),
                        )
                    },
                ),
                location: entry.record.site.clone(),
            })
            .collect();
        canonical.steps = Some(self.steps.current);
        Some(canonical)
    }
}

/// The portable part of the native stop, before an evaluator adds origin and dispatch.
pub(crate) fn common_kernel_stop(stop: &Stop) -> Option<CanonicalStop> {
    let storage_setting = match stop {
        Stop::Physical(PhysicalStop::WorkspaceLimit {
            class: StorageClass::Builder,
            ..
        }) => "storage.builder_bytes",
        Stop::Semantic(_)
        | Stop::Physical(PhysicalStop::Allocation { .. } | PhysicalStop::Capacity { .. }) => {
            return None;
        }
        _ => "storage.session_bytes",
    };
    CanonicalStop::from_kernel(stop.clone(), storage_setting).ok()
}

/// The kernel stop an outcome ended in, when it ended in one.
pub(crate) const fn kernel_stop<T>(outcome: &FamilyOutcome<T>) -> Option<&Stop> {
    match outcome {
        FamilyOutcome::Evaluated(Outcome::Stopped(stop)) => Some(stop),
        _ => None,
    }
}
