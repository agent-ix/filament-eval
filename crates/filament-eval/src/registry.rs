// SPDX-License-Identifier: AGPL-3.0-or-later
//! The host-body registry of one checked closure, and `Begin`.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;

use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;

use crate::accounting::Account;
use crate::body::{BodyFactory, ContinuationFootprint};
use crate::closure::CheckedClosure;
use crate::result::CallFailure;
use crate::session::{Entry, Session, SessionLimits};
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

    pub(crate) fn unbounded_host_callable(&self) -> Option<NodeKey> {
        let bindings = match &self.state {
            State::Open(bindings) => bindings,
            State::Sealed(bindings) => bindings,
        };
        bindings.iter().find_map(|(callable, factory)| {
            factory
                .continuation_footprint()
                .filter(|footprint| footprint.is_valid())
                .is_none()
                .then(|| callable.clone())
        })
    }

    pub(crate) fn closure_continuation_footprint(
        &self,
        callable: &NodeKey,
    ) -> Option<ContinuationFootprint> {
        self.closure.continuation_footprint(callable)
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
    pub fn begin_call<'a>(
        &mut self,
        callable: NodeKey,
        arguments: Vec<Value>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        account: &'a mut Account,
    ) -> Result<Session<'a, C>, CallFailure> {
        let entry = {
            let mut cursor = account.cursor();
            self.admitted_call_entry(callable.clone(), arguments, environment, &mut cursor)?
        };
        let task_is_bounded =
            self.closure_continuation_footprint(&callable)
                .is_some_and(|footprint| {
                    footprint.is_valid()
                        && footprint.continuation_bytes == core::mem::size_of::<C::Task>()
                });
        if !task_is_bounded {
            return Err(CallFailure::ContinuationFootprint { callable });
        }
        if let Some(unbounded_host) = self.unbounded_host_callable() {
            return Err(CallFailure::ContinuationFootprint {
                callable: unbounded_host,
            });
        }
        Ok(self.session(entry, limits, environment, account))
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
    pub fn begin_expression<'a>(
        &mut self,
        expression: C::Expression,
        parameters: Vec<Value>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        account: &'a mut Account,
    ) -> Result<Session<'a, C>, CallFailure> {
        {
            let mut cursor = account.cursor();
            self.closure
                .admit_expression(&expression, &parameters, environment, &mut cursor)?;
        }
        let entry = Entry::Expression {
            expression,
            parameters,
        };
        Ok(self.session(entry, limits, environment, account))
    }

    pub(crate) fn session<'a>(
        &mut self,
        entry: Entry<C>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        account: &'a mut Account,
    ) -> Session<'a, C> {
        let bindings = self.seal();
        Session::new(
            Arc::clone(&self.closure),
            bindings,
            entry,
            limits,
            environment,
            account,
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
