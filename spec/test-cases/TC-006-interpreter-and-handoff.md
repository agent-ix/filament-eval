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
   dangling reference and each `Population<T>[3]` size.
8. Begin over an already cancelled handle, and over a handle cancelled at a
   later charge.
9. Evaluate over a counting environment.
10. Build for `thumbv7em-none-eabi` and read the manifest's dependency tree.
11. For each family, structured (S2b), numeric (S3), collections (S4) and
    environment (S5), evaluate each interpreted kind of the family over
    operands whose values and charges are derived by hand from the FSL
    per-node-kind table, and read the result and the ordered charge list.
12. Begin over an entry holding each kind of the typed-Unsupported set, one
    per case, and one entry holding two such kinds in different callables.

## Expected Results

Step 1 gives 2, -2, -2, 2, 1, -1, 1, -1, 0, 0, 10, -10, -10, 10. Step 2
completes with 100,000, is `Incomplete` at `w - 1` and completes at `w`; the
`count(3)` list has four `function.call` entries. Step 3 shows left-to-right
order and no charge for an operand not evaluated. Step 4 gives the hand-counted
peak and the callee's location with the chain's depth. Step 5 completes. Step 6
faults `outside-value-family` with nothing consumed. Step 7 refuses before any
charge as FR-016 states and faults `child-request-not-admitted` above the
declared maximum. Step 8 ends `Incomplete` at the stopping charge, not as a
failure. Step 9 shows the reads in program order. Step 10 succeeds and lists no
`construct` feature. Step 11 gives each kind's hand-derived result and charge
list. Step 12 returns `Unsupported` naming the kind's form and location before
any charge, and for the two-kind entry the first in clause-node order.

## Status

Planned in `crates/filament-eval/tests/interp_*.rs`.
