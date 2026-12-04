// SPDX-License-Identifier: AGPL-3.0-or-later
//! The clause-only nodes `Pre`, `PopulationObjects` and `History`, with the
//! reads, charges and results of FR-406's "Reads, charges and results per
//! node kind" table.
//!
//! `NamedPopulation` is not handled here: the coverage scan reports it as a
//! typed `Unsupported` until the question on IR-590 is answered (how the
//! queried type `T` is checked for coverage by the population's declared member
//! types, and for conformance of each member, which no clause environment read
//! carries).

use alloc::boxed::Box;

use filament_checked::node::CheckedNode;
use filament_checked::NodeKind;
use filament_exact::{form, Value, ValueType};
use filament_semantic_value::catalog::InternalFault;

use crate::interp::env::ObservedRead;
use crate::interp::machine::{fault, Flow, Machine, Stop};
use crate::result::{FamilyOutcome, FamilyResult};

use super::causes::HistoryUnresolved;
use super::contract::PopulationRead;
use super::state::ClauseState;

/// Whether the clause family evaluates `kind`.
pub(super) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Pre(_) | NodeKind::PopulationObjects { .. } | NodeKind::History { .. } => true,
        NodeKind::NamedPopulation { .. } => false,
        _ => false,
    }
}

/// The form name `Unsupported` reports for one of the clause family's kinds.
pub(super) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Pre(_) => "pre",
        NodeKind::NamedPopulation { .. } => "named_population",
        NodeKind::PopulationObjects { .. } => "population_objects",
        NodeKind::History { .. } => "history",
        _ => "clause",
    }
}

/// The clause context of the running frame. A clause node reached in a frame
/// without one is outside the clause entry.
fn context<'a, 'm>(
    clause: &'a mut Option<&'m mut ClauseState>,
) -> Result<&'a mut ClauseState, InternalFault> {
    clause
        .as_deref_mut()
        .ok_or_else(|| fault("outside-value-family"))
}

/// Run one step of `node` at `phase`.
///
/// # Errors
///
/// A broken invariant.
pub(super) fn step(
    machine: &mut Machine<'_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    match node.kind() {
        NodeKind::Pre(operand) => match phase {
            0 => {
                context(&mut machine.clause)?.enter_pre();
                machine.schedule_operands(node.id(), 1, &[node.at(*operand)]);
                Ok(Flow::Continue)
            }
            _ => {
                context(&mut machine.clause)?.leave_pre()?;
                Ok(Flow::Continue)
            }
        },
        NodeKind::PopulationObjects { population } => {
            let clause = context(&mut machine.clause)?;
            let side = clause.read_side(node.location());
            let observation = clause.anchor().observation();
            let environment = clause
                .environment()
                .ok_or_else(|| fault("clause-environment-absent"))?;
            let PopulationRead::Listed { members, .. } = environment.population(side, population)
            else {
                return Err(fault("population-members-unobserved"));
            };
            environment.report(
                side,
                observation,
                ObservedRead::Membership {
                    population: population.clone(),
                    object: None,
                },
            );
            let ValueType::Collection(collection_type) = node.value_type() else {
                return Err(fault("population-objects-not-a-collection"));
            };
            let occurrences = members.into_iter().map(Value::Reference).collect();
            let outcome = form(collection_type, occurrences, machine.meter);
            Ok(machine.finish(node, outcome))
        }
        NodeKind::History {
            reference, field, ..
        } => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*reference)]);
                Ok(Flow::Continue)
            }
            _ => {
                let Value::Reference(object) = machine.pop()? else {
                    return Err(fault("history-operand-not-a-reference"));
                };
                let clause = context(&mut machine.clause)?;
                let side = clause.read_side(node.location());
                let environment = clause
                    .environment()
                    .ok_or_else(|| fault("clause-environment-absent"))?;
                if let Some(value) = environment.history(side, &object, field) {
                    machine.push(value);
                    return Ok(Flow::Continue);
                }
                Ok(Flow::Stop(Stop {
                    outcome: FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(Box::new(
                        HistoryUnresolved {
                            field: field.clone(),
                        },
                    ))),
                    location: node.location().clone(),
                }))
            }
        },
        _ => Err(fault("unreachable-family")),
    }
}
