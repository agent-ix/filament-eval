---
id: TC-006
title: "Interpret checked closures and hand them over in process"
type: TC
relationships:
  - { target: ix://agent-ix/filament-eval/FR-015, type: verifies }
  - { target: ix://agent-ix/filament-eval/FR-016, type: verifies }
---
# TC-006: Interpret checked closures and hand them over in process

## Description

Check the interpreter's kinds, its call and charge behavior, its failure
before any charge, and the handoff of the views and environment. The tests
build their checked terms with `filament-checked`'s `construct` module and
state every expected value by hand from the spec, never from a recorded run.

## Test Procedure

1. Evaluate the fourteen signed integer expressions under the truncating law.
2. Run `count(100000)` on a 512 KiB thread at the measured spend `w`, at
   `w - 1` and again at `w`; run `count(3)` and read the charge list.
3. Run a two-argument call, a short-circuiting connective and an untaken `if`
   branch, and read the charge order.
4. Run a chain of interpreted callees and an `Undefined` outcome in a nested
   callee; read `peak_live_occurrences`, `location` and `frame_depth`.
5. Build a 100,000-long record list by recursion.
6. Begin over expressions holding each clause-only node kind.
7. Begin with an unknown identity, a wrong argument count, a wrong kind, a
   dangling reference, a cancelled handle and each `Population<T>[3]` size.
8. Evaluate over a counting environment.
9. Build for `thumbv7em-none-eabi` and read the manifest's dependency tree.

## Expected Results

Step 1 gives 2, -2, -2, 2, 1, -1, 1, -1, 0, 0, 10, -10, -10, 10. Step 2
completes with 100,000, is `Incomplete` at `w - 1` and completes at `w`; the
`count(3)` list has four `function.call` entries. Step 3 shows left-to-right
order and no charge for an operand not evaluated. Step 4 gives the hand-counted
peak and the callee's location with the chain's depth. Step 5 completes. Step 6
faults `outside-value-family` with nothing consumed. Step 7 refuses before any
charge as FR-016 states and faults `child-request-not-admitted` above the
declared maximum. Step 8 shows the reads in program order. Step 9 succeeds and
lists no `construct` feature.

## Status

Planned in `crates/filament-eval/tests/interp_*.rs`.
