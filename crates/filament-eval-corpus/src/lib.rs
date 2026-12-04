// SPDX-License-Identifier: AGPL-3.0-or-later
//! `filament-eval-corpus`: the evaluator corpus (FR-018, FSL FR-402).
//!
//! The crate holds the case record and its loader, the admission contract an
//! evaluator implements, the compared record of one run and the differential
//! runner that pairs two evaluators' records. It evaluates nothing: an
//! evaluator is supplied through [`CaseEvaluator`].
//!
//! Every JSON text is produced by `quire-canonical` (RFC 8785), and every
//! integer is written as a canonical decimal string.

mod admission;
mod compared;
mod differential;
mod encode;
mod load;
mod record;

pub use admission::{AdmissionCode, AdmissionRefusal, CaseAdmission};
pub use compared::{ComparedRecord, Difference, Unencodable};
pub use differential::{
    run_differential, Bundle, CaseEvaluator, CaseKey, Divergence, DivergenceKind, NoRecord, Pair,
    Report, Side,
};
pub use encode::EncodeError;
pub use load::{load, LoadCode, LoadRefusal, LoadScope};
pub use record::{
    CaseMembers, CaseRecord, Dependency, PackageId, Source, SourceLabels, SourceRef, FORMAT,
};
