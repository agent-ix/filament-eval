---
id: FR-020
title: Count dispatches, report located stops and bound pending storage
type: FR
---
# FR-020: Count dispatches, report located stops and bound pending storage

## Description

An execution of `filament-eval` SHALL run under one immutable `Bounds` and
two storage budgets, count its dispatches with one step counter, poll
cancellation once per dispatch, bound the storage of its suspended tasks,
pending operands and loss lists, and report every non-completed outcome with a
stop record naming the checked location, the frame stack and the step.

## Rationale

A time or cancel stop is not deterministic, so a user needs to know where it
happened, and a developer needs to reproduce it on the same build. One plain
step counter gives both without becoming a contract: nothing but a replay of
the same stop may depend on its value.

## Behavior

### The execution context

1. `Exec` SHALL be the one context every evaluation entry takes in place of a
   meter. It holds `&Bounds`, the pending and builder `StorageBudget`s, the
   `CheckedOrigins` source, the step counter and the frame stack. A nested
   session begun by a host body reborrows the same `Exec`. The storage bounds
   are parameters of `Exec` construction; `SessionLimits` carries no storage
   bound.
   When a caller supplies one `StorageBudget` to `Exec::new_with_storage`, the
   builder and pending paths SHALL share that budget's ledger. Their combined
   live bytes SHALL be checked against the caller's bound, and a denial SHALL
   report the caller budget's storage class and bound.

### Dispatches and steps

2. A dispatch is one node step of the interpreter or one `Body::resume` of a
   host body. Dispatches are numbered from 1 across the whole execution,
   including nested calls, resumes and tail calls. Entering a call is not a
   dispatch.
3. At dispatch `n` the execution SHALL, in order: take `n`; return
   `Stop::Cancelled { cause }` before any effect of the dispatch when a
   requested `StopAtStep { step, cause }` has `step == n`; poll the `Bounds`
   cancellation and return the observed cause directly as
   `Stop::Cancelled`; admit the pending storage the dispatch may grow; then run
   the step. A stop raised while the step runs, or while the dispatch's growth
   is admitted, is attributed to `n` and the node of `n`. Cancellation is never
   reported as a work or storage denial.
4. The step count is diagnostic. It appears only in the stop record, is not
   compared between builds, backends or machines, is not part of any identity
   and has no default limit. A cancel or deadline stop is never a verdict.

### The stop record

5. A non-completed `Evaluation` SHALL carry `StopRecord { location, frames,
   depth, steps }`. `location` is the checked `Location` of the node of the
   stopped dispatch, resolved through `CheckedOrigins`, or `None` when the
   origin tables do not resolve it. `frames` is the innermost 128 frames of
   the execution's frame stack, each with the callee `NodeKey` and the call
   site `Location` (`None` for a host-body site), resolved when the machine
   yields the call. `location` for a stop in a host-body dispatch, which
   has no node, is the call site that entered the body (`None` when that site
   is unresolved or is the root call). `depth` is the number of call frames open above the selected
   application's own frame (FR-012), the frames a body holds open inside a
   transition and the outer sessions' frames included. `callee` is `None` for
   an expression root. `steps` is `n`. A session SHALL truncate the frame stack to its
   starting height on every terminal result and when dropped.
6. A stop begun at the root before any dispatch is a `CallFailure`; a
   cancellation observed after `Begin` and before the first dispatch is
   reported as the dispatch it prevented, step 1, never at step 0. A root
   live-occurrence denial (FR-011) precedes every dispatch and is an
   `Evaluation` with steps 0.

### Pending storage

7. Suspended frames, pending operands (the value stack) and loss lists SHALL
   be held under a lease on the pending `StorageBudget`. A lease is resized to
   the exact logical bytes (length times element size plus the frame stride)
   before a dispatch grows them, and is released when the frame is popped, the
   session ends or is dropped. A denial is `Stop::Physical(PhysicalStop::
   WorkspaceLimit { class: Pending, bound, requested })` with `requested` the
   logical live need, located at the dispatch.

### Bounded checked copies

9. A public `checked_copy` of a checked term (`OperationTable`, `DispatchOperation`, `FormedUnits`) SHALL take the caller's `&Bounds` and `&StorageBudget`, hold every byte it makes under one `StorageLease` reserved before each growth, so the live bytes are the sum of the parts, observe a cancelled handle as the stop with its cause, and leave no byte leased after a completed, denied or cancelled copy.

### Body failures

8. `settle(stop)` SHALL be the only mapping from a kernel or environment stop
   to a route: `Physical::Allocation` and `Physical::Capacity` become
   `BodyFailure::Allocation` and `BodyFailure::Capacity`; every other stop is
   returned through `Transition::Done` as a located stop. `BodyFailure` has
   the variants `FsvEnvironment`, `Allocation`, `Capacity` and `Fault`, and
   `FsvEnvironment` carries no cancellation snapshot.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-020-AC-1 | A cancel tripped by a host body at a known resume of a nested call yields `Stopped(Cancelled { Requested })` with a `StopRecord`; rerunning with `StopAtStep { record.steps, cause }` on a fresh `Exec` yields an equal stop record, and the dispatch's effects did not happen. The same holds for a stop in a tail call and in a resumed parent. | Test (TC-009) |
| FR-020-AC-2 | `StopAtStep { 1, _ }` stops before the first node's effect at the root's first node; a cancel tripped before the first dispatch reports steps 1 and replays with step 1; only a root live-occurrence denial reports steps 0. | Test (TC-009) |
| FR-020-AC-3 | A tail-call recursion with no kernel operation, cancelled from a body, stops at the next dispatch with the observed cause (`Requested` and `Deadline` each unchanged), never a limit or storage stop. | Test (TC-009) |
| FR-020-AC-4 | For each of suspended tasks (recursion depth), pending operands (a wide operand list) and loss lists, a pending-storage limit equal to the need completes and one byte below stops with `WorkspaceLimit { class: Pending, requested: bound + 1 }`; the budget's live bytes are zero after completion, after a stop, after a `BodyFailure` and after dropping a mid-run session. | Test (TC-009) |
| FR-020-AC-5 | The location of a stop at a failing nested node equals the checked `Location` of that node; frames are capped at 128 with `depth` above it; an unresolved origin gives `location: None`; a stop inside a nested session lists its outer frames and the total depth; after a terminal result and after a dropped session the frame stack has its starting height. | Test (TC-009) |
| FR-020-AC-6 | `BodyFailure` matches exhaustively on `FsvEnvironment`, `Allocation`, `Capacity` and `Fault`; `settle` maps `Physical::Allocation` and `Capacity` to `Err` and leaves `WorkspaceLimit`, `Cancelled`, `ValueLimit` and `Semantic` located stops; a host body whose environment call observes a cancel yields a located `Stopped(Cancelled)`, not a `CallFailure`. | Test (TC-009) |
| FR-020-AC-7 | `size_of::<Evaluation>()` is at most the bound the test states. | Test (TC-009) |
| FR-020-AC-8 | For each of `OperationTable`, `DispatchOperation` and `FormedUnits`, `checked_copy` equals its source; every storage bound below the need is a `WorkspaceLimit` that leaves zero live bytes; the admitting bound of N parts is at least N times that of one part; a cancelled handle yields `Stopped(Cancelled)` with its cause. | Test (TC-009) |
| FR-020-AC-9 | `CheckedBody::checked_copy` equals its source node for node and shares its identity; every storage bound below the need is a `WorkspaceLimit` that leaves zero live bytes; the admitting bound covers the arena, the node names and the node locations held together, so it grows with the node count; a cancelled handle yields `Stopped(Cancelled)` with its cause. | Test (TC-009) |
| FR-020-AC-10 | `ClauseOperation::checked_copy` and `OperationDeclaration::checked_copy` equal their source; every storage bound below the need is a `WorkspaceLimit` that leaves zero live bytes; the admitting bound covers the names, parameters and effect keys held together, so it grows with their count; a cancelled handle yields `Stopped(Cancelled)` with its cause. | Test (TC-009) |
| FR-020-AC-11 | `CheckedTemporalClause::checked_copy`, `CheckedAggregateConditions::checked_copy` and `CheckedTemporalClauseNode::checked_copy` equal their source; every storage bound below the need is a `WorkspaceLimit` that leaves zero live bytes; the admitting bound covers the names, formula nodes, bodies, keys and claim entries held together, so it grows with their count; a cancelled handle yields `Stopped(Cancelled)` with its cause. | Test (TC-009) |
| FR-020-AC-12 | With a caller-supplied `StorageBudget`, builder and pending reservations share its ledger; when their combined live bytes exceed the caller's bound, the denial reports that budget's storage class and bound, and releasing the live reservation returns the ledger to zero. | Test (TC-009) |

## Dependencies

- FR-011 owns live occurrences; FR-012 owns `depth`, read from the frame stack here.
- `filament-exact` owns `Bounds`, `Stop`, `Needed`, `StorageBudget` and `StorageLease`; `filament-checked` owns the occurrence maps and node keys that `CheckedOrigins` reads.
