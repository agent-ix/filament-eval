---
id: FR-018
title: Provide the evaluator corpus crate
type: FR
relationships:
  - target: ix://agent-ix/filament-spec-language/FR-402
    type: implements
---
# FR-018: Provide the evaluator corpus crate

## Description

The crate `filament-eval-corpus` SHALL hold the case record, its loader, the
admission contract, the compared record and the differential runner that FSL
FR-402 places beside the evaluation interface. FSL FR-402 owns the case
schema, the thirteen load refusals, the five admission refusals and the
compared-record forms; this requirement does not restate them. It states what
the crate itself is verified to do, with no evaluator of its own.

## Behavior

1. **Crate.** `filament-eval-corpus` is a `std` crate that forbids unsafe code
   and evaluates nothing. Its feature `charge-log` enables
   `filament-exact/test-support` and nothing else.
2. **Record.** `CaseRecord::line()` is the record's `quire-canonical` text
   followed by `\n`; `load(dir)` returns every record of a bundle unchanged or
   one `LoadRefusal` for the whole bundle, in the order FSL FR-402 gives. A
   missing bundle is a typed refusal, never an empty result.
3. **Compared record.** `ComparedRecord` is built from a run's
   `Result<Evaluation, CallFailure>` and its meter, is encoded as JCS bytes
   `{result, consumed, charges}`, and compares equal exactly when its bytes
   are equal. A completion that is neither `Boolean` nor `Integer` is
   `unencodable_value`.
4. **Runner.** `run_differential` takes the standard side and the `no_std`
   side as `&dyn CaseEvaluator`, runs every case of every bundle, and reports
   each divergent case by bundle and `case_id` with its pair and first
   differing RFC 6901 pointer. A case for which a side yields no record is a
   divergence. No option skips or tolerates a case, and a run of zero cases does not pass.
5. **Forms beyond FSL FR-402.** FR-402 lists no arm for a family's semantic
   incomplete result or for the `Admission`, `Body` and `Limit` call failures,
   so the compared record encodes them as follows. A `FamilyResult::Incomplete`
   is the outcome `{"arm": "family_incomplete", "code": <code>, "cause": <cause>}`
   from its `IncompleteCoded` catalog pair. A `CallFailure::Admission`, `Body`
   or `Limit` is `{"kind": "call_failure", "arm": "admission"}`, `"body"` or
   `"limit"`, with no payload member. The `ModelOperationClause` origin writes
   its clause kind as `clause_kind`, because `kind` names the origin variant.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-018-AC-1 | The crate's manifest satisfies FSL FR-402-AC-1: dependencies drawn from `filament-eval`, `filament-semantic-value`, `filament-exact`, `quire-canonical`, `serde` and `serde_json`, no FSL crate, `charge-log` enabling only `filament-exact/test-support`, and the crate forbids unsafe code. | Inspection |
| FR-018-AC-2 | A `CaseRecord`'s `line()` is its `quire-canonical` text plus `\n`, and `load` of a bundle holding that line returns the record unchanged; every `u64`, `usize` and kernel integer in the line is a canonical decimal string. | Test (TC-008) |
| FR-018-AC-3 | Each bundle FSL FR-402-AC-4 lists makes `load` refuse with that code, scope, line number and JSON pointer. | Test (TC-008) |
| FR-018-AC-4 | The compared record of a completed `Boolean`, a completed `Integer`, an incomplete, a refused, an undefined, a located outcome with losses and a `call_failure` of each payload arm has the FSL FR-402 form, in JCS bytes; a family semantic incomplete is `family_incomplete` with its code and cause, and `Admission`, `Body` and `Limit` failures carry no payload member (Behavior item 5). | Test (TC-008) |
| FR-018-AC-5 | A run that completes with a value that is neither `Boolean` nor `Integer` is refused `unencodable_value` naming the value's kind. | Test (TC-008) |
| FR-018-AC-6 | `charges` is `null` in a build without `charge-log` and in a run whose charge log was truncated, and is the ordered charge list otherwise. | Test (TC-008) |
| FR-018-AC-7 | Two compared records that differ report the RFC 6901 pointer of the first differing member in JCS member order with both values, and equal records report none. | Test (TC-008) |
| FR-018-AC-8 | A test-only `CaseEvaluator` that wraps a correct side and changes one `charges` entry's `sizes` makes `run_differential` report pair `std/no_std`, that case's `case_id`, and the first differing pointer under `/charges`, while every other case is still run; a side that yields no record for a case is reported as a divergence naming that side. A report of zero cases run is not a pass. | Test (TC-008) |
| FR-018-AC-9 | `load` of a directory with no `cases.jsonl` returns `missing_bundle`, and no differential run starts from it. | Test (TC-008) |

## Dependencies

- FSL FR-402 owns the corpus schema, the load and admission refusals, the compared-record forms and the harness that runs both evaluators.
- `quire-canonical` owns RFC 8785 encoding.
