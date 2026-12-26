---
id: FR-007
title: Name the unsupported-entry and prepare-limit call failures
type: FR
relationships:
  - target: ix://agent-ix/filament-spec-language/FR-401
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-294
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-296
    type: implements
  - target: ix://agent-ix/filament-spec-language/FR-279
    type: implements
---
# FR-007: Name the unsupported-entry and prepare-limit call failures

## Description

`CallFailure` SHALL have the arm `Unsupported(UnsupportedEntry)` for an entry
the chosen execution backend cannot run, and the arm `Limit(PrepareLimitReached)`
for a prepare bound that a backend's `prepare` reached. Both payloads belong to
this crate so that it names no item of an FSL crate. No evaluator in this crate
returns either arm; only a non-interpreter backend and FSL's `execute` do.

## Behavior

1. `UnsupportedEntry { backend, cause }` SHALL name an `ExecutionBackendChoice`
   (`Interpreter`, `Aot` or `Jit`) and an `UnsupportedCause`: `NotSupplied`,
   `Untranslatable { construct, location }` with an `UntranslatableConstruct`
   (`ExpressionForm(name)`, `ValueType(Box<ValueType>)` or `Operation(NodeKey)`) and
   an `UntranslatableLocation`, or `EnvironmentRefused(EnvironmentRefusal)`
   naming the refused resource. `UntranslatableLocation` SHALL be either
   `Expression(ExpressionLocation)`, preserving the checked expression owner
   and child path, or `FunctionParameter { function: NodeKey, slot: usize }`,
   naming the function's zero-based parameter slot. The checked public model is
   span-free, so the function-parameter location carries no source span.
   `EnvironmentRefusal::ExecutableMemoryRefused` names an operating-system
   refusal to provide executable memory required by the JIT. For
   `EnvironmentRefused`, the entry SHALL have no expression construct or
   location. `CallFailure::category` SHALL return `Category::Unsupported` for
   the arm, and its catalog code SHALL be `unimplemented_capability` with the
   cause `backend-not-supplied` for `NotSupplied`, `untranslatable-entry` for
   `Untranslatable`, or `environment-refused` for `EnvironmentRefused`.
2. The diagnostic payload SHALL carry `backend`, the backend's lower-case name,
   and for `Untranslatable` also `construct` (`expression-form`, `value-type` or
   `operation`), `construct_name` (the form name, the value type's canonical
   name, or the operation's node key) and `location`.
3. `PrepareLimitReached { setting, bound, actual }` SHALL hold a
   `PrepareSetting` (`CompileWorkUnits` or `CodeBytes`, whose `name()` is
   `prepare.compile_work_units` or `prepare.code_bytes`), the configured bound
   and the counter the refused charge reached, as `u64`s, and no locus.
   `CallFailure::category` SHALL return `Category::Incomplete` for the arm, and
   its catalog code SHALL be `stage_limit_exceeded`.

4. `UnsupportedEntry::checked_copy(bounds, storage)` SHALL copy the entry under
   the caller's bounds and storage budget, reserving each retained byte before
   the growth it pays for, and SHALL return the kernel stop on refusal.

All payloads are `Eq` and `PartialEq`, like `CallFailure`.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-007-AC-1 | `CallFailure::Unsupported` over each of `NotSupplied`, `Untranslatable` and `EnvironmentRefused(ExecutableMemoryRefused)` has category `Category::Unsupported` and catalog code `unimplemented_capability`, and converts from its `UnsupportedEntry`. | Test |
| FR-007-AC-2 | An `UnsupportedEntry`'s catalog cause is `untranslatable-entry`, `backend-not-supplied` or `environment-refused`; its payload names the `backend` and, for `Untranslatable`, the `construct` kind and `construct_name` plus an `UntranslatableLocation`. An expression-form finding retains its `ExpressionLocation` owner and child path; a value-type finding names the actual unsupported type (the test fixture uses `Decimal`); an operation finding carries its node key; and an unsupported union parameter member carries that member's type plus its declaring function identity and zero-based parameter slot. For `NotSupplied` or `EnvironmentRefused(ExecutableMemoryRefused)`, the payload still names the `backend` but has no `construct`, `construct_name` or `location`. The latter cause names `ExecutableMemoryRefused`. | Test |
| FR-007-AC-3 | `CallFailure::Limit` has category `Category::Incomplete` and catalog code `stage_limit_exceeded`, holds the setting, bound and actual unchanged, and `PrepareSetting::name()` is `prepare.compile_work_units` or `prepare.code_bytes`. | Test |
| FR-007-AC-4 | `UnsupportedEntry::checked_copy` equals its source for every cause and construct; it reserves the construct name, the boxed value type and the location owner name, held together, before it grows; every storage bound below the need is a `WorkspaceLimit` that leaves zero live bytes; a cancelled handle yields `Stopped(Cancelled)` with its cause. | Test |

## Dependencies

- FSL FR-401, FR-294, FR-296 and FR-279 own the interface and the arms' use.
- `filament-semantic-value` owns `Category`, `CatalogCode` and
  `ExpressionLocation`; `filament-exact` owns the function `NodeKey`.
