// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluator's ordered logical accounting boundary.

use filament_exact::accounting_v2::{
    AdmissionResult, CancellationRecord, Cursor, DenialRecord, EventDescriptor, EventKind,
    EventLocus, GrantRequest, InvalidRequest, PaidSnapshot, PreflightOutcome, PreflightStop,
    PreflightToken,
};
use filament_exact::{CancelCause, Integer, Location};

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
