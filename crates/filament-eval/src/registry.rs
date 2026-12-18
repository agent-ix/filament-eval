// SPDX-License-Identifier: AGPL-3.0-or-later
//! The host-body registry of one checked closure, and `Begin`.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;

use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::implements;

use crate::accounting;
use crate::body::{BodyFactory, ContinuationFootprint};
use crate::closure::CheckedClosure;
use crate::result::CallFailure;
use crate::session::{frame_bytes, Entry, Session, SessionLimits};
use crate::signature::Signature;

/// The bindings a sealed registry holds, shared by every session that uses it.
pub(crate) type Bindings = BTreeMap<NodeKey, Arc<dyn BodyFactory>>;

/// The typed result of registering a host body. These are in-process results,
/// not runtime refusal codes, kernel outcomes or wire causes.
///
/// Registration decides them in this order: a sealed registry is
/// [`Self::RegistrySealed`]; otherwise an identity absent from the closure is
/// [`Self::CallableNotAdmitted`]; otherwise a signature unequal to the
/// admitted one is [`Self::SignatureMismatch`]; otherwise an identity already
/// bound is [`Self::DuplicateBinding`]; otherwise the binding is stored and
/// the result is [`Self::Accepted`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[must_use = "a refused registration binds nothing"]
pub enum Admission {
    /// The factory is bound to the callable.
    Accepted,
    /// A successful `Begin` already sealed the registry.
    RegistrySealed,
    /// The identity is not a callable of the registry's checked closure.
    CallableNotAdmitted,
    /// The signature differs from the callable's admitted signature.
    SignatureMismatch,
    /// The identity already has a binding. Registration is neither
    /// replacement nor idempotent acceptance, even for the same factory.
    DuplicateBinding,
}

enum State {
    Open(Bindings),
    Sealed(Arc<Bindings>),
}

/// The host-body registry of exactly one checked closure.
///
/// The registry is open for registration and is permanently sealed by its
/// first successful `Begin` ([`Self::begin_call`], [`Self::begin_expression`]).
/// A failed `Begin` leaves an open registry open. A session binds the sealed
/// registry; ending or dropping a session never reopens it, and later
/// sessions use the same bindings. Selecting different bodies needs a fresh
/// registry. Registration and `Begin` take `&mut self`, so a registration
/// cannot race the sealing boundary.
///
/// Registration neither invokes a factory nor takes part in any application's
/// accounting, and it cannot create checked authority: it binds a body to an
/// identity the closure already admitted.
pub struct Registry<C> {
    closure: Arc<C>,
    state: State,
}

impl<C: CheckedClosure> Registry<C> {
    /// An open registry for `closure`, with no bindings.
    pub fn new(closure: C) -> Self {
        Self {
            closure: Arc::new(closure),
            state: State::Open(Bindings::new()),
        }
    }

    /// The checked closure this registry holds.
    #[must_use]
    pub fn closure(&self) -> &C {
        &self.closure
    }

    /// Whether a successful `Begin` has sealed this registry.
    #[must_use]
    pub const fn is_sealed(&self) -> bool {
        matches!(self.state, State::Sealed(_))
    }

    fn bindings(&self) -> &Bindings {
        match &self.state {
            State::Open(bindings) => bindings,
            State::Sealed(bindings) => bindings,
        }
    }

    /// Check the entire reachable closure and host registry before choosing a
    /// plan. A host binding supplies the declaration for its own callable.
    #[implements("FR-016-AC-8")]
    fn preflight_continuations(&self) -> Result<(), CallFailure> {
        let bindings = self.bindings();
        for (callable, factory) in bindings {
            let slots = self
                .closure
                .signature(callable)
                .ok_or_else(|| CallFailure::ContinuationFootprint {
                    callable: callable.clone(),
                })?
                .parameters()
                .len();
            preflight_host::<C>(factory.continuation_footprint(), slots).ok_or_else(|| {
                CallFailure::ContinuationFootprint {
                    callable: callable.clone(),
                }
            })?;
        }
        for callable in self.closure.callable_identities() {
            if !bindings.contains_key(callable) {
                let slots = self
                    .closure
                    .signature(callable)
                    .map_or(0, |signature| signature.parameters().len());
                preflight_task::<C>(self.closure.continuation_footprint(callable), slots)
                    .ok_or_else(|| CallFailure::ContinuationFootprint {
                        callable: callable.clone(),
                    })?;
            }
        }
        Ok(())
    }

    /// Bind `factory` to `callable`, which must be admitted in this
    /// registry's closure with exactly `signature`.
    ///
    /// A refused registration leaves every binding unchanged and never
    /// invokes the factory.
    pub fn register(
        &mut self,
        callable: NodeKey,
        signature: &Signature,
        factory: impl BodyFactory + 'static,
    ) -> Admission {
        let State::Open(bindings) = &mut self.state else {
            return Admission::RegistrySealed;
        };
        match self.closure.signature(&callable) {
            None => Admission::CallableNotAdmitted,
            Some(admitted) if admitted != *signature => Admission::SignatureMismatch,
            Some(_) if bindings.contains_key(&callable) => Admission::DuplicateBinding,
            Some(_) => {
                bindings.insert(callable, Arc::new(factory));
                Admission::Accepted
            }
        }
    }

    /// Begin the application of `callable` to the completed `arguments`.
    ///
    /// Admission runs first and grants nothing. On success the registry is
    /// sealed before any factory invocation or grant, and the returned
    /// session is bound to this closure, `limits`, `environment` and the
    /// account's exclusive cursor.
    /// The session counts its live occurrences against `limits` for its life
    /// and stops incomplete at the call that would exceed them (FR-011). The
    /// call's `function.call` grant is the session's first transition.
    ///
    /// # Errors
    ///
    /// The failure of admission, or a broken closure invariant when an
    /// admitted callable has no checked body root location. Both occur before
    /// any grant and leave the registry as it was.
    #[implements("FR-016-AC-3", "FR-016-AC-7", "FR-016-AC-8")]
    pub fn begin_call<'a, 'account>(
        &mut self,
        callable: NodeKey,
        arguments: Vec<Value>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        cursor: &'a mut Cursor<'account>,
    ) -> Result<Session<'a, 'account, C>, CallFailure> {
        accounting::check_cancellation(cursor)?;
        let slots = arguments.len();
        let admission = self.admitted_call_entry(callable.clone(), arguments, environment, cursor);
        accounting::check_cancellation(cursor)?;
        let entry = admission?;
        self.preflight_continuations()?;
        let footprint = match self.bindings().get(&callable) {
            Some(factory) => preflight_host::<C>(factory.continuation_footprint(), slots),
            None => preflight_task::<C>(self.closure.continuation_footprint(&callable), slots),
        };
        footprint.ok_or(CallFailure::ContinuationFootprint { callable })?;
        Ok(self.session(entry, limits, environment, cursor))
    }

    pub(crate) fn admitted_call_entry(
        &self,
        callable: NodeKey,
        arguments: Vec<Value>,
        environment: &C::Environment,
        cursor: &mut Cursor<'_>,
    ) -> Result<Entry<C>, CallFailure> {
        self.closure
            .admit_call(&callable, &arguments, environment, cursor)?;
        let site = self.closure.root_call_site(&callable).ok_or_else(|| {
            CallFailure::Fault(InternalFault::new("filament-eval", "root-call-site-absent"))
        })?;
        Ok(Entry::Root {
            callable,
            arguments,
            site,
        })
    }

    /// Begin the evaluation of `expression` with the completed `parameters`.
    ///
    /// An expression root incurs no call charge unless it reaches an
    /// application. Otherwise as [`Self::begin_call`].
    ///
    /// # Errors
    ///
    /// As [`Self::begin_call`].
    #[implements("FR-016-AC-3", "FR-016-AC-7", "FR-016-AC-8")]
    pub fn begin_expression<'a, 'account>(
        &mut self,
        expression: C::Expression,
        parameters: Vec<Value>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        cursor: &'a mut Cursor<'account>,
    ) -> Result<Session<'a, 'account, C>, CallFailure> {
        accounting::check_cancellation(cursor)?;
        let admission =
            self.closure
                .admit_expression(&expression, &parameters, environment, cursor);
        accounting::check_cancellation(cursor)?;
        admission?;
        self.preflight_continuations()?;
        preflight_task::<C>(
            self.closure.expression_continuation_footprint(&expression),
            parameters.len(),
        )
        .ok_or(CallFailure::ExpressionContinuationFootprint)?;
        let entry = Entry::Expression {
            expression,
            parameters,
        };
        Ok(self.session(entry, limits, environment, cursor))
    }

    pub(crate) fn session<'a, 'account>(
        &mut self,
        entry: Entry<C>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        cursor: &'a mut Cursor<'account>,
    ) -> Session<'a, 'account, C> {
        let bindings = self.seal();
        Session::new(
            Arc::clone(&self.closure),
            bindings,
            entry,
            limits,
            environment,
            cursor,
        )
    }

    /// Seal the registry (a no-op once sealed) and share its bindings.
    fn seal(&mut self) -> Arc<Bindings> {
        match &mut self.state {
            State::Sealed(bindings) => Arc::clone(bindings),
            State::Open(open) => {
                let sealed = Arc::new(mem::take(open));
                self.state = State::Sealed(Arc::clone(&sealed));
                sealed
            }
        }
    }
}

/// Compare a declared interpreted task's inline metadata to its actual layout.
pub(crate) fn preflight_task<C: CheckedClosure>(
    footprint: Option<ContinuationFootprint>,
    required_slots: usize,
) -> Option<ContinuationFootprint> {
    footprint.filter(|footprint| {
        footprint.is_valid()
            && footprint.continuation_bytes == mem::size_of::<C::Task>()
            && footprint.binding_slots >= required_slots
            && frame_bytes::<C>(footprint, false).is_some()
    })
}

/// Validate a host's declaration before factory invocation, including the
/// additional boxed allocation alongside the actual scheduler stride.
pub(crate) fn preflight_host<C: CheckedClosure>(
    footprint: Option<ContinuationFootprint>,
    required_slots: usize,
) -> Option<ContinuationFootprint> {
    footprint.filter(|footprint| {
        footprint.is_valid()
            && footprint.binding_slots >= required_slots
            && frame_bytes::<C>(footprint, true).is_some()
    })
}
