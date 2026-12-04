---
id: TC-008
title: "Load, encode and compare evaluator corpus records"
type: TC
relationships:
  - { target: ix://agent-ix/filament-eval/FR-018, type: verifies }
---
# TC-008: Load, encode and compare evaluator corpus records

## Description

Check the corpus crate's record, loader, compared record and differential
runner with hand-written bundles and hand-built evaluations. The crate has no
evaluator, so the tests supply fixed evaluators and a deliberately wrong one.

## Test Procedure

1. Build a `CaseRecord`, read its `line()` and `load` it back.
2. Load each bundle FSL FR-402-AC-4 lists and read the refusal.
3. Build a compared record from each outcome arm, from a completion with a
   text value, from a truncated charge log and from a meter without a log.
4. Compare two records that differ in one member and two that are equal.
5. Run `run_differential` over two bundles with a correct pair, then with a
   wrapper that changes one charge size, then with a side that yields no
   record for one case.
6. Load a directory with no `cases.jsonl`.

## Expected Results

Step 1 gives the JCS text plus `\n` and the same record. Step 2 gives each
stated code, scope, line and pointer. Step 3 gives the FSL FR-402 forms,
`unencodable_value` naming `text`, and `null` charges. Step 4 gives the
first differing pointer with both values, and none. Step 5 passes, then
reports the first differing case with pair `std/no_std` and a `/charges`
pointer while running every other case, then reports the missing side. Step 6
refuses `missing_bundle`.

## Status

Planned in `crates/filament-eval-corpus/tests/{load,compared,differential}.rs`.
