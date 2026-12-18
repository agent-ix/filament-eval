---
id: FR-016
title: Hand the interpreter one admitted package in process and read objects only through its environment
type: FR
relationships:
  - target: ix://agent-ix/filament-spec-language/FR-403
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-262
    type: implements
---
# FR-016: Hand the interpreter one admitted package in process and read objects only through its environment

## Description

The interpreter receives the checked terms of one admitted package as borrowed
views, in the same process, with no second compile and no serialized graph. It
reads object data only through an environment trait that the host implements,
and it admits a call's arguments and arity before any charge.

## Behavior

1. **Views.** A unit view holds a package unit's checked functions, scope and
   dispatch tables. The first unit is the root package and the rest are its
   flattened dependency closure. The host builds the views from the one
   admitted package; the interpreter copies no checked term out of a view
   into a form that outlives it.
2. **Closure.** The interpreter's closure implements `CheckedClosure` over the
   views and an environment. Its task holds a callable key or an input, an
   explicit work stack, a value stack and local slots, and no borrowed checked
   node.
3. **Environment.** Object state, reference resolution and population
   contents are read only through the nine reads of the environment trait. The
   interpreter holds no object data of its own.
4. **Admission.** Before any charge, `Begin` refuses an unknown callable
   identity, a wrong argument count, an argument that is not a member of its
   parameter type, a dangling reference. A cancelled handle is not an admission
   refusal: it stops the application at its charge (FSL FR-262-AC-10). A
   `Population<T>[n]` parameter admits a population of at most its declared
   maximum `n`; a larger or unresolved population faults
   `child-request-not-admitted`. FSL FR-144-AC-29 admission of a supplied
   sequence holding an unavailable occurrence lives in filament-semantic-value
   `SuppliedRun::admit`, shared with the std reference, so the FR-402
   differential cannot catch it; the gap is routed to that owner.
5. **Manifest.** `filament-checked` is a normal dependency with default
   features off and no `construct` feature; `construct` and `test-support` are
   enabled by a dev-dependency only.
6. **Shared accounting.** `Begin` SHALL borrow the caller's canonical cursor.
   The resulting session retains that borrow through suspension and resume.
   Nested evaluations reborrow the same cursor and share its paid prefix.
   The session SHALL also retain the checked occurrence source for the
   closure units and any standalone expression. Each binding receives its
   checked root occurrence and scope; every body can resolve its expression
   locations through that source using the checked body's node identity and
   occurrence role. Other records at the same expression path do not affect
   this selection. If several records still match the node and role, the
   checker SHALL supply the selected occurrence. Missing or unresolved
   mappings SHALL NOT be replaced with invented origins.
7. **Continuation preflight.** `Begin` SHALL require a valid
   `ContinuationFootprint` for all reachable interpreter tasks and every
   registered host body. Expression entry and nested call entry SHALL also
   require a valid declaration for the task they enter. The interpreted
   task's inline size SHALL match its concrete target layout (160 bytes on
   the declared 64-bit targets and 80 bytes on thumbv7em-none-eabi). Each
   per-frame envelope SHALL include the concrete scheduler frame stride,
   the host's boxed body allocation where applicable, every declared binding
   slot at `size_of::<Option<Value>>()`, and the verified heap bound H.
   H SHALL include work, value and loss stack backing not covered by
   existing grants, spare capacity and growth overlap, boxed continuation
   state, captured backing, and the pending child `Evaluation` box and its
   owned backing. Its allocation bounds SHALL be derived from the checked
   body, the reference cursor, fixed layout or explicitly named caller
   limits, including `accounting.work_units` for storage attributed to paid span, visit and call grants.
   The registry SHALL independently verify every declaration against
   the actual admitted plan, measured adapter layout and bound session limits.
   The checked continuation contract exposes the reference cursor's work,
   pending-argument and binding-slot bounds, including retained
   read-map and anchor counts where applicable. The verifier uses those
   bounds to derive the applicable backing reservation.
   A retained read map SHALL expose its actual borrowed entries for
   qualification. Every key SHALL resolve in the admitted occurrence source
   of the checked body. The clause request and continuation share immutable
   admitted map and initial frame backing, including the location keys and
   their owned paths and strings. The continuation counts its shared handles
   in its concrete layout; retaining either input creates no backing copy.
   An adapter's declaration alone SHALL NOT establish qualification. A
   registered host proof SHALL identify the concrete invocation body type
   and its verified bound. Only a matching, verified declaration may enter.
   Variable payloads attributed to admitted occurrences or span/bulk
   capacity SHALL be counted once. Missing, unproved, inconsistent or
   unrepresentable declarations refuse preflight before plan selection or
   factory invocation. The target layout assertions in FR-015 apply to the
   actual shipped types.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-016-AC-1 | A registry over unit views holding two functions admits the root call of each by callable identity, and refuses an identity no unit declares, with no charge. | Test (TC-006) |
| FR-016-AC-2 | `Begin` with one argument too few, one too many and one argument of the wrong kind refuses each with the `Input` refusal for that case and consumes nothing; a dangling reference argument refuses `DanglingReference`. | Test (TC-006) |
| FR-016-AC-3 | Cancellation before the first grant reports the fixed initial descriptor and zero paid grants, and cancellation after a grant reports the fixed next pending descriptor and the unchanged paid prefix. Child-entry cancellation takes precedence over simultaneous admission refusal. | Test (TC-006) |
| FR-016-AC-4 | A function with a `Population<T>[3]` parameter runs with populations of 0 and 3 members, and with a population of 4 members or an unresolved population faults `child-request-not-admitted`. | Test (TC-006) |
| FR-016-AC-5 | An evaluation over a counting environment performs exactly the environment reads the program's nodes require, in program order, and a program with no object node performs none. | Test (TC-006) |
| FR-016-AC-6 | `cargo tree -p filament-eval -e normal,features -i filament-checked` lists no `construct` feature; `filament-checked` is a normal dependency with default features off. | Inspection |
| FR-016-AC-7 | A session and its nested evaluations use the caller's exclusive cursor, with one paid prefix across suspensions and resumptions. | Test (TC-006) |
| FR-016-AC-8 | A begin with a missing or unproved declaration, task inline-size mismatch, inconsistent capacity bound or unrepresentable frame envelope refuses before plan selection or factory invocation; expression and nested entry enforce the same declaration contract. | Test (TC-006) |

## Dependencies

- [FR-015](FR-015-independent-interpreter-behind-the-interface.md) owns the interpreter that this handoff feeds.
- FSL FR-403 states the handoff and the environment; the host builds the views from its own checked package.
