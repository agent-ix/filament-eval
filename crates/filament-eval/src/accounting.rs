// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluator's ordered logical accounting boundary.

use alloc::boxed::Box;
use alloc::vec::Vec;
use filament_exact::accounting_v2::{
    AdmissionResult, CancellationRecord, Cursor, DenialRecord, EventDescriptor, EventKind,
    EventLocus, GrantRequest, InvalidRequest, PaidSnapshot, PreflightOutcome, PreflightStop,
    PreflightToken, SizeIncrement,
};
use filament_exact::{CancelCause, Integer, Location};
use filament_semantic_value::accounting::GrantStop;

/// The Exact account that owns the evaluator's one accounting stream.
pub use filament_exact::accounting_v2::SelectedAccount as Account;

/// A typed stop from the single logical accounting stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccountingStop {
    /// A W, R, P or S counter denied the reached event.
    Denied(DenialRecord),
    /// Caller cancellation at the fixed pending event.
    Cancelled {
        /// The one selected accounting identity.
        policy: &'static str,
        /// The caller's cancellation cause.
        cause: CancelCause,
        /// The unchanged pending event descriptor.
        pending: EventDescriptor,
        /// The paid prefix through the last committed event.
        paid: PaidSnapshot,
    },
    /// A malformed request or stale preflight token.
    Invalid(InvalidRequest),
    /// A semantic owner's accounting adapter stopped. The original typed
    /// grant record is retained without collapsing its category or payload.
    Grant(Box<GrantStop>),
    /// A semantic size could not be represented by the ledger counter type.
    AmountOverflow {
        /// The reached event whose amount overflowed.
        event: EventDescriptor,
        /// The fixed pending event at the stop.
        pending: EventDescriptor,
        /// The committed counters before the refused request.
        paid: PaidSnapshot,
    },
    /// The evaluator's live-occurrence gate denied a frame after its call grant.
    LiveOccurrences {
        /// The one accounting identity.
        policy: &'static str,
        /// The call event reached by the scheduler.
        event: EventDescriptor,
        /// The fixed next pending descriptor after the paid call event.
        pending: EventDescriptor,
        /// The session's live-occurrence limit.
        limit: u64,
        /// The current live-occurrence count.
        consumed: u64,
        /// The exact new frame charge requested.
        next: Integer,
        /// The paid prefix including the call grant.
        paid: PaidSnapshot,
    },
}

impl From<GrantStop> for AccountingStop {
    fn from(stop: GrantStop) -> Self {
        match stop {
            GrantStop::AmountOverflow {
                event,
                pending,
                paid,
            } => Self::AmountOverflow {
                event,
                pending,
                paid,
            },
            stop => Self::Grant(Box::new(stop)),
        }
    }
}

impl AccountingStop {
    /// Own a cancellation record observed at the cursor's fixed pending slot.
    pub fn cancelled(record: CancellationRecord<'_>) -> Self {
        Self::Cancelled {
            policy: record.policy,
            cause: record.cause,
            pending: record.pending.clone(),
            paid: record.paid,
        }
    }

    fn from_preflight(stop: PreflightStop, cursor: &Cursor<'_>) -> Self {
        match stop {
            PreflightStop::Cancelled(status) => Self::Cancelled {
                policy: status.policy,
                cause: status.cause,
                pending: cursor.pending().clone(),
                paid: status.paid,
            },
            PreflightStop::Denied(denial) => Self::Denied(denial),
            PreflightStop::Invalid(invalid) => Self::Invalid(invalid),
        }
    }

    fn from_admission(result: AdmissionResult, cursor: &Cursor<'_>) -> Result<(), Self> {
        match result {
            AdmissionResult::Granted(_) => Ok(()),
            AdmissionResult::Denied(denial) => Err(Self::Denied(denial)),
            AdmissionResult::Cancelled(status) => Err(Self::Cancelled {
                policy: status.policy,
                cause: status.cause,
                pending: cursor.pending().clone(),
                paid: status.paid,
            }),
            AdmissionResult::Invalid(invalid) => Err(Self::Invalid(invalid)),
        }
    }
}

/// Preflight a logical event before owner route gates.
pub fn preflight(
    cursor: &mut Cursor<'_>,
    request: GrantRequest,
) -> Result<PreflightToken, AccountingStop> {
    match cursor.preflight(request) {
        PreflightOutcome::Ready(token) => Ok(token),
        PreflightOutcome::Stopped(stop) => Err(AccountingStop::from_preflight(stop, cursor)),
    }
}

/// Commit a preflighted event after the owner route gates pass.
pub fn commit(cursor: &mut Cursor<'_>, token: PreflightToken) -> Result<(), AccountingStop> {
    AccountingStop::from_admission(cursor.commit(token), cursor)
}

/// Preflight and commit an event that has no owner route gate between them.
pub fn grant(cursor: &mut Cursor<'_>, request: GrantRequest) -> Result<(), AccountingStop> {
    let token = preflight(cursor, request)?;
    commit(cursor, token)
}

/// The next slot that a committed checkpoint must fix for cancellation.
pub(crate) fn next_ordinal(cursor: &Cursor<'_>) -> Result<u64, AccountingStop> {
    cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or(AccountingStop::Invalid(InvalidRequest::OrdinalOverflow))
}

/// Admit a QSL-4874 scheduler-owned checkpoint. Each call, span, dispatch or
/// visit costs one W; the owner supplies the actual checked occurrence, the
/// fixed next continuation and any applicable S gate. No scheduler step,
/// delivery, yield or bookkeeping action calls this merely for running.
pub(crate) fn grant_checkpoint(
    cursor: &mut Cursor<'_>,
    kind: EventKind,
    site: Location,
    next_pending: EventDescriptor,
    sizes: Vec<SizeIncrement>,
) -> Result<EventDescriptor, AccountingStop> {
    let event = checked_event(kind, site, cursor.pending().stream_ordinal);
    let token = preflight(
        cursor,
        GrantRequest {
            event: event.clone(),
            next_pending,
            work: 1,
            results: 0,
            projection: 0,
            sizes,
        },
    )?;
    commit(cursor, token)?;
    Ok(event)
}

/// The QSL-4874 quantum of one paid ordinary span. This partitions reached
/// scalar actions into grants; it is not an additional evaluation limit.
const SPAN_ACTIONS: u8 = 64;

/// A frame's current paid ordinary span. Start empty on entry or resumption
/// after a call. An owning branch, dispatch or traversal ends the current
/// span at its actual reference boundary.
#[derive(Default)]
pub(crate) struct PaidSpan {
    remaining: u8,
}

impl PaidSpan {
    /// Whether the next reached scalar action starts a span.
    pub(crate) const fn needs_grant(&self) -> bool {
        self.remaining == 0
    }

    /// Admit one reached scalar action, paying at entry to a new span.
    /// Only a new span evaluates `continuation`: the reference owner must
    /// provide the fixed next event/continuation descriptor at that grant,
    /// including a settlement boundary when no later event is reached.
    pub(crate) fn reach(
        &mut self,
        cursor: &mut Cursor<'_>,
        site: Location,
        continuation: impl FnOnce(u64) -> EventDescriptor,
    ) -> Result<(), AccountingStop> {
        if self.needs_grant() {
            check_cancellation(cursor)?;
            let next = continuation(next_ordinal(cursor)?);
            grant_checkpoint(cursor, EventKind::Span, site, next, Vec::new())?;
            self.remaining = SPAN_ACTIONS;
        }
        self.remaining -= 1;
        Ok(())
    }

    /// End the current span at a reached call, dispatch, traversal, branch
    /// or short-circuit boundary. Resuming scalar work starts a new grant.
    pub(crate) fn end(&mut self) {
        self.remaining = 0;
    }
}

/// Observe cancellation at the fixed pending descriptor before another gate.
pub fn check_cancellation(cursor: &mut Cursor<'_>) -> Result<(), AccountingStop> {
    match cursor.observe_cancellation() {
        Some(record) => Err(AccountingStop::cancelled(record)),
        None => Ok(()),
    }
}

/// Build a checked occurrence descriptor for a resolved or pending event.
pub fn checked_event(kind: EventKind, site: Location, ordinal: u64) -> EventDescriptor {
    EventDescriptor {
        kind,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::Checked(site),
    }
}

/// Build the fixed pending descriptor for a checked return boundary.
pub fn settlement_event(site: Location, ordinal: u64) -> EventDescriptor {
    EventDescriptor {
        kind: EventKind::Span,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::Settlement(site),
    }
}

/// Build an event at an evaluator-owned route position.
pub fn route_event(kind: EventKind, route: u32, ordinal: u64) -> EventDescriptor {
    EventDescriptor {
        kind,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::RoutePosition { route, ordinal },
    }
}
