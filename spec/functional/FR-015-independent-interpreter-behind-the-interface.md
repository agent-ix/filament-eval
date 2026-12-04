---
id: FR-015
title: Interpret checked closures behind the evaluation interface
type: FR
relationships:
  - target: ix://agent-ix/filament-spec-language/FR-403
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-262
    type: implements
  - target: ix://agent-ix/filament-eval/FR-016
    type: depends_on
---
# FR-015: Interpret checked closures behind the evaluation interface

## Description

`filament-eval` SHALL carry a second, independent implementation of its own
`CheckedClosure` interface: an interpreter that reads the checked terms of
`filament-checked` and runs them as one frame of the shared session. It is
`no_std` with `alloc`, forbids unsafe code and names no item of the FSL
compiler, package, model, routing or replay crates, and it calls no evaluator
of the FSL std reference. FSL FR-402 compares it with that reference over one
corpus; FSL FR-403 states the behavior it must reproduce. This requirement
states only what the interpreter, as a provider, is verified to do on its own.

## Behavior

1. **Kinds.** The interpreter evaluates the checked node kinds `Literal`,
   `Local`, `Coerce`, `If`, `Arithmetic`, `IntegerDivision`, `Negate`,
   `Order`, `Equality`, `Connective`, `Not`, `Call`, `Record` and
   `OptionSome` (the `some(..)` constructor of an `Option<T>` value, which the
   recursive list build does not need). Integer `div` and `rem` follow the division law the checked
   term carries; the interpreter chooses none.
2. **Calls.** Each source application of a callable is a child request that
   the session validates, charges as `function.call` and runs; the interpreter
   never calls itself on the native stack in proportion to call depth or
   expression depth. Arguments of one application are evaluated left to right
   and a short-circuiting connective or an untaken `if` branch charges nothing
   for the operand it does not evaluate.
3. **No depth cap.** The bounds of an evaluation are the `work_units` fuel and
   the live-occurrence limit of the session. The interpreter has no depth
   constant, recursion fuel or yield count.
4. **Charges.** Every charge is made by the kernel meter through
   `filament-exact` operations and `function.call`. The interpreter keeps no
   charge log of its own.
5. **Outside the value family.** A `Begin` over an expression holding a
   `Pre`, `NamedPopulation`, `PopulationObjects` or `History` node returns
   `CallFailure::Fault` with stage `filament-eval` and invariant
   `outside-value-family`, before any charge.
6. **Typed Unsupported.** Every checked node kind is interpreted except the
   following, which the FSpec leaves unspecified or whose environment contract
   is missing (form names as `CallFailure::Unsupported` reports them): `seq`
   and `reference_literal`; `map`, `convert_collection` and `query` over
   `Visit::Only`; `convert_text`; `order` over the float, enum, text and
   quantity kinds (only integers, rationals and decimals are ordered here);
   `named_population`; and `attribute`, `navigate`, `place_reference`,
   `place_presence`, `slot_presence`, `all_instances`, `lookup`, `reaches`,
   `reaches_end` and `dispatch`. An entry holding any of them returns
   `CallFailure::Unsupported` naming the first such construct in clause-node
   order before any charge, so no corpus case skips silently. The coverage scan
   that finds it stays until the set is empty; a kind leaves the set only with
   a test that evaluates it.
7. **Build.** The crate builds for `thumbv7em-none-eabi` with the interpreter
   present.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-015-AC-1 | The fourteen signed integer expressions `7 div 3`, `-7 div 3`, `7 div -3`, `-7 div -3`, `7 rem 3`, `-7 rem 3`, `7 rem -3`, `-7 rem -3`, `0 div -3`, `0 rem -3`, `4 + 6`, `-4 - 6`, `-2 * 5` and `-(-10)`, built under the truncating division law, complete with `2`, `-2`, `-2`, `2`, `1`, `-1`, `1`, `-1`, `0`, `0`, `10`, `-10`, `-10` and `10`. | Test (TC-006) |
| FR-015-AC-2 | The recursive `count` program called with 100,000 on a 512 KiB thread completes with 100,000 at a `work_units` limit `w` equal to its measured spend, is `Incomplete` at `w - 1`, and completes again at `w`; no depth constant is named in the crate. | Test (TC-006) |
| FR-015-AC-3 | `count(3)` records exactly four `function.call` charges, one per source application including the root; in a two-argument call the first argument's charges precede the second's; `a and b` with a false `a` and `if` with an untaken branch record no charge for the operand not evaluated. | Test (TC-006) |
| FR-015-AC-4 | A call chain of interpreted callees reports the hand-counted `peak_live_occurrences`; an `Undefined` or `Incomplete` outcome that arises in a nested callee reports that callee's `location` and the `frame_depth` of the call chain above the selected frame. | Test (TC-006) |
| FR-015-AC-5 | A recursive function that builds a 100,000-long `record List { head; tail: List? }` value through `Record` and `If` nodes, an optional `tail` held as a present or null record slot, completes on a 512 KiB thread, and its value holds 100,000 records. | Test (TC-006) |
| FR-015-AC-6 | A `Begin` over each of `Pre`, `NamedPopulation`, `PopulationObjects` and `History` returns `Fault(filament-eval, outside-value-family)` and leaves the meter's consumed counters at zero. | Test (TC-006) |
| FR-015-AC-7 | `cargo build -p filament-eval --target thumbv7em-none-eabi` and `cargo clippy -p filament-eval --lib --target thumbv7em-none-eabi -- -D warnings` succeed, and the interpreter's source names no `fsl_` item and no `std` path. | Inspection |

## Dependencies

- FSL FR-403 states the interpreter's behavior; FSL FR-262 owns the interface, its charge rules and its programs.
- [FR-016](FR-016-in-process-handoff-and-closure-only-environment.md) owns how the interpreter is handed its checked terms and environment.
- `filament-checked` supplies the checked terms; `filament-exact` owns the charge points and kernel operations.
