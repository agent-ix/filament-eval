---
type: master-requirements
name: filament-eval
org: agent-ix
component_type: rust-library
implementation_language: rust
depends_on:
  - filament-contract-ir
  - filament-exact
  - filament-semantic-value
standards_alignment:
  - iso-iec-ieee-29148
---
# Master Requirements Specification

## System Overview

`filament-checked` exposes admitted expression nodes to downstream evaluation
consumers; `filament-eval` supplies shared evaluation operations and executes
checked closures through its scheduler. The requirement inventory covers the
IEEE vocabulary, connective origin and shared collection removal operations.

## Purpose

This specification owns the public checked-node vocabulary and evaluation
interfaces of `filament-eval` and `filament-checked`. The checked-node vocabulary
retains distinctions established by the authoritative contract-ir operation
catalogue so that a downstream evaluator can inspect an admitted term without
reinterpreting its wire form.

## Scope

The current requirement inventory covers the IEEE checked-node vocabulary in
[FR-001](functional/FR-001-ieee-checked-node-vocabulary.md), derived from
[US-001](usecase/US-001-inspect-ieee-checked-nodes.md). FR-001 is implemented by
the checked-node descriptors and borrowed projections. The connective origin
carried on checked connective nodes is specified in
[FR-002](functional/FR-002-checked-connective-origin.md), derived from
[US-002](usecase/US-002-distinguish-authored-connectives.md). The shared
collection removal nodes, projections and value operations are specified in
[FR-003](functional/FR-003-shrink-checked-collections.md). The quantity-power descriptor and borrowed read are specified in
[FR-004](functional/FR-004-quantity-power-node.md). Package-level call
admission loci are specified in
[FR-005](functional/FR-005-package-call-admission-locus.md). The quantity-negation
descriptor and borrowed read are specified in
[FR-006](functional/FR-006-quantity-negation-node.md). The unsupported-entry and prepare-limit call failures are specified in
[FR-007](functional/FR-007-unsupported-entry-and-prepare-limit-failures.md). The
in-process clock-place-reference descriptor and projection are specified in
[FR-008](functional/FR-008-clock-place-reference-node.md). The tuple-projection
and collection-index descriptors are specified in
[FR-009](functional/FR-009-tuple-project-and-index-nodes.md), and the
quantity-scaling descriptors in
[FR-010](functional/FR-010-quantity-scale-nodes.md). The session's
live-occurrence limit is specified in
[FR-011](functional/FR-011-live-occurrence-limit.md), and the call depth an
evaluation reports in [FR-012](functional/FR-012-evaluation-frame-depth.md).
The live-occurrence count across a frame's transition and a nested session
is specified in
[FR-013](functional/FR-013-aggregate-live-occurrences-across-nested-evaluation.md).
Test cases TC-001 to TC-005 under `test-cases/` verify FR-009 to FR-013.
Family semantic incomplete results are specified in
[FR-014](functional/FR-014-family-semantic-incomplete.md).
The independent `no_std` interpreter is specified in
[FR-015](functional/FR-015-independent-interpreter-behind-the-interface.md),
its in-process handoff and closure-only environment in
[FR-016](functional/FR-016-in-process-handoff-and-closure-only-environment.md),
the clause entry in [FR-017](functional/FR-017-clause-entry.md) and the
evaluator corpus crate in
[FR-018](functional/FR-018-evaluator-corpus-crate.md). Test cases TC-006 to
TC-008 verify FR-015 to FR-018.
Dispatch counting, located stops and pending storage are specified in
[FR-020](functional/FR-020-bounded-execution-steps-stops-and-pending-storage.md),
verified by TC-009.
Stable-identity protocol control lookup is specified in
[FR-019](functional/FR-019-index-checked-protocol-controls-by-stable-identity.md).
Other crate behavior remains outside this requirement inventory.

The IEEE arithmetic, comparison, rounding, and diagnostic semantics remain
owned by QSpec; contract-ir owns operation identity and admission. This
repository owns the typed checked representation and its borrowed projection.

## Requirements Architecture

The [user story](usecase/US-001-inspect-ieee-checked-nodes.md) records the
consumer need. The [functional requirement](functional/FR-001-ieee-checked-node-vocabulary.md)
defines the implemented typed-read obligations and acceptance criteria.

## Verification

Each acceptance criterion in a functional requirement names its verification
method. Tests cite the criterion ID that they assert. The test matrix is
computed from those citations.

## References

- `ix://agent-ix/filament-contract-ir` — authoritative operation catalogue.
- `ix://agent-ix/filament-specification/FR-148` — IEEE evaluation semantics.
- `ix://agent-ix/filament-specification/FR-322` — checked-package operation identities.
