// SPDX-License-Identifier: AGPL-3.0-or-later
//! Typed v2 application boundary. The selected account remains outside the
//! resumable session and is exclusively borrowed for its full lifetime.

use core::mem::size_of;
use filament_exact::accounting_v2::{
    AdmissionResult, Cursor, EventDescriptor, GrantRequest, PaidSnapshot, PolicySelection,
    SelectedAccount,
};
use filament_exact::{Meter, NodeKey, Value};

use crate::closure::CheckedClosure;
use crate::registry::Registry;
use crate::result::{CallFailure, Evaluation};
use crate::session::{Progress, Session, SessionLimits};

/// A terminal v2 application result and its unchanged paid prefix.
#[derive(Debug)]
pub struct V2Terminal {
    /// The evaluator result or typed failure.
    pub result: Result<Evaluation, CallFailure>,
    /// The accounting identity selected for this application.
    pub policy: &'static str,
    /// The last committed v2 prefix.
    pub paid: PaidSnapshot,
}

/// One step of a typed v2 session.
#[must_use = "a runnable v2 session must be resumed or explicitly abandoned"]
pub enum V2Progress<'a, C: CheckedClosure> {
    /// The session is suspended at a scheduler boundary and retains its account.
    Runnable(V2Session<'a, C>),
    /// The evaluator ended; the v2 paid prefix remains attached.
    Terminal(V2Terminal),
}

/// A resumable evaluator session bound to one selected v2 account.
///
/// The account borrow outlives every resume. A nested consumer can borrow its
/// cursor while the parent is suspended; a new retry must supply a fresh
/// account explicitly.
pub struct V2Session<'a, C: CheckedClosure> {
    session: Session<'a, C>,
    account: &'a mut SelectedAccount,
}

impl<'a, C: CheckedClosure> V2Session<'a, C> {
    /// Advance one scheduler transition, preserving the selected account.
    pub fn step(self) -> V2Progress<'a, C> {
        let Self { session, account } = self;
        match session.step() {
            Progress::Runnable(session) => V2Progress::Runnable(Self { session, account }),
            Progress::Terminal(result) => {
                let policy = account.policy_identity();
                let paid = account.cursor().snapshot();
                V2Progress::Terminal(V2Terminal {
                    result,
                    policy,
                    paid,
                })
            }
        }
    }

    /// Borrow the selected account's exclusive canonical cursor.
    pub fn cursor(&mut self) -> Cursor<'_> {
        self.account.cursor()
    }

    /// Read the immutable paid prefix without polling cancellation.
    pub fn snapshot(&mut self) -> PaidSnapshot {
        self.account.cursor().snapshot()
    }

    /// Observe cancellation at the fixed pending descriptor.
    pub fn observe_cancellation(&mut self) -> Option<AdmissionResult> {
        self.account
            .cursor()
            .observe_cancellation()
            .map(AdmissionResult::Cancelled)
    }

    /// Drive the resumable application to its terminal result.
    pub fn run(self) -> V2Terminal {
        let mut progress = self;
        loop {
            match progress.step() {
                V2Progress::Runnable(next) => progress = next,
                V2Progress::Terminal(terminal) => return terminal,
            }
        }
    }
}

impl<C: CheckedClosure> Registry<C> {
    /// Begin a checked call under an explicitly selected v2 policy account.
    ///
    /// The checked call is admitted before footprint preflight, registry
    /// sealing, or any factory invocation. The returned session borrows the
    /// selected account through every resume.
    pub fn begin_call_v2<'a>(
        &mut self,
        policy: PolicySelection,
        account: &'a mut SelectedAccount,
        callable: NodeKey,
        arguments: alloc::vec::Vec<Value>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        meter: &'a mut Meter,
    ) -> Result<V2Session<'a, C>, CallFailure> {
        if policy != PolicySelection::V2 {
            return Err(CallFailure::ContinuationFootprint {
                callable: callable.clone(),
            });
        }
        let entry = self.admitted_call_entry(callable.clone(), arguments, environment, meter)?;
        let task_is_bounded =
            self.closure_continuation_footprint(&callable)
                .is_some_and(|footprint| {
                    footprint.is_valid() && footprint.continuation_bytes == size_of::<C::Task>()
                });
        if !task_is_bounded {
            return Err(CallFailure::ContinuationFootprint {
                callable: callable.clone(),
            });
        }
        if let Some(unbounded_host) = self.unbounded_host_callable() {
            return Err(CallFailure::ContinuationFootprint {
                callable: unbounded_host,
            });
        }
        let session = self.session(entry, limits, environment, meter);
        Ok(V2Session { session, account })
    }
}

/// Construct a route-position descriptor for an evaluator-owned event.
pub fn route_event(
    kind: filament_exact::accounting_v2::EventKind,
    route: u32,
    ordinal: u64,
) -> EventDescriptor {
    EventDescriptor {
        kind,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: filament_exact::accounting_v2::EventLocus::RoutePosition { route, ordinal },
    }
}

/// Request one typed grant through a session cursor.
pub fn grant(cursor: &mut Cursor<'_>, request: GrantRequest) -> AdmissionResult {
    cursor.grant(request)
}
