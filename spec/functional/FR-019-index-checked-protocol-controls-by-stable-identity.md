---
id: FR-019
title: Index checked protocol controls by stable identity
type: FR
---
# FR-019: Index checked protocol controls by stable identity

## Description

`CheckedControlTree` SHALL retain the checked control sequence and provide
stable-identity lookup without scanning that sequence for every query. This
repository owns that reader contract; the checker remains the authority that
constructs a checked tree.

## Behavior

1. Construction SHALL build one private lookup index. `controls()` retains
   the supplied order, and `root()` returns its first control when present.
   `control(id)` returns the first supplied control with that identifier, or
   `None` when no control has that identifier. Identifiers need not be dense
   or ordered, and a repeated identifier does not change the first match.
2. Looking up every identifier of a tree of N distinct controls SHALL use
   O(N log N) or less identifier-comparison work in total, rather than a
   separate linear scan per query. Index construction is outside that lookup
   total and SHALL use O(N log N) or less work and O(N) storage.
3. The private index SHALL introduce no public interface or checking
   authority. Default remains an empty tree; cloning preserves the controls
   and lookups; equality and Debug output remain those of the control
   sequence alone. The crate continues to build with `no_std` and `alloc`,
   and construction remains behind its existing `construct` feature.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-019-AC-1 | A tree supplied controls with sparse, out-of-order identifiers retains their supplied order and first root. A duplicate identifier returns the first supplied control, and an absent identifier returns None. Clone preserves these results, default has no root or match, equality depends on the control sequence, and Debug retains the `CheckedControlTree { controls: ... }` representation without the index. | Test |
| FR-019-AC-2 | For a tree of 10,000 controls with distinct sparse stable identifiers, one successful lookup of each identifier returns its original control and the complete sweep makes at most 640,000 identifier comparisons across all calls combined, excluding index construction and assertion work. The test counts comparisons made by the real production lookup and fails if that lookup is restored to a per-query linear scan; it does not use a wall-clock bound or cap each individual query at 64 comparisons. | Test |
| FR-019-AC-3 | `filament-checked` builds without default features on its configured no-std target, with and without `construct`; no new public lookup or constructor is introduced. | Compile check and inspection |

## Dependencies

- `filament-checked` owns `ProtocolNodeId` and `CheckedControlTree`; a stable
  identifier names a control independently of its position in the supplied
  sequence.
- The existing `construct` feature retains the checker construction boundary;
  the index adds neither a constructor nor a checking authority.
