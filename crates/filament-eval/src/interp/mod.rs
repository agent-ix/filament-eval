// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `no_std` evaluator over checked terms (FR-403).
//!
//! One explicit-frame machine: a callable's body runs as a heap work stack
//! and a heap value stack, one [`machine::Task`] per application, and a source
//! application is returned to the FR-262 scheduler as a child request, so no
//! step recurses on the native stack in proportion to input depth and there is
//! no depth ceiling. The only bound is the `work_units` fuel of the one meter
//! and the session's live-occurrence limit.
//!
//! The nodes are split into families; [`dispatch`] holds the one exhaustive
//! match over every checked node kind and delegates to the family that
//! evaluates it.

// The machine interface is complete before every family uses it.
#![allow(dead_code)]

pub mod clause;
pub mod env;
pub mod input;
pub mod view;

pub(crate) mod admit;
mod closure;
pub(crate) mod collections;
pub(crate) mod control;
pub(crate) mod coverage;
pub(crate) mod dispatch;
pub(crate) mod environment_nodes;
pub(crate) mod integer;
pub(crate) mod machine;
pub(crate) mod numeric;
pub(crate) mod records;
pub(crate) mod structured;

pub use closure::FunctionClosure;
pub use machine::Task as InterpTask;
