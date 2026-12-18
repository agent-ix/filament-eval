// SPDX-License-Identifier: AGPL-3.0-or-later
//! The host-body registry of one checked closure, and `Begin`.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;

use filament_exact::accounting_v2::Cursor;
use filament_exact::{NodeKey, Value};
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::implements;

use crate::accounting;
use crate::body::{Body, BodyFactory, ContinuationFootprint, QualifiedContinuation};
use crate::closure::{CheckedClosure, ContinuationVerifier, ReferenceCursorBounds};
use crate::interp::clause::ReadMap;
use crate::origins::CheckedOrigins;
use crate::result::CallFailure;
use crate::session::{frame_bytes, Entry, Session, SessionLimits};
use crate::signature::Signature;

/// The bindings a sealed registry holds, shared by every session that uses it.
pub(crate) type Bindings = BTreeMap<NodeKey, Arc<dyn BodyFactory>>;
/// Only the registry's qualification step populates this session-bound map.
pub(crate) type Qualifications = BTreeMap<NodeKey, VerifiedContinuation>;

/// An accepted qualification. Its constructor is private to the registry's
/// validation step and cannot be called by a body, factory, or verifier.
pub(crate) struct VerifiedContinuation(QualifiedContinuation);

impl VerifiedContinuation {
    pub(crate) fn admits_slots(&self, slots: usize) -> bool {
        self.0.admits_slots(slots)
    }

    pub(crate) fn matches_body(&self, body: &dyn Body) -> bool {
        self.0.matches_body(body)
    }
}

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
    verifier: Option<Box<dyn ContinuationVerifier<C>>>,
}

impl<C: CheckedClosure> Registry<C> {
    /// An open registry for `closure`, with no bindings or qualification
    /// authority. `Begin` refuses any unqualified continuation.
    pub fn new(closure: C) -> Self {
        Self {
            closure: Arc::new(closure),
            state: State::Open(Bindings::new()),
            verifier: None,
        }
    }

    /// An open registry with the owner's independent qualification authority.
    /// Bodies and factories cannot install or replace that authority.
    pub fn qualified(closure: C, verifier: impl ContinuationVerifier<C> + 'static) -> Self {
        Self {
            verifier: Some(Box::new(verifier)),
            ..Self::new(closure)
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
    fn preflight_continuations(
        &self,
        limits: SessionLimits,
        origins: &dyn CheckedOrigins,
    ) -> Result<Qualifications, CallFailure> {
        let bindings = self.bindings();
        let mut qualified = Qualifications::new();
        for (callable, factory) in bindings {
            let slots = self
                .closure
                .signature(callable)
                .ok_or_else(|| CallFailure::ContinuationFootprint {
                    callable: callable.clone(),
                })?
                .parameters()
                .len();
            let proof =
                self.qualify_callable(callable, Some(factory.as_ref()), slots, limits, origins)?;
            qualified.insert(callable.clone(), proof);
        }
        for callable in self.closure.callable_identities() {
            if !bindings.contains_key(callable) {
                let slots = self
                    .closure
                    .signature(callable)
                    .map_or(0, |signature| signature.parameters().len());
                let proof = self.qualify_callable(callable, None, slots, limits, origins)?;
                qualified.insert(callable.clone(), proof);
            }
        }
        Ok(qualified)
    }

    fn qualify_callable(
        &self,
        callable: &NodeKey,
        factory: Option<&dyn BodyFactory>,
        slots: usize,
        limits: SessionLimits,
        origins: &dyn CheckedOrigins,
    ) -> Result<VerifiedContinuation, CallFailure> {
        let unproved = || CallFailure::ContinuationFootprint {
            callable: callable.clone(),
        };
        let reference = self.closure.callable_reference_bounds(callable, limits);
        if factory.is_none() && reference.is_none() {
            return Err(unproved());
        }
        let read_map = self.closure.callable_read_map(callable);
        if reference
            .as_ref()
            .map_or(0, |bounds| bounds.read_map_entries)
            != read_map.map_or(0, ReadMap::len)
        {
            return Err(unproved());
        }
        if let Some(map) = read_map {
            let origin = self
                .closure
                .root_call_site(callable, origins)
                .filter(|origin| origin.is_checked(origins))
                .ok_or_else(unproved)?;
            if !map.is_checked(&origin, origins) {
                return Err(unproved());
            }
        }
        let proof = self
            .verifier
            .as_ref()
            .and_then(|verifier| {
                verifier.callable(
                    &self.closure,
                    callable,
                    factory,
                    reference.as_ref(),
                    read_map,
                    limits,
                )
            })
            .ok_or_else(unproved)?;
        let declaration = match factory {
            Some(factory) => factory.continuation_footprint(),
            None => self.closure.continuation_footprint(callable),
        }
        .ok_or_else(unproved)?;
        validate_qualification::<C>(
            proof,
            &declaration,
            factory,
            reference.as_ref(),
            slots,
            limits,
        )
        .ok_or_else(unproved)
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
        origins: &'a dyn CheckedOrigins,
        cursor: &'a mut Cursor<'account>,
    ) -> Result<Session<'a, 'account, C>, CallFailure> {
        accounting::check_cancellation(cursor)?;
        let slots = arguments.len();
        let admission =
            self.admitted_call_entry(callable.clone(), arguments, environment, origins, cursor);
        accounting::check_cancellation(cursor)?;
        let entry = admission?;
        let qualified = self.preflight_continuations(limits, origins)?;
        if !qualified
            .get(&callable)
            .is_some_and(|proof| proof.admits_slots(slots))
        {
            return Err(CallFailure::ContinuationFootprint { callable });
        }
        Ok(self.session(entry, limits, environment, origins, cursor, qualified))
    }

    pub(crate) fn admitted_call_entry(
        &self,
        callable: NodeKey,
        arguments: Vec<Value>,
        environment: &C::Environment,
        origins: &dyn CheckedOrigins,
        cursor: &mut Cursor<'_>,
    ) -> Result<Entry<C>, CallFailure> {
        self.closure
            .admit_call(&callable, &arguments, environment, cursor)?;
        let origin = self
            .closure
            .root_call_site(&callable, origins)
            .filter(|origin| origin.is_checked(origins))
            .ok_or_else(|| {
                CallFailure::Fault(InternalFault::new("filament-eval", "root-call-site-absent"))
            })?;
        Ok(Entry::Root {
            callable,
            arguments,
            origin,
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
        origins: &'a dyn CheckedOrigins,
        cursor: &'a mut Cursor<'account>,
    ) -> Result<Session<'a, 'account, C>, CallFailure> {
        accounting::check_cancellation(cursor)?;
        let admission =
            self.closure
                .admit_expression(&expression, &parameters, environment, cursor);
        accounting::check_cancellation(cursor)?;
        admission?;
        let origin = self
            .closure
            .expression_root_site(&expression, origins)
            .filter(|origin| origin.is_checked(origins))
            .ok_or_else(|| {
                CallFailure::Fault(InternalFault::new(
                    "filament-eval",
                    "expression-root-site-absent",
                ))
            })?;
        let qualified = self.preflight_continuations(limits, origins)?;
        let reference = self
            .closure
            .expression_reference_bounds(&expression, limits)
            .ok_or(CallFailure::ExpressionContinuationFootprint)?;
        let read_map = self.closure.expression_read_map(&expression);
        if reference.read_map_entries != read_map.map_or(0, ReadMap::len)
            || read_map.is_some_and(|map| !map.is_checked(&origin, origins))
        {
            return Err(CallFailure::ExpressionContinuationFootprint);
        }
        let proof = self
            .verifier
            .as_ref()
            .and_then(|verifier| {
                verifier.expression(&self.closure, &expression, &reference, read_map, limits)
            })
            .ok_or(CallFailure::ExpressionContinuationFootprint)?;
        let declaration = self
            .closure
            .expression_continuation_footprint(&expression)
            .ok_or(CallFailure::ExpressionContinuationFootprint)?;
        validate_qualification::<C>(
            proof,
            &declaration,
            None,
            Some(&reference),
            parameters.len(),
            limits,
        )
        .ok_or(CallFailure::ExpressionContinuationFootprint)?;
        let entry = Entry::Expression {
            expression,
            parameters,
            origin,
        };
        Ok(self.session(entry, limits, environment, origins, cursor, qualified))
    }

    pub(crate) fn session<'a, 'account>(
        &mut self,
        entry: Entry<C>,
        limits: SessionLimits,
        environment: &'a C::Environment,
        origins: &'a dyn CheckedOrigins,
        cursor: &'a mut Cursor<'account>,
        qualified: Qualifications,
    ) -> Session<'a, 'account, C> {
        let bindings = self.seal();
        Session::new(
            Arc::clone(&self.closure),
            bindings,
            qualified,
            entry,
            limits,
            environment,
            origins,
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

/// Establish the authority's independent facts against the adapter's claim,
/// the actual concrete layout, the supplied slots and the bound session limits.
fn validate_qualification<C: CheckedClosure>(
    proof: QualifiedContinuation,
    declared: &ContinuationFootprint,
    factory: Option<&dyn BodyFactory>,
    reference: Option<&ReferenceCursorBounds>,
    required_slots: usize,
    limits: SessionLimits,
) -> Option<VerifiedContinuation> {
    let host = factory.is_some();
    (proof.matches(declared, factory, limits)
        && (host || declared.continuation_bytes == mem::size_of::<C::Task>())
        && (host
            || reference.is_some_and(|bounds| {
                declared.work_items >= bounds.work_items
                    && declared.value_entries >= bounds.value_entries
                    && declared.loss_records >= bounds.loss_records
                    && declared.pending_arity >= bounds.pending_arity
                    && declared.binding_slots >= bounds.binding_slots
            }))
        && proof.admits_slots(required_slots)
        && frame_bytes::<C>(declared, host).is_some())
    .then_some(VerifiedContinuation(proof))
}
