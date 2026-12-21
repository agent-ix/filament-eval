// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-018 (TC-008): the differential runner.

mod support;

use std::cell::RefCell;

use filament_eval::Evaluation;
use filament_eval::FamilyOutcome;
use filament_eval_corpus::{
    run_differential, Bundle, CaseEvaluator, CaseKey, CaseRecord, ComparedRecord, DivergenceKind,
    LoadCode, NoRecord, Pair, Side,
};
use filament_exact::{
    Bounds, Cancel, Integer, Outcome, StorageBudget, StorageClass, Value, ValueLimits,
};
use ix_trace_rs::trace;
use serde_json::json;
use support::{case, Bundle as Scratch};

/// A fixed evaluator: every case completes with an integer, the case's
/// position in the alphabet (`a` -> 1, `b` -> 2, ...).
struct Fixed;

impl CaseEvaluator for Fixed {
    fn evaluate(&self, key: CaseKey<'_>, _case: &CaseRecord) -> Result<ComparedRecord, NoRecord> {
        let size = i64::from(key.case_id.as_bytes()[0] - b'a') + 1;
        let run = Ok(Evaluation {
            outcome: FamilyOutcome::Evaluated(Outcome::Completed(Value::Integer(Integer::from(
                size,
            )))),
            location: None,
            losses: Vec::new(),
            stop: None,
            peak_live_occurrences: 0,
        });
        let bounds = Bounds::new(
            ValueLimits {
                integer_bits: u64::MAX,
                decimal_digits: u64::MAX,
                scale_expansion: u64::MAX,
                text_input_bytes: u64::MAX,
                text_scalars: u64::MAX,
                normalized_scalars: u64::MAX,
                unit_edges: u64::MAX,
                value_occurrences: u64::MAX,
            },
            Cancel::new(),
        );
        let storage = StorageBudget::new(StorageClass::Workspace, u64::MAX);
        ComparedRecord::build(&run, &bounds, &storage).map_err(|error| NoRecord {
            reason: error.to_string(),
        })
    }
}

/// Wraps a real side and changes the result of every case except `a`.
struct Wrong<'a> {
    inner: &'a dyn CaseEvaluator,
    seen: RefCell<Vec<String>>,
}

impl CaseEvaluator for Wrong<'_> {
    fn evaluate(&self, key: CaseKey<'_>, case: &CaseRecord) -> Result<ComparedRecord, NoRecord> {
        self.seen.borrow_mut().push(key.case_id.to_owned());
        let record = self.inner.evaluate(key, case)?;
        if key.case_id == "a" {
            return Ok(record);
        }
        let mut value = record.as_value().clone();
        value["result"]["outcome"]["value"]["integer"] = json!("99");
        ComparedRecord::from_value(value).ok_or(NoRecord {
            reason: "form".to_owned(),
        })
    }
}

/// A side that produces no record for the case `b`.
struct Silent;

impl CaseEvaluator for Silent {
    fn evaluate(&self, key: CaseKey<'_>, case: &CaseRecord) -> Result<ComparedRecord, NoRecord> {
        if key.case_id == "b" {
            return Err(NoRecord {
                reason: "stack overflow".to_owned(),
            });
        }
        Fixed.evaluate(key, case)
    }
}

fn bundle(name: &str, ids: &[&str]) -> Bundle {
    Bundle {
        name: name.to_owned(),
        cases: ids.iter().map(|id| case(id)).collect(),
    }
}

#[trace("TC-008", "FR-018-AC-8")]
#[test]
fn wrong_evaluator_stub_names_the_first_differing_case() {
    let bundles = [bundle("checked-in", &["a", "b", "c"])];
    let clean = run_differential(&bundles, &Fixed, &Fixed);
    assert!(clean.passed());
    assert_eq!(clean.cases_run, 3);

    let wrong = Wrong {
        inner: &Fixed,
        seen: RefCell::new(Vec::new()),
    };
    let report = run_differential(&bundles, &Fixed, &wrong);
    assert!(!report.passed());
    // Every case ran, after the first divergence too.
    assert_eq!(report.cases_run, 3);
    assert_eq!(*wrong.seen.borrow(), ["a", "b", "c"]);
    // `b` is the first case that differs; `c` is reported after it.
    let ids: Vec<&str> = report
        .divergences
        .iter()
        .map(|d| d.case_id.as_str())
        .collect();
    assert_eq!(ids, ["b", "c"]);
    let first = report.first_divergence().expect("a divergence");
    assert_eq!(first.bundle, "checked-in");
    let DivergenceKind::Differs { pair, difference } = &first.kind else {
        panic!("expected a differing record, got {first:?}");
    };
    assert_eq!(*pair, Pair::StdNoStd);
    assert_eq!(difference.pointer, "/result/outcome/value/integer");
    // Std recorded size 2 for `b`; the wrong side says 99.
    assert_eq!(difference.left.as_deref(), Some(r#""2""#));
    assert_eq!(difference.right.as_deref(), Some(r#""99""#));

    // A side with no record for one case is a divergence naming that side.
    let report = run_differential(&bundles, &Fixed, &Silent);
    assert_eq!(report.cases_run, 3);
    assert_eq!(
        report
            .divergences
            .iter()
            .map(|d| (&d.case_id[..], d.kind.clone()))
            .collect::<Vec<_>>(),
        [(
            "b",
            DivergenceKind::NoRecord {
                side: Side::NoStd,
                reason: "stack overflow".to_owned()
            }
        )]
    );
}

#[trace("TC-008", "FR-018-AC-9")]
#[test]
fn a_missing_corpus_fails_through_load() {
    let empty = Scratch::empty_dir("no-corpus");
    let refused = Bundle::load("checked-in", empty.path()).expect_err("no cases.jsonl");
    assert_eq!(refused.code, LoadCode::MissingBundle);
}

#[test]
fn a_run_of_zero_cases_does_not_pass() {
    let none = run_differential(&[], &Fixed, &Fixed);
    assert_eq!(none.cases_run, 0);
    assert!(none.divergences.is_empty());
    assert!(!none.passed());

    let empty = [bundle("checked-in", &[])];
    assert!(!run_differential(&empty, &Fixed, &Fixed).passed());
}
