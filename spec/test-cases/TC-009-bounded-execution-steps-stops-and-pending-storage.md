---
id: TC-009
title: "Count dispatches, report located stops and bound pending storage"
type: TC
relationships:
  - { target: ix://agent-ix/filament-eval/FR-020, type: verifies }
---
# TC-009: Count dispatches, report located stops and bound pending storage

## Description

Check FR-020's step replay, cancellation polling, pending-storage bound, stop
record and body-failure routes through the toy closure and host bodies of the
scheduler tests.

## Test Procedure

1. Trip a `Cancel` from a host body at a known resume in a nested call, in a
   tail call and in a resumed parent; record the stop; rerun on a fresh `Exec`
   with `StopAtStep` from the record.
2. Run with `StopAtStep` 1, and with a cancel tripped before the first step.
3. Cancel a tail-call recursion from a body with `Requested` and `Deadline`.
4. Run recursion, a wide operand list and a loss-producing sequence under a
   pending-storage limit at the measured need and one byte below; read the
   budget's live bytes after completion, stop, failure and a dropped session.
5. Stop at a failing nested node, in a stack deeper than 128 and inside a
   nested session; read the stop record and the frame stack height afterwards.
6. Match `BodyFailure` exhaustively; pass each kind of stop to `settle`; run a
   host body whose environment call observes a cancel.
7. Read `size_of::<Evaluation>()`.

8. Copy an operation table, a dispatch operation and formed units with `checked_copy` under a generous bound, under each smaller bound, under bounds for one and for sixteen parts, and under a cancelled handle.
9. Copy a checked body with `checked_copy` under a generous bound, under each smaller bound, under bounds for many names, location owners, nodes and arguments, for a large literal, and under a cancelled handle.
10. Copy a clause operation and an operation declaration with `checked_copy` under a generous bound, under each smaller bound, under bounds for many names, parameters and effect keys, and under a cancelled handle.
11. Copy a temporal clause, an aggregate conditions value and a temporal clause node with `checked_copy` under a generous bound, under each smaller bound, under bounds for many names, formula nodes, bodies, keys and claim entries, and under a cancelled handle.

## Expected Results

Step 1 gives equal stop records and no effect of the stopped dispatch. Step 2
stops at the root's first node with steps 1 in both runs. Step 3 reports the
observed cause at the next dispatch. Step 4 completes at the need and stops
with `WorkspaceLimit` and `requested` one above the bound below it, with zero
live bytes at each end. Step 5 gives the checked location, 128 frames with the
full depth, the outer frames of the nested session and the starting height.
Step 6 gives the four variants, the two `Err` routes and located stops for the
rest. Step 7 is within the stated bound. No test asserts a step count outside
the replay of a recorded stop. Step 8 gives equal copies, workspace limits with zero live bytes below the need, an admitting bound for N parts of at least N times one part's, and the observed cancel cause. Step 9 gives an equal copy with the source identity, workspace limits with zero live bytes below the need, an admitting bound that covers the names, owners, arena and arguments held at once, a large literal counted once, and the observed cancel cause. Step 10 gives equal copies, workspace limits with zero live bytes below the need, an admitting bound that covers the names, parameters and effect keys held at once, and the observed cancel cause.  Step 11 gives equal copies, workspace limits with zero live bytes below the need, an admitting bound that covers the names, formula nodes, bodies, keys and claim entries held at once, and the observed cancel cause.

## Status

Every step has tests. Step 1 to 3: `replay.rs`. Step 4: `pending_storage.rs` (suspended frames, operands, loss lists, live bytes after a body failure and a dropped session) and `stop_location.rs` (a denied delivery). Step 5: `stop_record.rs` and `stop_location.rs` (real origin tables, replay equality of the checked location). Step 6: `body_failure.rs`. Step 7: `layout_sizes.rs`. Step 8 and step 10: `checked_copy.rs` in `filament-checked`. Step 11: `checked_temporal_copy.rs` in `filament-checked`. Step 9: `checked_body_copy.rs` in `filament-checked`.

