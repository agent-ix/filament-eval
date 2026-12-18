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
use filament_exact::accounting_v2::EventDescriptor;
use filament_exact::{form_v2, CollectionV2Error, Outcome, Value, ValueType};
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::implements;

use crate::interp::env::ObservedRead;
use crate::interp::machine::{
    fault, stop_from_admission, stop_from_preflight, Flow, Machine, Stop,
};
use crate::result::{FamilyOutcome, FamilyResult};

use super::causes::HistoryUnresolved;
use super::contract::{PopulationRead, Side};
use super::state::ClauseState;
use crate::interp::dispatch::{control_kinds, integer_kinds, record_kinds};

/// Every node kind that another family evaluates.
macro_rules! outside_clause {
    () => {
        control_kinds!()
            | integer_kinds!()
            | NodeKind::Order(..)
            | record_kinds!()
            | NodeKind::Let { .. }
            | NodeKind::Field { .. }
            | NodeKind::Tuple { .. }
            | NodeKind::TupleProject { .. }
            | NodeKind::Index { .. }
            | NodeKind::Value(_)
            | NodeKind::Present(_)
            | NodeKind::ReferenceLiteral { .. }
            | NodeKind::Case { .. }
            | NodeKind::UnionValue { .. }
            | NodeKind::Seq { .. }
            | NodeKind::Divide { .. }
            | NodeKind::Rational { .. }
            | NodeKind::RationalNegate(..)
            | NodeKind::Decimal { .. }
            | NodeKind::DecimalNegate(..)
            | NodeKind::ConvertDecimal(..)
            | NodeKind::Ieee(..)
            | NodeKind::IeeeSquareRoot(..)
            | NodeKind::IeeeFloat32Fma(..)
            | NodeKind::IeeeFloat64Fma(..)
            | NodeKind::IeeeNumericEquality(..)
            | NodeKind::IeeeTotalOrder(..)
            | NodeKind::IeeeBitIdentical(..)
            | NodeKind::IeeeToRational(..)
            | NodeKind::Quantity(..)
            | NodeKind::QuantityScale { .. }
            | NodeKind::QuantityScaleDiv { .. }
            | NodeKind::QuantityNegate(_)
            | NodeKind::QuantityPower(..)
            | NodeKind::ConvertScalar(..)
            | NodeKind::ConvertText(..)
            | NodeKind::Collection { .. }
            | NodeKind::Map { .. }
            | NodeKind::ConvertCollection { .. }
            | NodeKind::Query { .. }
            | NodeKind::Flatten(_)
            | NodeKind::Fold { .. }
            | NodeKind::Size(_)
            | NodeKind::Contains(..)
            | NodeKind::BytesLength(_)
            | NodeKind::BytesConcat(..)
            | NodeKind::DropFirst(_)
            | NodeKind::RemoveOne(..)
            | NodeKind::Attribute { .. }
            | NodeKind::Navigate { .. }
            | NodeKind::PlaceReference { .. }
            | NodeKind::PlacePresence { .. }
            | NodeKind::SlotPresence { .. }
            | NodeKind::AllInstances { .. }
            | NodeKind::Lookup { .. }
            | NodeKind::Reaches { .. }
            | NodeKind::ReachesEnd { .. }
            | NodeKind::StepRead { .. }
            | NodeKind::StepIdentityProject { .. }
            | NodeKind::Dispatch { .. }
            | NodeKind::ImportedCall { .. }
            | NodeKind::ProtocolReference { .. }
    };
}

/// Whether the clause family evaluates `kind`.
pub(super) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Pre(_) | NodeKind::PopulationObjects { .. } | NodeKind::History { .. } => true,
        NodeKind::NamedPopulation { .. } => false,
        outside_clause!() => false,
    }
}

/// The form name `Unsupported` reports for one of the clause family's kinds.
pub(super) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Pre(_) => "pre",
        NodeKind::NamedPopulation { .. } => "named_population",
        NodeKind::PopulationObjects { .. } => "population_objects",
        NodeKind::History { .. } => "history",
        outside_clause!() => "clause",
    }
}

/// The clause context of the running frame. A clause node reached in a frame
/// without one is outside the clause entry.
fn context<'a>(
    clause: &'a mut Option<&mut ClauseState>,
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
#[implements("FR-017-AC-3")]
pub(super) fn step(
    machine: &mut Machine<'_, '_>,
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
            let location = machine.checked_location(node)?;
            let continuation = next_pending(machine, node)?;
            let pending_for = |ordinal| EventDescriptor {
                stream_ordinal: ordinal,
                ..continuation.clone()
            };
            match form_v2(
                collection_type,
                occurrences,
                machine.cursor,
                &location,
                pending_for,
            ) {
                Ok(outcome) => Ok(machine.finish(node, outcome)),
                Err(error) => collection_error(machine, node, error),
            }
        }
        NodeKind::History {
            reference,
            object_type,
            field,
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
                let observation = clause.observation_of(node.location());
                let side = Side::of(observation);
                let environment = clause
                    .environment()
                    .ok_or_else(|| fault("clause-environment-absent"))?;
                if let Some(value) = environment.history(side, &object, field) {
                    environment.report(
                        side,
                        observation,
                        ObservedRead::Field {
                            object: object.clone(),
                            owner: object_type.clone(),
                            attribute: field.clone(),
                        },
                    );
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

fn next_pending(
    machine: &Machine<'_, '_>,
    node: CheckedNode<'_>,
) -> Result<EventDescriptor, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let _ = node;
    machine.next_pending(ordinal)
}

fn collection_error(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    error: CollectionV2Error,
) -> Result<Flow, InternalFault> {
    match error {
        CollectionV2Error::Preflight(stopped) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(
            stop_from_preflight(stopped, machine.cursor),
        ))),
        CollectionV2Error::Admission(stopped) => match stop_from_admission(stopped, machine.cursor)
        {
            Ok(()) => Err(fault("accounting-admission-result-was-granted")),
            Err(stopped) => Ok(Flow::AccountingStop(alloc::boxed::Box::new(stopped))),
        },
        CollectionV2Error::Refused(reason) => Ok(machine.finish(node, Outcome::Refused(reason))),
        CollectionV2Error::Undefined(reason) => {
            Ok(machine.finish(node, Outcome::Undefined(reason)))
        }
        CollectionV2Error::Incomplete(record) => {
            Ok(machine.finish(node, Outcome::Incomplete(record)))
        }
        CollectionV2Error::Construction(_) => {
            Err(fault("collection-construction-refused-after-checking"))
        }
        CollectionV2Error::Physical(_) => Err(fault("collection-physical-allocation-failed")),
        CollectionV2Error::SizeOverflow => Err(fault("collection-accounting-size-overflow")),
    }
}
