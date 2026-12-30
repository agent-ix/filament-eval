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
   the session validates and runs; the interpreter
   never calls itself on the native stack in proportion to call depth or
   expression depth. Arguments of one application are evaluated left to right
   and a short-circuiting connective or an untaken `if` branch evaluates nothing
   for the operand it does not evaluate.
3. **No depth cap.** The bounds of an evaluation are the live-occurrence limit,
   the pending-storage limit (FR-020), cancellation and the caller's deadline. The interpreter has no depth
   constant, recursion fuel or yield count.
4. **Bounds.** Every value operation is made through `filament-exact`
   operations that take the execution's `Bounds`. Operations that retain an
   owner or perform size-dependent work also receive the execution's storage
   budget; operations on borrowed or inline values do not acquire storage
   solely to perform the operation. The interpreter keeps no charge or step
   ledger of its own (FR-020).
5. **Outside the value family.** A `Begin` over an expression holding a
   `Pre`, `NamedPopulation`, `PopulationObjects` or `History` node returns
   `CallFailure::Fault` with stage `filament-eval` and invariant
   `outside-value-family`, before any dispatch.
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
   order before any dispatch, so no corpus case skips silently. The coverage scan
   that finds it stays until the set is empty; a kind leaves the set only with
   a test that evaluates it.
7. **Build.** The crate builds for `thumbv7em-none-eabi` with the interpreter
   present.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-015-AC-1 | The fourteen signed integer expressions `7 div 3`, `-7 div 3`, `7 div -3`, `-7 div -3`, `7 rem 3`, `-7 rem 3`, `7 rem -3`, `-7 rem -3`, `0 div -3`, `0 rem -3`, `4 + 6`, `-4 - 6`, `-2 * 5` and `-(-10)`, built under the truncating division law, complete with `2`, `-2`, `-2`, `2`, `1`, `-1`, `1`, `-1`, `0`, `0`, `10`, `-10`, `-10` and `10`. | Test (TC-006) |
| FR-015-AC-2 | The recursive `count` program called with 100,000 on a 512 KiB thread completes with 100,000 and no depth constant is named in the crate; under a pending-storage limit one byte below its measured need it stops with `PhysicalStop::WorkspaceLimit`, and at the need it completes. | Test (TC-006) |
| FR-015-AC-3 | `count(3)` makes four applications, one per source application including the root; in a two-argument call the first argument is evaluated before the second; `a and b` with a false `a` and `if` with an untaken branch evaluate nothing for the operand not evaluated. | Test (TC-006) |
| FR-015-AC-4 | A call chain of interpreted callees reports the hand-counted `peak_live_occurrences`; an `Undefined` or stopped outcome that arises in a nested callee reports that callee's `location` and the `StopRecord.depth` of the call chain above the selected frame. | Test (TC-006) |
| FR-015-AC-5 | A recursive function that builds a 3,000-long `record List { head; tail: List? }` value through `Record` and `If` nodes, an optional `tail` held as a present or null record slot, completes on a 256 KiB thread that also builds a 6,000-long one, and its value holds 3,000 records. The depth is bounded by the kernel record constructor, which walks the value it admits; native recursion would grow the stack with depth, and the stack here does not. | Test (TC-006) |
| FR-015-AC-6 | A `Begin` over each of `Pre`, `NamedPopulation`, `PopulationObjects` and `History` returns `Fault(filament-eval, outside-value-family)` and takes no dispatch. | Test (TC-006) |
| FR-015-AC-7 | `cargo build -p filament-eval --target thumbv7em-none-eabi` and `cargo clippy -p filament-eval --lib --target thumbv7em-none-eabi -- -D warnings` succeed, and the interpreter's source names no `fsl_` item and no `std` path. | Inspection |
| FR-015-AC-8 | Each structured kind the interpreter handles (`let`, `field`, `tuple`, `tuple_project`, `index`, `value`, `present`, `case`, `union_value`) completes over hand-chosen operands with the value that FSL FR-262 and FR-403 give for it; an absent field, tuple position or index the node makes undefined or refused returns that outcome at the node's location. | Test (TC-006) |
| FR-015-AC-9 | Each numeric kind the interpreter handles (`divide`, `rational`, `rational_negate`, `decimal`, `decimal_negate`, `convert_decimal`, `ieee`, `ieee_square_root`, both `ieee_fma` widths, `ieee_numeric_equality`, `ieee_total_order`, `ieee_bit_identical`, `ieee_to_rational`, `quantity`, `quantity_scale`, `quantity_scale_div`, `quantity_negate`, `quantity_power` and `convert_scalar`) completes over hand-derived operands with the value and losses that the spec gives, and a refusal or undefined result is returned at the node's location. | Test (TC-006) |
| FR-015-AC-10 | Each collection kind the interpreter handles (`collection`, `flatten`, `fold`, `size`, `contains`, `bytes_length`, `bytes_concat`, `drop_first`, `remove_one`, and `query` other than over `Visit::Only`) completes over hand-chosen collections with the hand-derived value, and a result outside the declared type is refused at the node's location. | Test (TC-006) |
| FR-015-AC-11 | An `imported_call` node evaluates its arguments left to right and makes one child request to its callee, whose evaluation it delivers; a `protocol_reference` node ends the frame with the family refusal `ProtocolReferenceUnsupported` and a `step_read` node with `StepReadNoProtocolPosition`, each at the node's location and with no further dispatch. | Test (TC-006) |
| FR-015-AC-12 | An entry holding any node kind of the typed-Unsupported set in Behavior item 6 returns `CallFailure::Unsupported` for the interpreter backend naming that kind's form name and location, before any dispatch; with two such kinds in different callables it names the first in clause-node order, and an entry with none of them is not refused. | Test (TC-006) |

## Dependencies

- FSL FR-403 states the interpreter's behavior; FSL FR-262 owns the interface and its programs.
- [FR-016](FR-016-in-process-handoff-and-closure-only-environment.md) owns how the interpreter is handed its checked terms and environment.
- `filament-checked` supplies the checked terms; `filament-exact` owns the value bounds, storage budgets and kernel operations.
