---
id: FR-003
title: Remove one occurrence through the shared checked collection kernel
type: FR
relationships:
  - target: ix://agent-ix/filament-specification/FR-145
    type: implements
---
# FR-003: Remove one occurrence through the shared checked collection kernel

## Description

The shared checked vocabulary SHALL distinguish `DropFirst(source)` from
`RemoveOne(source, value)`. Borrowed projection SHALL retain the operation and
its operands in source order. These descriptors grant no checking authority.

## Behavior

The `filament-eval` collection operations consume canonical collection values,
the caller's `Bounds` and builder `StorageBudget`, and, for a removal probe,
the caller's canonical type environment. They SHALL delegate membership
comparison and result formation to `filament-exact`, preserving all
non-completed outcomes and their causes.

`drop_first_with_bounds(source, bounds, storage)` and
`remove_one_with_bounds(source, probe, environment, bounds, storage)` SHALL
borrow those owners directly. The `Exec` entry points SHALL delegate to the
same operations using the original execution's bounds and builder storage.
Each entry point SHALL preserve the same admission, visiting order, charges,
and outcomes.

`drop_first` SHALL accept sequences and ordered sets, remove the leading
occurrence when present, and form the remaining occurrences in their original
order. An empty operand stays empty. A set or bag SHALL return the canonical
`IllTyped` cause `OperatorIneligible` before any charge.

`remove_one` SHALL admit the probe against the source element type through
the supplied type environment before charging. A wrong type SHALL return
the canonical `IllTyped` cause `TypeMismatch`; an environment failure SHALL
remain that environment failure. It SHALL scan in `contains` visiting order,
visiting a bag's distinct members once each, stop at the first matching
member, and remove only that occurrence. A miss preserves every occurrence.

`remove_one` SHALL return `RemovalOutcome::Kernel` for a kernel result and
`RemovalOutcome::Incomplete(UnavailableObservation)` when its contains-order
scan reaches an unavailable sequence occurrence before a match.
`RemovalOutcome::Incomplete` SHALL retain the zero-based occurrence index and
the Semantic Value catalog cause, without a membership charge for that occurrence, survivor formation or
partial result. The evaluator owning the source path can append that index
before carrying the cause in `FamilyResult::Incomplete` (FR-014).

`remove_one` SHALL stop the scan at a match before an unavailable occurrence
and retain the later unavailable occurrence in the result. `drop_first` SHALL remove an
unavailable leading occurrence or retain an unavailable survivor without
reading it; its result type remains the kernel outcome.

The result SHALL preserve kind and element type. An absent cardinality bound
stays absent. For an original bound `[a,b]`, the result bounds SHALL be
`[a.saturating_sub(1), b.saturating_sub(1)]` for `drop_first` and
`[a.saturating_sub(1), b]` for `remove_one`.

The drop operation SHALL charge only canonical survivor formation. The
remove operation SHALL charge canonical membership comparisons before
survivor formation, without a scalar Boolean result retain or additional
formation membership comparisons: surviving members are already distinct or grouped. When a scan charge is denied, the operation SHALL return without forming a result.
When a formation charge is denied, the operation SHALL expose no partial collection.

This requirement owns shared node descriptors, their borrowed projections,
and the shared value operations. QSL-1488 owns source syntax, source-level
static typing/lowering and its complete FR-145 source qualification. This
requirement does not claim that qualification from descriptor tests.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-003-AC-1 | Borrowed reads distinguish both operations and preserve each ordered child handle and checked type/location metadata. | Test |
| FR-003-AC-2 | Drop removes just the leading sequence/ordered-set occurrence, preserving duplicates/order and the empty case; set/bag operands refuse before charging. | Test |
| FR-003-AC-3 | Remove deletes exactly the first match for every collection kind, reducing bag multiplicity by one, and preserves all occurrences on misses and empty inputs. | Test |
| FR-003-AC-4 | Both operations preserve kind/element type and compute the declared bounded or unbounded result type, including zero and maximum bounds. | Test |
| FR-003-AC-5 | A wrong-type removal probe refuses before charges; canonical type-environment admission remains authoritative. | Test |
| FR-003-AC-6 | Drop charges exactly survivor formation; remove charges the contains scan then formation, with a bag's distinct-member visiting rule and no Boolean result retain. | Test |
| FR-003-AC-7 | A denied scan or formation charge preserves the admitted charge prefix and exposes no partial result. | Test |
| FR-003-AC-8 | On a sequence `[u, 1]`, where `u` is an unavailable occurrence, removing `1` returns `RemovalOutcome::Incomplete` with index 0 and the provider's missing-required-valuation cause, without membership or formation charges. On `[1, u]`, removing `2` retains the admitted comparison prefix and reports index 1, without charging membership for `u` or forming a partial result. | Test |
| FR-003-AC-9 | Removing `1` from `[1, u]` succeeds with `[u]`; dropping the first occurrence of `[u, 1]` returns `[1]`, and dropping it from `[1, u]` returns `[u]`. Removal charges the matching member then survivor formation; drop charges survivor formation only. | Test |
| FR-003-AC-10 | Denying any actual membership or survivor-formation charge on these sequences returns the original kernel incomplete record in `RemovalOutcome::Kernel` (or drop's kernel result), preserving the exact admitted prefix and exposing no partial result. | Test |
| FR-003-AC-11 | The borrowed-owner entry points and their `Exec` adapters produce the same completed survivor values, unavailable observation payload, and cancellation stop under the same bounds, builder storage, and type environment. | Test |
| FR-003-AC-12 | Native removal and a checked caller that has already admitted the probe against the source element type use the same first-match scan and result formation. The latter takes that probe and the original bounds and builder storage; it neither substitutes a type environment nor performs a second admission. Both calls preserve the original unavailable observation and kernel stop. | Test |

## Dependencies

- QSpec FR-145 owns collection removal semantics and the charge schedule.
- `filament-exact` owns canonical formation, membership, values, bounds and meters.
- `filament-semantic-value` owns schema admission and its typed failures.
- QSL-1488 owns grammar, static source typing, lowering and source qualification.
