---
id: FR-014
title: Preserve family semantic incomplete outcomes
type: FR
relationships:
  - target: ix://agent-ix/filament-specification/FR-145
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-090
    type: references
---
# FR-014: Preserve family semantic incomplete outcomes

## Description

The shared evaluation result vocabulary SHALL carry a family's semantic
incomplete outcome independently of a denied kernel charge. A missing required
sequence valuation SHALL remain an incomplete result with the Semantic Value
provider's `unavailable_observation` / `missing-required-valuation` cause.

## Behavior

`FamilyResult::Incomplete` SHALL hold a boxed Semantic Value `IncompleteCoded`
cause. `EvalOutcome::Family` SHALL pass that cause unchanged into
`FamilyOutcome::FamilyEvaluated`. This result SHALL NOT be represented as a
family refusal or by constructing a kernel `Incomplete` meter record.

A genuine denied kernel charge SHALL continue through `EvalOutcome::Kernel`
and `FamilyOutcome::Evaluated` with its original kernel record. The two
`FamilyOutcome` variants SHALL remain unchanged.

The evaluation family owns the source-specific runtime value path. This
shared result carrier SHALL neither append a source path nor replace the
provider's typed semantic cause with a string.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-014-AC-1 | Passing `UnavailableObservation` through `FamilyResult::Incomplete` and the public evaluation seam retains the `unavailable_observation` / `missing-required-valuation` catalog pair and original non-location fields in the family result arm. The cause uses Semantic Value's `IncompleteCoded` contract, independently of kernel meter records. | Test |
| FR-014-AC-2 | A real denied kernel operation passes through the same public seam in `FamilyOutcome::Evaluated(Outcome::Incomplete(_))` with its original charge record. The semantic incomplete result and kernel incomplete remain distinct typed arms. | Test |

## Dependencies

- FSpec FR-145 owns missing required sequence valuations and runtime value paths.
- Semantic Value owns `IncompleteCoded` and `UnavailableObservation`.
- Exact owns denied-charge `Incomplete` records and kernel operations.
