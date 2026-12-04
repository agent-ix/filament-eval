// SPDX-License-Identifier: AGPL-3.0-or-later
//! The admission contract (FSL FR-402 "Admission refusals").

use core::fmt;

use crate::record::CaseRecord;

/// The five admission refusal codes, in the order FR-402 applies them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionCode {
    /// The compile of `source` with `dependencies` refused.
    CompileRefused,
    /// The compiled `package_id` differs from the record's.
    PackageMismatch,
    /// `function` names no function callable by name.
    UnknownFunction,
    /// A `generated_bodies` entry names no function of the unit.
    UnknownGeneratedBody,
    /// An `arguments` entry is not an FR-071 `WitnessValue`.
    MalformedArgument,
}

impl AdmissionCode {
    /// The code's wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CompileRefused => "compile_refused",
            Self::PackageMismatch => "package_mismatch",
            Self::UnknownFunction => "unknown_function",
            Self::UnknownGeneratedBody => "unknown_generated_body",
            Self::MalformedArgument => "malformed_argument",
        }
    }
}

/// The refusal of a whole run at its first case that cannot be admitted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionRefusal {
    /// The bundle's name.
    pub bundle: String,
    /// The refused case.
    pub case_id: String,
    /// The refusal code.
    pub code: AdmissionCode,
    /// The JSON pointer of the member.
    pub pointer: String,
    /// The compile's catalog code, for `compile_refused`.
    pub catalog_code: Option<String>,
}

impl fmt::Display for AdmissionRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} refused {} at {}",
            self.bundle,
            self.case_id,
            self.code.as_str(),
            self.pointer
        )
    }
}

impl std::error::Error for AdmissionRefusal {}

/// An implementation's way of turning a case into its checked input.
pub trait CaseAdmission {
    /// The implementation's checked input.
    type Checked;

    /// Admit one case of the bundle named `bundle`.
    ///
    /// # Errors
    ///
    /// The refusal that applies first, in FR-402's order.
    fn admit(&self, bundle: &str, case: &CaseRecord) -> Result<Self::Checked, AdmissionRefusal>;

    /// Admit every case before any is evaluated, refusing the whole run at the
    /// first case, in the order given, that cannot be admitted.
    ///
    /// # Errors
    ///
    /// The first case's refusal.
    fn admit_all(
        &self,
        bundle: &str,
        cases: &[CaseRecord],
    ) -> Result<Vec<Self::Checked>, AdmissionRefusal> {
        cases.iter().map(|case| self.admit(bundle, case)).collect()
    }
}
