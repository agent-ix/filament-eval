// SPDX-License-Identifier: AGPL-3.0-or-later
//! The resumable body contract: how a registered host body, and an
//! interpreted frame, run one finite transition at a time and hand every
//! nested application to the scheduler.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::any::{Any, TypeId};
use core::mem::size_of;

use filament_exact::accounting_v2::{Cursor, EventDescriptor};
use filament_exact::{Cancel, CancelCause, Location, NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{EnvironmentFailure, EnvironmentLimitKind};
use filament_semantic_value::loss::LocatedLoss;

use crate::accounting::AccountingStop;
use crate::closure::ReferenceCursorBounds;
use crate::origins::{CheckedOrigin, CheckedOrigins};
use crate::result::Evaluation;
use crate::{LiveContext, SessionLimits};

/// A failure returned by a checked body while it is producing one transition.
///
/// FSV environment failures remain distinct from faults in the body's own
/// invariants. The cancellation snapshot is populated only for a `WorkUnits`
/// limit and only when the exact cancellation handle used by that FSV
/// operation reports that a charge saw its cancellation.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum BodyFailure {
    /// Type-environment construction or membership failed in FSV.
    #[error("FSV type environment failed: {failure:?}")]
    FsvEnvironment {
        /// The unchanged FSV failure and its full payload.
        failure: EnvironmentFailure,
        /// The exact cancellation observed by the FSV operation, if any.
        cancellation: Option<CancelCause>,
    },
    /// An Exact operation could not reserve its requested temporary bytes.
    #[error("Exact operation could not reserve {requested} bytes")]
    Allocation {
        /// Requested allocation size, preserved for diagnostics.
        requested: usize,
    },
    /// An Exact operation could not represent its identity-copy count or layout.
    #[error("Exact operation could not represent capacity of {requested} bytes")]
    Capacity {
        /// Requested byte capacity, preserved for diagnostics.
        requested: usize,
    },
    /// A genuine invariant fault in the body implementation.
    #[error("internal fault in {}: {}", .0.stage(), .0.invariant())]
    Fault(InternalFault),
}

impl BodyFailure {
    /// Preserve a FSV failure and snapshot cancellation from the same handle
    /// used by the failed operation. Cancellation is meaningful only when a
    /// `WorkUnits` limit was reached; other limit kinds and failure variants
    /// carry no cancellation cause.
    #[must_use]
    pub fn fsv_environment(failure: EnvironmentFailure, cancel: Option<&Cancel>) -> Self {
        let cancellation = match &failure {
            EnvironmentFailure::Limit(limit) if limit.kind() == EnvironmentLimitKind::WorkUnits => {
                cancel.and_then(Cancel::tripped)
            }
            EnvironmentFailure::Limit(_)
            | EnvironmentFailure::Refused(_)
            | EnvironmentFailure::Allocation(_)
            | EnvironmentFailure::Capacity(_) => None,
        };
        Self::FsvEnvironment {
            failure,
            cancellation,
        }
    }
}

impl From<InternalFault> for BodyFailure {
    fn from(fault: InternalFault) -> Self {
        Self::Fault(fault)
    }
}

/// A body's request that the scheduler apply a callee.
///
/// The requesting body is suspended with its saved state as the continuation.
/// The scheduler validates the request, grants `function.call`, runs the
/// callee, and delivers the callee's [`Evaluation`] to that body as
/// [`Resume::Child`] exactly once.
#[derive(Clone, Debug)]
pub struct ChildRequest {
    /// The exact admitted callee, by its kernel node key.
    pub callee: NodeKey,
    /// The completed arguments, in declared parameter order.
    pub arguments: Vec<Value>,
    /// The call site, where a denied grant for this application is located.
    pub site: Location,
}

/// What a body is resumed with.
#[derive(Debug)]
pub enum Resume {
    /// The first resume of a registered host body: the completed arguments
    /// the scheduler admitted for its call.
    Start(Vec<Value>),
    /// The body yielded with [`Transition::Continue`] and is scheduled
    /// again with nothing new to deliver.
    Again,
    /// The matching child's evaluation, delivered once.
    Child(Box<Evaluation>),
}

/// What one finite body transition decided. The body has committed its state
/// before returning this.
#[derive(Debug)]
pub enum Transition {
    /// Still runnable: a scheduling boundary. It is not an outcome, a value or
    /// a charge point.
    Continue,
    /// Apply a callee and resume this body with its evaluation.
    Call(ChildRequest),
    /// This body's application is complete.
    Done(Evaluation),
    /// The accounting stream stopped. Release suspended frames without
    /// executing any further continuation or delivering a partial value.
    Stopped(Box<AccountingStop>),
}

/// The source from which the adapter derives a retained allocation bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundBasis {
    /// A fixed allocation count derived from the concrete representation
    /// and the checked plan's reference cursor.
    FixedLayout,
    /// Storage attributed to existing paid span, visit and call events,
    /// including attributed storage transferred from a completed child.
    PaidGrants {
        /// Maximum retained entries per attributed grant, including spare
        /// capacity and reallocating overlap.
        entries_per_grant: usize,
    },
}

/// One retained allocation's proven capacity and concrete element layout.
/// Capacity includes unused entries and overlapping growth allocations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackingBound {
    entries: usize,
    entry_bytes: usize,
    basis: BoundBasis,
}

impl BackingBound {
    /// Describe an allocation using its actual element type and the capacity
    /// proved for the named source. The adapter must demonstrate this bound
    /// over all of its reachable continuations as part of qualification.
    /// For `PaidGrants`, `entries` must be zero; the per-grant coefficient
    /// is the bound instead of an absolute allocation count.
    pub const fn array<T>(entries: usize, basis: BoundBasis) -> Self {
        Self {
            entries,
            entry_bytes: size_of::<T>(),
            basis,
        }
    }

    /// Absolute bytes, excluding grant-attributed backing.
    pub const fn fixed_bytes(self) -> Option<usize> {
        match self.basis {
            BoundBasis::FixedLayout if self.entries == 0 || self.entry_bytes != 0 => {
                self.entries.checked_mul(self.entry_bytes)
            }
            BoundBasis::PaidGrants { entries_per_grant }
                if self.entries == 0 && entries_per_grant != 0 && self.entry_bytes != 0 =>
            {
                Some(0)
            }
            _ => None,
        }
    }

    /// Physical bytes per attributed paid grant. The W limit is not
    /// multiplied into the fixed reservation.
    pub fn bytes_per_grant(self) -> Option<usize> {
        self.fixed_bytes()?;
        match self.basis {
            BoundBasis::FixedLayout => Some(0),
            BoundBasis::PaidGrants { entries_per_grant } => {
                entries_per_grant.checked_mul(self.entry_bytes)
            }
        }
    }

    const fn has_entries(self) -> bool {
        match self.basis {
            BoundBasis::FixedLayout => self.entries != 0,
            BoundBasis::PaidGrants { entries_per_grant } => entries_per_grant != 0,
        }
    }
}

/// The derived heap bound H. Each category accounts for its own retained
/// backing, including excess capacity and transient growth overlap. Payload
/// and slots attributed to separately admitted storage are excluded here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeapBound {
    /// All work-stack backing retained across suspension.
    pub work_stack: BackingBound,
    /// Value-stack backing beyond entries already covered by a paid span or
    /// live occurrence, including spare capacity and growth overlap.
    pub value_stack_extra: BackingBound,
    /// All loss-stack backing not attributed to another admitted payload.
    pub loss_stack: BackingBound,
    /// Additional owned allocations, such as boxed state, anchors, captured
    /// backing and spare slots. Shared admitted input backing is excluded.
    pub retained: Vec<BackingBound>,
    /// Owned backing of a pending child evaluation, throughout delivery.
    /// The scheduler accounts for the evaluation's boxed inline payload
    /// separately at the actual target size.
    pub pending_child_backing: Vec<BackingBound>,
}

impl HeapBound {
    /// Sum fixed backing and the pending child's inline box. Grant-dependent
    /// backing contributes only to the separate per-grant coefficient.
    pub fn fixed_bytes(&self) -> Option<usize> {
        let stack_bytes = self
            .work_stack
            .fixed_bytes()?
            .checked_add(self.value_stack_extra.fixed_bytes()?)?
            .checked_add(self.loss_stack.fixed_bytes()?)?;
        self.retained
            .iter()
            .chain(&self.pending_child_backing)
            .try_fold(
                stack_bytes.checked_add(size_of::<Evaluation>())?,
                |total, bound| total.checked_add(bound.fixed_bytes()?),
            )
    }

    /// Combine the physical byte coefficients without multiplying by W.
    pub fn bytes_per_grant(&self) -> Option<usize> {
        [self.work_stack, self.value_stack_extra, self.loss_stack]
            .iter()
            .chain(&self.retained)
            .chain(&self.pending_child_backing)
            .try_fold(0usize, |total, bound| {
                total.checked_add(bound.bytes_per_grant()?)
            })
    }
}

/// An adapter's declaration of the continuation retained across suspension.
/// The registry compares it against an independently qualified declaration
/// for the same checked plan and concrete adapter before using it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContinuationFootprint {
    /// Physical inline bytes for the concrete task or host body.
    pub continuation_bytes: usize,
    /// Proven allocation bounds giving the owned heap allowance H.
    pub heap: HeapBound,
    /// Maximum checked work entries retained by the continuation.
    pub work_items: usize,
    /// Maximum pending call arguments.
    pub pending_arity: usize,
    /// Total declared binding slots, including empty slots and every distinct
    /// retained binding array. Excess capacity and growth overlap belong to H.
    pub binding_slots: usize,
}

impl ContinuationFootprint {
    /// Check component bounds against the independently measured work entry
    /// layout, together with the concrete Value and LocatedLoss layouts.
    pub(crate) fn layout_matches(&self, work_entry_bytes: usize) -> bool {
        self.work_items <= self.heap.work_stack.entries
            && (!self.heap.work_stack.has_entries()
                || self.heap.work_stack.entry_bytes == work_entry_bytes)
            && (!self.heap.loss_stack.has_entries()
                || self.heap.loss_stack.entry_bytes == size_of::<LocatedLoss>())
            && (!self.heap.value_stack_extra.has_entries()
                || self.heap.value_stack_extra.entry_bytes == size_of::<Value>())
            && self.pending_arity.checked_mul(size_of::<Value>()).is_some()
            && self
                .binding_slots
                .checked_mul(size_of::<Option<Value>>())
                .is_some()
            && self
                .heap
                .fixed_bytes()
                .and_then(|heap| heap.checked_add(self.continuation_bytes))
                .is_some()
            && self.heap.bytes_per_grant().is_some()
    }
}

/// Facts established by the registry owner's independent qualification
/// authority. Constructors measure the actual Rust type layouts. The body
/// cannot authorize itself by returning one of these as its declaration.
pub struct QualifiedContinuation {
    footprint: ContinuationFootprint,
    work_entry_bytes: usize,
    adapter_type: TypeId,
    limits: crate::SessionLimits,
    host: Option<(TypeId, TypeId, usize)>,
}

impl QualifiedContinuation {
    /// Qualify an interpreted continuation using the actual work-entry type
    /// after deriving its bounds from the admitted plan.
    pub fn interpreted<T: 'static, W>(
        footprint: ContinuationFootprint,
        limits: crate::SessionLimits,
    ) -> Self {
        Self {
            footprint,
            work_entry_bytes: size_of::<W>(),
            adapter_type: TypeId::of::<T>(),
            limits,
            host: None,
        }
    }

    /// Qualify a host using its actual boxed body type and work-entry type
    /// after checking the factory's reachable continuation allocations.
    pub fn host<F: BodyFactory, B: Body, W: 'static>(
        footprint: ContinuationFootprint,
        limits: crate::SessionLimits,
    ) -> Self {
        Self {
            footprint,
            work_entry_bytes: size_of::<W>(),
            adapter_type: TypeId::of::<B>(),
            limits,
            host: Some((TypeId::of::<F>(), TypeId::of::<B>(), size_of::<B>())),
        }
    }

    /// Check the adapter's declaration against the independently derived facts.
    pub(crate) fn matches(
        &self,
        declared: &ContinuationFootprint,
        factory: Option<&dyn BodyFactory>,
        adapter_type: TypeId,
        limits: crate::SessionLimits,
    ) -> bool {
        self.footprint == *declared
            && self.limits == limits
            && declared.layout_matches(self.work_entry_bytes)
            && match (self.host, factory) {
                (Some((factory_type, body_type, inline)), Some(factory)) => {
                    self.adapter_type == body_type
                        && factory.type_id() == factory_type
                        && inline == declared.continuation_bytes
                }
                (None, None) => self.adapter_type == adapter_type,
                _ => false,
            }
    }

    /// Check that a factory constructed the qualified concrete body.
    pub(crate) fn matches_body(&self, body: &dyn Body) -> bool {
        self.host.is_some_and(|(_, id, inline)| {
            body.type_id() == id && core::mem::size_of_val(body) == inline
        })
    }

    pub(crate) fn admits_slots(&self, slots: usize) -> bool {
        slots <= self.footprint.binding_slots
    }
}

/// The invocation state of one call of a registered host body.
///
/// A body must hand every governed nested application to the scheduler by
/// returning [`Transition::Call`]; it must never enter an evaluator
/// recursively to obtain a child's value. Each transition's local host work
/// must terminate; arbitrary host recursion or blocking I/O is outside the
/// checked evaluation contract.
///
/// A body receives the caller's exclusive cursor for the session's one
/// accounting stream. Failures constructing or querying a FSV type
/// environment are returned as [`BodyFailure::FsvEnvironment`]; they must not
/// be converted to a completed value or an internal fault. Exact allocation
/// and representability failures remain [`BodyFailure::Allocation`] and
/// [`BodyFailure::Capacity`]. A broken body invariant is
/// [`BodyFailure::Fault`].
pub trait Body: Any + Send {
    /// Run one finite transition under the application's live-occurrence
    /// count and limit.
    /// Every grant fixes the next pending checked continuation or settlement
    /// descriptor. Return [`Transition::Stopped`] when accounting stops.
    /// `origin` is the checker-minted root record for this body, and `origins`
    /// is its checker-minted occurrence map. Use them to resolve checked
    /// expression locations; do not construct Exact origins in a body.
    /// `reference` and `limits` are the bounds used to qualify this body's
    /// retained continuation.
    ///
    /// # Errors
    ///
    /// A typed FSV or Exact resource failure, or a broken invariant of the body.
    fn resume(
        &mut self,
        input: Resume,
        context: &mut LiveContext,
        cursor: &mut Cursor<'_>,
        origin: &CheckedOrigin,
        origins: &dyn CheckedOrigins,
        reference: &ReferenceCursorBounds,
        limits: SessionLimits,
    ) -> Result<Transition, BodyFailure>;
}

/// Supplies fresh invocation state for each call of a registered callable.
///
/// A factory is stored at registration and invoked only when the scheduler
/// applies its callable, once per call.
pub trait BodyFactory: Any + Send + Sync {
    /// The fixed next pending event after the application grant, known
    /// before constructing the body. For a body with no further grants this
    /// is its settlement boundary; for data-dependent work it is the static
    /// continuation at the call boundary.
    fn first_pending(
        &self,
        call_site: &Location,
        origin: &CheckedOrigin,
        ordinal: u64,
    ) -> EventDescriptor;

    /// The fresh invocation state of one call, with its checked root origin
    /// and scope supplied by the scheduler. Retain the scope needed to resolve
    /// subsequent expression paths through the session's occurrence source.
    fn begin(&self, origin: &CheckedOrigin) -> Box<dyn Body>;

    /// The maximum saved footprint of every body this factory can produce.
    /// The adapter returns `None` if its bounds are missing or unproved,
    /// which refuses preflight before the factory is invoked. The checked
    /// reference-cursor bounds and session limits are supplied so the
    /// declaration can be derived for the actual invocation envelope.
    fn continuation_footprint(
        &self,
        _reference: &ReferenceCursorBounds,
        _limits: SessionLimits,
    ) -> Option<ContinuationFootprint> {
        None
    }
}
