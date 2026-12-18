// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluator's ordered logical accounting boundary.

use alloc::vec::Vec;
use filament_exact::accounting_v2::{
    AdmissionResult, CancellationRecord, Cursor, DenialRecord, EventDescriptor, EventKind,
    EventLocus, GrantRequest, InvalidRequest, PaidSnapshot, PolicySelection, PreflightOutcome,
    PreflightStop, PreflightToken, SelectedAccount,
};
use filament_exact::{Cancel, CancelCause, ScalarLimits};

/// The one evaluator accounting account, configured for the v2 schedule.
pub struct Account {
    selected: SelectedAccount,
}

impl Account {
    /// Create the evaluator's one accounting stream with its first pending
    /// descriptor and limits.
    pub fn new(
        limits: ScalarLimits,
        first_pending: EventDescriptor,
    ) -> Result<Self, InvalidRequest> {
        Ok(Self {
            selected: SelectedAccount::select(PolicySelection::V2, limits, first_pending)?,
        })
    }

    /// Attach the caller's cancellation handle before a session begins.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.selected = self.selected.with_cancel(cancel);
        self
    }

    /// The accounting identity carried by this account.
    #[must_use]
    pub fn identity(&self) -> &'static str {
        self.selected.policy_identity()
    }

    /// Borrow the exclusive cursor shared by the session and its bodies.
    pub fn cursor(&mut self) -> Cursor<'_> {
        self.selected.cursor()
    }
}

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
    /// The evaluator's live-occurrence gate denied the pending call.
    LiveOccurrences {
        /// The one accounting identity.
        policy: &'static str,
        /// The call event reached by the scheduler.
        event: EventDescriptor,
        /// The fixed pending descriptor; the attempted event was not paid.
        pending: EventDescriptor,
        /// The session's live-occurrence limit.
        limit: u64,
        /// The current live-occurrence count.
        consumed: u64,
        /// The exact new frame charge requested.
        next: u64,
        /// The unchanged paid prefix.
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

/// Build an event at an evaluator-owned route position.
pub fn route_event(kind: EventKind, route: u32, ordinal: u64) -> EventDescriptor {
    EventDescriptor {
        kind,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::RoutePosition { route, ordinal },
    }
}

/// Form a grant with the supplied cumulative deltas and next pending slot.
pub fn request(
    cursor: &Cursor<'_>,
    kind: EventKind,
    next_kind: EventKind,
    route: u32,
    work: u64,
    results: u64,
    projection: u64,
    sizes: Vec<filament_exact::accounting_v2::SizeIncrement>,
) -> GrantRequest {
    let ordinal = cursor.pending().stream_ordinal;
    GrantRequest {
        event: route_event(kind, route, ordinal),
        next_pending: route_event(next_kind, route, ordinal.saturating_add(1)),
        work,
        results,
        projection,
        sizes,
    }
}
