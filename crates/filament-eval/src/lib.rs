// SPDX-License-Identifier: AGPL-3.0-or-later
//! `filament-eval`: the shared evaluation-core interface, at ADR-011 layer E.
//!
//! An evaluator implementation supplies the contract for one checked closure
//! ([`CheckedClosure`]); this crate owns everything around it: the registry
//! of resumable host bodies ([`Registry`]), the opaque [`Session`] that
//! begins an application and steps it one finite transition at a time, and
//! the evaluation result vocabulary ([`Evaluation`], [`CallFailure`],
//! [`FamilyOutcome`]).
//!
//! Each application has one [`Session`] bound to the caller's exclusive
//! `filament_exact::accounting_v2::Cursor`. Interpreted transitions and host
//! body transitions receive that same cursor through [`CheckedClosure::advance`]
//! and [`Body::resume`]. The evaluator exposes no accounting-policy selector.
//!
//! # One scheduler, two kinds of body
//!
//! Interpreted checked code and registered host bodies run on one explicit
//! heap task stack, so no evaluation step recurses on the native stack in
//! proportion to call depth, and there is no depth ceiling: the bounds are the
//! logical work grants in the caller-provided accounting stream and the
//! application's live-occurrence limit ([`SessionLimits`], FR-011 and
//! [`LiveContext`], FR-013). A
//! body that applies a callee never calls an evaluator. It returns a
//! [`ChildRequest`] and is suspended; the scheduler validates the request,
//! grants `function.call`, runs the callee and delivers its [`Evaluation`]
//! to the suspended body exactly once.
//!
//! # Checking authority
//!
//! A registry binds a factory to an exact callable identity and signature
//! already admitted in its checked closure. Registration mints no checked
//! authority and resolves no name: the leaf compares [`filament_exact::NodeKey`]s.
//!
//! The crate is `no_std` with `alloc`, has no `std` feature, and forbids
//! unsafe code. It names no item of the FSL compiler, package, model, routing
//! or replay crates.
#![no_std]
#![deny(unused_crate_dependencies)]

extern crate alloc;

pub mod accounting;
mod body;
pub mod bytes;
mod cause;
mod closure;
pub mod collection;
mod integer;
pub mod interp;
mod live_context;
mod origins;
mod prepare_limit;
mod registry;
mod result;
mod session;
mod signature;
mod unsupported;

pub use body::{
    BackingBound, Body, BodyFactory, BodyFailure, BoundBasis, ChildRequest, ContinuationFootprint,
    HeapBound, QualifiedContinuation, Resume, Transition,
};
pub use cause::{
    PreconditionFailure, ProtocolReferenceUnsupported, ReferenceUnresolved, StateModelUndefined,
    StepIdentityProjectRefusal, StepIdentityProjectRefused, StepReadNoProtocolPosition,
};
pub use closure::{CheckedClosure, ContinuationVerifier, ReferenceCursorBounds, RequestRefusal};
pub use filament_semantic_value::admission::ObservationAdmission;
pub use integer::modulo;
pub use interp::structured::project_step_identity;
pub use live_context::LiveContext;
pub use origins::{
    CheckedExpressionOrigins, CheckedOrigin, CheckedOriginMaps, CheckedOrigins, OriginScope,
};
pub use prepare_limit::{PrepareLimitReached, PrepareSetting};
pub use registry::{Admission, Registry};
pub use result::{
    CallAdmissionFailure, CallAdmissionLocus, CallAdmissionRecord, CallFailure, EvalOutcome,
    Evaluation, FamilyOutcome, FamilyResult,
};
pub use session::{Progress, Session, SessionLimits, DEFAULT_LIVE_OCCURRENCES};
pub use signature::Signature;
pub use unsupported::{
    EnvironmentRefusal, ExecutionBackendChoice, UnsupportedCause, UnsupportedEntry,
    UnsupportedPayload, UntranslatableConstruct,
};
