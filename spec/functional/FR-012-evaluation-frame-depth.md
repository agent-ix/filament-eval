---
id: FR-012
title: Report the call depth at which an evaluation's outcome arose
type: FR
relationships:
  - target: ix://agent-ix/filament-spec-language/FR-100
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-098
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-262
    type: implements
---
# FR-012: Report the call depth at which an evaluation's outcome arose

## Description

A non-completed `Evaluation` SHALL carry, in its `StopRecord` (FR-020),
`depth: u32`: the number of call frames open above the selected
application's own frame when its outcome arose. It is 0 for an outcome of the
selected function's own body (or the expression root's own expression), 1 for
one inside a function that body calls, and one more for each further nested
call, a recursive call of the same function included. A completed
evaluation has no stop record, which reads as depth 0.

## Rationale

An `ExpressionLocation` names a place in a body and no frame, so in a
recursive function the same location is reached at every depth. A replay that
must tell the selected call's own stop at a site from a nested call's stop at
that same site needs the depth with the location. The session owns the frame
stack, so it is the one producer that can state the depth without a consumer
re-running the call.

## Behavior

1. The selected application's frame is the root call's frame for
   `begin_call` and the expression root's frame for `begin_expression`. Every
   call frame the session pushes above it, interpreted or registered host
   body, counts one level, and so does every frame a body opens inside one
   transition (FR-013 item 4).
2. A body does not return a depth. The frames a body holds open inside one
   transition are the open frames of its `LiveContext`. The depth counts them
   at the moment the stop arises: a stop the body originates at a refused
   `open` counts the frames it held at that refusal, though it closes them
   before it returns, and a nested session begun inside the transition
   (`LiveContext::nested`) carries them as `held_frames`, so its stops count
   the outer body's open frames above the selected frame. A transition that
   ends without a stop records them against the body's frame for the next
   one.
3. The depth is read from the frame stack the one `Exec` owns (FR-020) at the
   moment the stop arises: the frames above the selected frame, each held-open
   frame of every frame included. The session never adds to a delivered
   evaluation; a non-completed evaluation a body returns without a stop record
   receives the record of the frame it ends in, and a propagated child
   evaluation keeps the record it already has. A live-occurrence stop a frame
   returns is not delivered: it ends the application with the depth FR-013
   item 9 states.
4. A stop the session itself produces at a call site, a reached
   live-occurrence limit (FR-011), arises in the calling frame: its
   `depth` is the number of call frames open above the selected frame at
   that moment (0 when the stopped call is the root call or a call made by the
   selected frame's body). The frame stack is the one `Exec` owns (FR-020), so
   a stop inside a nested session counts the outer frames too.
5. The count saturates at `u32::MAX`; a deeper outcome reports `u32::MAX`.
6. `depth` belongs to the in-process `Evaluation` only; it adds no
   member to any outcome document and does not change `location`, `losses` or
   the outcome.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-012-AC-1 | A completed root call's terminal `Evaluation` has `depth` 0, as does a completed child evaluation delivered to its caller. | Test (TC-004) |
| FR-012-AC-2 | With host body `A` relaying directly to host body `B`, which relays directly to the interpreted `boom` that is undefined at its own body, `begin_call(boom)` returns `depth` 0, `begin_call(B)` 1 and `begin_call(A)` 2, each with the same `location` of `boom`'s undefined site. | Test (TC-004) |
| FR-012-AC-3 | For a recursive interpreted function `d` that is undefined at one site when its argument is 1 and otherwise calls `d(n - 1)` and propagates, `d(1)`, `d(2)` and `d(3)` return `Undefined` at that same `location` with `depth` 0, 1 and 2, and `d(0)` completes with `depth` 0; an expression root that calls `d(1)` returns `depth` 1. | Test (TC-004) |
| FR-012-AC-4 | A live-occurrence stop at the root call reports `depth` 0, and one at the call the third nested frame makes (the selected frame and two callees open) reports `depth` 2. | Test (TC-004) |

## Dependencies

- FSL FR-100 "The call depth of an outcome" owns the field's meaning, and FR-098 its use by the replay executor, which observes a claim-site stop only at `depth` 0.
- FSL FR-262 owns the session's frame stack.
- FSL's checked closure (`fsl-eval`) originates and propagates body evaluations under rule 2.
