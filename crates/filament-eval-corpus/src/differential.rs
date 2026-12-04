// SPDX-License-Identifier: AGPL-3.0-or-later
//! The differential runner (FSL FR-402 "The harness and its pass criterion").

use core::fmt;
use std::path::Path;

use crate::compared::{ComparedRecord, Difference};
use crate::load::{load, LoadRefusal};
use crate::record::CaseRecord;

/// A loaded bundle and its name in the run (`checked-in`, `generated`,
/// `external`).
#[derive(Clone, Debug)]
pub struct Bundle {
    /// The bundle's name.
    pub name: String,
    /// Its cases in ascending `case_id` order.
    pub cases: Vec<CaseRecord>,
}

impl Bundle {
    /// Load the bundle in `dir` under `name`.
    ///
    /// # Errors
    ///
    /// The bundle's [`LoadRefusal`]; a refused bundle never joins a run.
    pub fn load(name: &str, dir: &Path) -> Result<Self, LoadRefusal> {
        Ok(Self {
            name: name.to_owned(),
            cases: load(dir)?,
        })
    }
}

/// A case's key in a run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaseKey<'a> {
    /// The bundle's name.
    pub bundle: &'a str,
    /// The case's id.
    pub case_id: &'a str,
}

/// Why an evaluator produced no record for an admitted case.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NoRecord {
    /// What went wrong: a panic, a host stack overflow, `unencodable_value`.
    pub reason: String,
}

/// One side of a differential run: an evaluator over admitted cases.
pub trait CaseEvaluator {
    /// Evaluate one admitted case with a fresh meter at its limits.
    ///
    /// # Errors
    ///
    /// [`NoRecord`] when the run produced no compared record.
    fn evaluate(&self, key: CaseKey<'_>, case: &CaseRecord) -> Result<ComparedRecord, NoRecord>;
}

/// The pair of records that differed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pair {
    /// The standard reference against the `no_std` implementation.
    StdNoStd,
    /// The case's recorded expectation against the standard reference.
    ExpectedStd,
}

impl Pair {
    /// The pair's name in a report line.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StdNoStd => "std/no_std",
            Self::ExpectedStd => "expected/std",
        }
    }
}

/// An evaluator side.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    /// The standard reference.
    Std,
    /// The `no_std` implementation.
    NoStd,
}

impl Side {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Std => "std",
            Self::NoStd => "no_std",
        }
    }
}

/// How a case diverged.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DivergenceKind {
    /// Two records differ at `difference`.
    Differs {
        /// The pair that differed.
        pair: Pair,
        /// The first differing member.
        difference: Difference,
    },
    /// A side produced no record.
    NoRecord {
        /// The side.
        side: Side,
        /// Why.
        reason: String,
    },
}

/// One divergent case.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Divergence {
    /// The case's bundle.
    pub bundle: String,
    /// The case's id.
    pub case_id: String,
    /// How it diverged.
    pub kind: DivergenceKind,
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}: ", self.bundle, self.case_id)?;
        match &self.kind {
            DivergenceKind::Differs { pair, difference } => {
                let show =
                    |value: &Option<String>| value.clone().unwrap_or_else(|| "absent".to_owned());
                write!(
                    f,
                    "{} differ at {}: {} vs {}",
                    pair.as_str(),
                    difference.pointer,
                    show(&difference.left),
                    show(&difference.right)
                )
            }
            DivergenceKind::NoRecord { side, reason } => {
                write!(f, "{} produced no record: {reason}", side.as_str())
            }
        }
    }
}

/// The result of a run: every case was run, whatever diverged.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    /// The number of cases run.
    pub cases_run: usize,
    /// The divergent cases in run order.
    pub divergences: Vec<Divergence>,
}

impl Report {
    /// Whether the run passed: at least one case ran and none diverged. A run
    /// of zero cases proves nothing, so it does not pass.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.cases_run > 0 && self.divergences.is_empty()
    }

    /// The first divergent case in run order.
    #[must_use]
    pub fn first_divergence(&self) -> Option<&Divergence> {
        self.divergences.first()
    }
}

fn judge(
    std: Result<ComparedRecord, NoRecord>,
    no_std: Result<ComparedRecord, NoRecord>,
    expected: Option<&ComparedRecord>,
) -> Option<DivergenceKind> {
    let (std, no_std) = match (std, no_std) {
        (Ok(std), Ok(no_std)) => (std, no_std),
        (Err(missing), _) => {
            return Some(DivergenceKind::NoRecord {
                side: Side::Std,
                reason: missing.reason,
            })
        }
        (_, Err(missing)) => {
            return Some(DivergenceKind::NoRecord {
                side: Side::NoStd,
                reason: missing.reason,
            })
        }
    };
    if let Some(difference) = std.difference(&no_std) {
        return Some(DivergenceKind::Differs {
            pair: Pair::StdNoStd,
            difference,
        });
    }
    let expected = expected?;
    let both_logged =
        !expected.as_value()["charges"].is_null() && !std.as_value()["charges"].is_null();
    expected
        .difference_on(&std, both_logged)
        .map(|difference| DivergenceKind::Differs {
            pair: Pair::ExpectedStd,
            difference,
        })
}

/// Run every case of every bundle, in the order given, through both sides,
/// and report each divergence. No case is skipped after a divergence.
#[must_use]
pub fn run_differential(
    bundles: &[Bundle],
    std: &dyn CaseEvaluator,
    no_std: &dyn CaseEvaluator,
) -> Report {
    let mut report = Report::default();
    for bundle in bundles {
        for case in &bundle.cases {
            let key = CaseKey {
                bundle: &bundle.name,
                case_id: case.case_id(),
            };
            report.cases_run += 1;
            let verdict = judge(
                std.evaluate(key, case),
                no_std.evaluate(key, case),
                case.members().expected.as_ref(),
            );
            if let Some(kind) = verdict {
                report.divergences.push(Divergence {
                    bundle: bundle.name.clone(),
                    case_id: case.case_id().to_owned(),
                    kind,
                });
            }
        }
    }
    report
}
