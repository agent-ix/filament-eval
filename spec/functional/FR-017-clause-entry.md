---
id: FR-017
title: Evaluate checked clause expressions through the clause entry
type: FR
relationships:
  - target: ix://agent-ix/filament-spec-language/FR-406
    type: implements
  - target: ix://agent-ix/filament-eval/FR-015
    type: depends_on
  - target: ix://agent-ix/filament-eval/FR-016
    type: depends_on
---
# FR-017: Evaluate checked clause expressions through the clause entry

## Description

The interpreter SHALL offer a clause entry beside the value entry: a request
holding a checked expression or a clause body, a regime, a read map, a
receiver and a recorder. FSL FR-406 states what the entry must do for its
host; this requirement states what the provider is verified to do. The entry
reaches the registry through `begin_expression` with a clause input, so it
adds no change to the value entry's closure, registry or session.

## Behavior

1. **Forms.** An Expression form evaluates a checked expression over supplied
   parameter values. A Body form evaluates the body of a clause rooted in the
   closure; a root outside the closure faults `clause-root-outside-closure`
   before any charge.
2. **Regimes.** In the value regime the entry evaluates exactly what the
   value entry evaluates. In the clause regime a field read goes through the
   read map and is reported to the recorder, in evaluation order.
3. **Clause nodes.** `Pre`, `NamedPopulation`, `PopulationObjects` and
   `History` have their clause meaning only in the clause regime. Where one
   cannot be resolved the entry returns the cause FSL FR-406 names for it
   (`HistoryUnresolved`, `NamedPopulationIncomplete`, `ProtocolClauseSnapshot`
   or `ProtocolClauseUnsupported`), as a typed result, never a panic.
4. **No change to the value entry.** A request over an expression that reads
   no object field gives the same evaluation, charges and consumed counters in
   both regimes and through the value entry.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-017-AC-1 | A Body-form request rooted at a node of an imported graph faults `clause-root-outside-closure` and charges nothing; an Expression form over `x + 1` with the single argument `10` completes with `11`, with no argument refuses `Input` for arity, and with two arguments refuses `Input` for arity (FSL FR-406-AC-12). | Test (TC-007) |
| FR-017-AC-2 | An Expression-form request over a program that reads no object field returns, in each regime, the evaluation, charge sequence and consumed counters that the value entry returns for it. | Test (TC-007) |
| FR-017-AC-3 | In the clause regime, each field read is answered from the read map and reported once to the recorder in evaluation order; in the value regime no read map is consulted. | Test (TC-007) |
| FR-017-AC-4 | In the clause regime `Pre`, `NamedPopulation`, `PopulationObjects` and `History` evaluate as FSL FR-406 states, and an unresolved one returns the named cause; in the value regime each faults `outside-value-family` with no charge. | Test (TC-007) |
| FR-017-AC-5 | Adding the clause entry changes no value-entry result: every FR-015 case returns the same evaluation before and through it. | Test (TC-007) |

## Dependencies

- FSL FR-406 owns the clause-entry contract; the host's object environment contract is outside this requirement.
- [FR-015](FR-015-independent-interpreter-behind-the-interface.md) and [FR-016](FR-016-in-process-handoff-and-closure-only-environment.md) own the interpreter and its handoff.
