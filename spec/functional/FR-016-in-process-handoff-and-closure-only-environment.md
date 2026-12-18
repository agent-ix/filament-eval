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
6. **Selected accounting policy.** `Begin` SHALL receive an explicit policy
   selection and, for `filament.value.accounting/v2`, bind one caller-owned
   execution account and canonical cursor after successful pre-entry
   validation. The resulting session retains that selection and account for
   its life, including host-body suspension and resume. Unsupported policy
   identities are refused before binding or charge. The v1 path keeps its
   existing behavior; neither path converts accounts or outcomes across
   identities.
7. **Continuation preflight.** A v2 `Begin` SHALL require a valid
   `ContinuationFootprint` for the selected interpreter task and every
   registered host body it may enter. Its inline continuation metadata SHALL
   match the concrete shipped task layout; no fixed 128-byte ceiling applies.
   The declared heap bound H SHALL include every owned
   stack and boxed/read-map/anchor backing retained across suspension, plus a
   pending child `Evaluation` and its owned backing. Host declarations SHALL
   include the actual boxed body and captured backing. Missing or invalid
   declarations refuse preflight before a plan is selected or a factory is
   invoked.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-016-AC-1 | A registry over unit views holding two functions admits the root call of each by callable identity, and refuses an identity no unit declares, with no charge. | Test (TC-006) |
| FR-016-AC-2 | `Begin` with one argument too few, one too many and one argument of the wrong kind refuses each with the `Input` refusal for that case and consumes nothing; a dangling reference argument refuses `DanglingReference`. | Test (TC-006) |
| FR-016-AC-3 | A `Begin` over a meter whose cancel handle is already cancelled returns the application, not a failure, and it ends `Incomplete` at the first `function.call` charge with `work_units` as `limit_kind`, `limit` equal to `consumed`, and no admitted charge (FSL FR-262-AC-10); a handle cancelled at a later charge ends `Incomplete` at that charge. `Cancelled` is returned only for a supplied-value run cancelled at `Begin`. | Test (TC-006) |
| FR-016-AC-4 | A function with a `Population<T>[3]` parameter runs with populations of 0 and 3 members, and with a population of 4 members or an unresolved population faults `child-request-not-admitted`. | Test (TC-006) |
| FR-016-AC-5 | An evaluation over a counting environment performs exactly the environment reads the program's nodes require, in program order, and a program with no object node performs none. | Test (TC-006) |
| FR-016-AC-6 | `cargo tree -p filament-eval -e normal,features -i filament-checked` lists no `construct` feature; `filament-checked` is a normal dependency with default features off. | Inspection |
| FR-016-AC-7 | An explicit v1 selection retains the existing v1 behavior; an explicit v2 selection binds one account after admission; an unknown identity is refused before account binding or charge, and no outcome converts between identities. | Test (TC-006) |
| FR-016-AC-8 | A v2 begin with a missing declaration or task inline-size mismatch refuses before plan selection or factory invocation; all registered host bodies have valid declarations and the selected account remains bound across suspension and resume. | Test (TC-006) |

## Dependencies

- [FR-015](FR-015-independent-interpreter-behind-the-interface.md) owns the interpreter that this handoff feeds.
- FSL FR-403 states the handoff and the environment; the host builds the views from its own checked package.
