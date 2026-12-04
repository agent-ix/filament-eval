---
id: TC-007
title: "Evaluate checked clause expressions through the clause entry"
type: TC
relationships:
  - { target: ix://agent-ix/filament-eval/FR-017, type: verifies }
---
# TC-007: Evaluate checked clause expressions through the clause entry

## Description

Check the clause entry's forms, regimes, read map, recorder and causes against
the value entry, with terms built by `filament-checked`'s `construct` module
and values derived by hand.

## Test Procedure

1. Begin a Body-form request rooted at an imported-graph node; begin an
   Expression-form request over `x + 1` with 10, with no argument and with two.
2. Run a program that reads no object field through the value entry and
   through the clause entry in each regime; compare the evaluations, charge
   lists and consumed counters.
3. In the clause regime run programs that read fields; read the read map and
   the clause environment's reports.
4. Run `Pre`, `PopulationObjects` and `History` in both regimes, including an
   unresolved `History`; run `NamedPopulation`; run each of the four through
   the value entry.
5. Rerun TC-006's cases through the value entry with the clause entry present.

## Expected Results

Step 1 faults `clause-root-outside-closure` with no charge, gives 11, and
refuses `Input` for arity twice. Step 2 gives three equal results. Step 3
shows each read answered from the map and reported once, in order. Step 4
gives the clause meanings and the `HistoryUnresolved` cause in both regimes, the
typed `Unsupported` entry for `NamedPopulation`, and `outside-value-family`
with no charge through the value entry. Step 5 changes no
result.

## Status

Planned in `crates/filament-eval/tests/clause_*.rs`.
