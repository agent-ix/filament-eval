// SPDX-License-Identifier: AGPL-3.0-or-later
//! Collection nodes (S4): constructors, size and membership reads, removal,
//! queries, flattening, folds and the `Bytes` reads.
//!
//! Every kernel operation runs under the execution's bounds; a loop that makes
//! no kernel call within one dispatch polls cancellation once per occurrence.
//!
//! Evaluation order inside a query keeps all state on the frame's value stack:
//! the source collection first, then the per-form extras the visits have
//! accumulated, with the number of finished visits carried in the node's phase.
//!
//! Not handled here, and so reported as typed `Unsupported` by the coverage
//! scan: `Map` and `ConvertCollection` (no formation rule for a map literal, and
//! no collection variant of `ValueLoss` to carry the conversion's loss) and the
//! `only` query (not an FR-145 form). Questions are recorded on IR-590.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;

use filament_checked::NodeKind;
use filament_checked::node::{CheckedNode, Visit};
use filament_exact::{
    CollectionKind, CollectionType, CollectionValue, Integer, IntegerInterval, LimitKind, Needed,
    Outcome, Refusal, SemanticStop, Stop as KernelStop, Undefined, Value, ValueArc, ValueType,
    compare_keys, form, form_grouped, member_equal,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::incomplete::UnavailableObservation;

use crate::collection::{RemovalOutcome, drop_first, remove_one};
use crate::result::{FamilyOutcome, FamilyResult};

use super::machine::{Flow, Machine, Stop, copied, fault, map_outcome, or_stop, stop, undefined};

/// The first phase of a fold's visit loop: phase `LOOP + k` continues after the
/// step of occurrence `k` has completed.
const LOOP: u32 = 3;

/// Whether this family evaluates `kind`. Every kind is named, so a new
/// checked node kind does not compile until it is placed here.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Collection { .. }
        | NodeKind::Flatten(_)
        | NodeKind::Fold { .. }
        | NodeKind::Size(_)
        | NodeKind::Contains(..)
        | NodeKind::BytesLength(_)
        | NodeKind::BytesConcat(..)
        | NodeKind::DropFirst(_)
        | NodeKind::RemoveOne(..) => true,
        NodeKind::Query { visit, .. } => !matches!(visit, Visit::Only),
        // Typed `Unsupported` until the questions on IR-590 are answered.
        NodeKind::Map { .. } | NodeKind::ConvertCollection { .. } => false,
        // Other families.
        NodeKind::Literal(_)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Coerce(..)
        | NodeKind::Local(_)
        | NodeKind::Let { .. }
        | NodeKind::If { .. }
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(_)
        | NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::Connective(..)
        | NodeKind::Not(_)
        | NodeKind::Field { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Present(_)
        | NodeKind::Value(_)
        | NodeKind::OptionSome(_)
        | NodeKind::Call { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::Record { .. }
        | NodeKind::ConvertScalar(..)
        | NodeKind::ConvertText(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Pre(_)
        | NodeKind::PopulationObjects { .. }
        | NodeKind::NamedPopulation { .. }
        | NodeKind::History { .. }
        | NodeKind::Attribute { .. }
        | NodeKind::Navigate { .. }
        | NodeKind::PlaceReference { .. }
        | NodeKind::PlacePresence { .. }
        | NodeKind::SlotPresence { .. }
        | NodeKind::ImportedCall { .. }
        | NodeKind::AllInstances { .. }
        | NodeKind::Lookup { .. }
        | NodeKind::Dispatch { .. }
        | NodeKind::Reaches { .. }
        | NodeKind::ReachesEnd { .. }
        | NodeKind::ProtocolReference { .. }
        | NodeKind::StepRead { .. }
        | NodeKind::StepIdentityProject { .. } => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Collection { .. } => "collection",
        NodeKind::Map { .. } => "map",
        NodeKind::ConvertCollection { .. } => "convert_collection",
        NodeKind::Query { .. } => "query",
        NodeKind::Flatten(_) => "flatten",
        NodeKind::Fold { .. } => "fold",
        NodeKind::Size(_) => "size",
        NodeKind::Contains(..) => "contains",
        NodeKind::BytesLength(_) => "bytes_length",
        NodeKind::BytesConcat(..) => "bytes_concat",
        NodeKind::DropFirst(_) => "drop_first",
        NodeKind::RemoveOne(..) => "remove_one",
        // Other families never reach this family's form name.
        NodeKind::Literal(_)
        | NodeKind::ReferenceLiteral { .. }
        | NodeKind::Coerce(..)
        | NodeKind::Local(_)
        | NodeKind::Let { .. }
        | NodeKind::If { .. }
        | NodeKind::Arithmetic(..)
        | NodeKind::IntegerDivision { .. }
        | NodeKind::Negate(_)
        | NodeKind::Divide { .. }
        | NodeKind::Rational { .. }
        | NodeKind::RationalNegate(..)
        | NodeKind::Decimal { .. }
        | NodeKind::DecimalNegate(..)
        | NodeKind::Ieee(..)
        | NodeKind::IeeeSquareRoot(..)
        | NodeKind::IeeeFloat32Fma(..)
        | NodeKind::IeeeFloat64Fma(..)
        | NodeKind::Quantity(..)
        | NodeKind::QuantityScale { .. }
        | NodeKind::QuantityScaleDiv { .. }
        | NodeKind::QuantityNegate(_)
        | NodeKind::QuantityPower(..)
        | NodeKind::ConvertDecimal(..)
        | NodeKind::Order(..)
        | NodeKind::Equality(..)
        | NodeKind::IeeeNumericEquality(..)
        | NodeKind::IeeeTotalOrder(..)
        | NodeKind::IeeeBitIdentical(..)
        | NodeKind::Connective(..)
        | NodeKind::Not(_)
        | NodeKind::Field { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Present(_)
        | NodeKind::Value(_)
        | NodeKind::OptionSome(_)
        | NodeKind::Call { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::Record { .. }
        | NodeKind::ConvertScalar(..)
        | NodeKind::ConvertText(..)
        | NodeKind::IeeeToRational(..)
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. }
        | NodeKind::Seq { .. }
        | NodeKind::Pre(_)
        | NodeKind::PopulationObjects { .. }
        | NodeKind::NamedPopulation { .. }
        | NodeKind::History { .. }
        | NodeKind::Attribute { .. }
        | NodeKind::Navigate { .. }
        | NodeKind::PlaceReference { .. }
        | NodeKind::PlacePresence { .. }
        | NodeKind::SlotPresence { .. }
        | NodeKind::ImportedCall { .. }
        | NodeKind::AllInstances { .. }
        | NodeKind::Lookup { .. }
        | NodeKind::Dispatch { .. }
        | NodeKind::Reaches { .. }
        | NodeKind::ReachesEnd { .. }
        | NodeKind::ProtocolReference { .. }
        | NodeKind::StepRead { .. }
        | NodeKind::StepIdentityProject { .. } => "collection",
    }
}

/// Run one step of `node` at `phase`.
///
/// # Errors
///
/// A broken invariant.
pub(crate) fn step(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    match node.kind() {
        NodeKind::Collection {
            collection_type,
            elements,
        } => collection(machine, node, phase, collection_type, elements),
        NodeKind::Query { .. } => query(machine, node, phase),
        NodeKind::Fold { .. } => fold(machine, node, phase),
        _ if phase == 0 => {
            let operands = node.children();
            machine.schedule_operands(node.id(), 1, &operands);
            Ok(Flow::Continue)
        }
        NodeKind::Size(_) => {
            let count = match machine.pop()? {
                Value::Collection(collection) => collection.elements().len(),
                Value::Map(map) => map.entries().len(),
                _ => return Err(fault("size-operand-not-collection")),
            };
            machine.push(Value::Integer(Integer::from(count)));
            Ok(Flow::Continue)
        }
        NodeKind::Contains(..) => {
            let mut operands = machine.pop_many(2)?.into_iter();
            let (Some(collection), Some(probe)) = (operands.next(), operands.next()) else {
                return Err(fault("contains-operands-missing"));
            };
            // A map's `contains` tests keys only and is not evaluated here.
            let Value::Collection(collection) = collection else {
                return Err(fault("contains-over-map-not-handled"));
            };
            match scan(machine, node, &collection, &probe) {
                Scan::Found => scalar(machine, Value::Boolean(true)),
                Scan::Missing => scalar(machine, Value::Boolean(false)),
                Scan::Stopped(flow) => Ok(flow),
            }
        }
        NodeKind::DropFirst(_) => {
            let Value::Collection(source) = machine.pop()? else {
                return Err(fault("drop-first-operand-not-collection"));
            };
            match drop_first(&source, machine.exec) {
                Ok(outcome) => Ok(machine.finish(node, outcome)),
                Err(_) => Err(fault("drop-first-refused-after-checking")),
            }
        }
        NodeKind::RemoveOne(..) => {
            let mut operands = machine.pop_many(2)?.into_iter();
            let (Some(Value::Collection(source)), Some(probe)) = (operands.next(), operands.next())
            else {
                return Err(fault("remove-one-operand-not-collection"));
            };
            let types = machine.unit.scope.types();
            match remove_one(&source, &probe, types, machine.exec) {
                Ok(RemovalOutcome::Kernel(outcome)) => Ok(machine.finish(node, outcome)),
                Ok(RemovalOutcome::Incomplete(cause)) => Ok(unavailable(node, cause)),
                Err(_) => Err(fault("remove-one-refused-after-checking")),
            }
        }
        NodeKind::Flatten(_) => {
            let Value::Collection(outer) = machine.pop()? else {
                return Err(fault("flatten-operand-not-collection"));
            };
            let result_type = collection_type_of(node)?;
            let mut occurrences = Vec::new();
            for (position, member) in outer.elements().iter().enumerate() {
                if let Some(flow) = poll(machine, node) {
                    return Ok(flow);
                }
                let inner = match member {
                    Value::Collection(inner) => inner,
                    Value::UnavailableSequenceOccurrence => {
                        return Ok(unavailable(node, UnavailableObservation::new(position)));
                    }
                    _ => return Err(fault("flatten-member-not-collection")),
                };
                for (inner_position, element) in inner.elements().iter().enumerate() {
                    if let Some(flow) = poll(machine, node) {
                        return Ok(flow);
                    }
                    if matches!(element, Value::UnavailableSequenceOccurrence) {
                        return Ok(unavailable(
                            node,
                            UnavailableObservation::new(inner_position),
                        ));
                    }
                    occurrences.push(copied!(machine, node, element));
                }
            }
            let outcome = form(
                result_type,
                occurrences,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, outcome))
        }
        NodeKind::BytesLength(_) => {
            let Value::Bytes(bytes) = machine.pop()? else {
                return Err(fault("bytes-length-operand-not-bytes"));
            };
            machine.push(Value::Integer(crate::bytes::length(&bytes)));
            Ok(Flow::Continue)
        }
        NodeKind::BytesConcat(..) => {
            let mut operands = machine.pop_many(2)?.into_iter();
            let (Some(Value::Bytes(left)), Some(Value::Bytes(right))) =
                (operands.next(), operands.next())
            else {
                return Err(fault("bytes-concat-operand-not-bytes"));
            };
            let bound = machine.exec.bounds().limits().text_input_bytes;
            let joined_length = left.len() as u128 + right.len() as u128;
            if joined_length > u128::from(bound) {
                let reason = KernelStop::ValueLimit {
                    limit: LimitKind::TextInputBytes,
                    bound,
                    needed: Needed::from_size(joined_length),
                };
                return Ok(machine.finish(node, Outcome::Stopped(reason)));
            }
            match crate::bytes::concat(&left, &right) {
                Ok(bytes) => {
                    let joined = or_stop!(
                        machine,
                        node,
                        Value::bytes(&bytes, machine.exec.bounds(), machine.exec.builder())
                    );
                    machine.push(joined);
                    Ok(Flow::Continue)
                }
                Err(_) => Err(fault("bytes-concat-exceeds-capacity")),
            }
        }
        _ => Err(fault("unreachable-family")),
    }
}

// --- constructors -----------------------------------------------------------

/// `K[e1, .., en]`: each element expression, then the kernel's formation.
fn collection(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
    collection_type: &CollectionType,
    elements: &[filament_checked::node::NodeId],
) -> Result<Flow, InternalFault> {
    let done = usize::try_from(phase).map_err(|_| fault("phase-outside-usize"))?;
    match elements.get(done) {
        Some(element) => {
            machine.schedule_operands(node.id(), next(phase)?, &[node.at(*element)]);
            Ok(Flow::Continue)
        }
        None => {
            let values = machine.pop_many(elements.len())?;
            let outcome = form(
                collection_type,
                values,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, outcome))
        }
    }
}

// --- membership scan --------------------------------------------------------

/// The result of the `contains` scan over a collection.
#[allow(clippy::large_enum_variant, reason = "bounded numbers are held inline")]
enum Scan {
    /// A member equal to the probe.
    Found,
    /// No member is equal.
    Missing,
    /// The comparison stopped, or an unavailable occurrence was met first.
    Stopped(Flow),
}

/// Scan `collection` in visiting order, a bag's distinct members once each,
/// stopping at the first member equal to `probe`. An unavailable occurrence
/// met before a match stops the scan.
fn scan(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    collection: &CollectionValue,
    probe: &Value,
) -> Scan {
    let bag = collection.collection_type().kind() == CollectionKind::Bag;
    let mut previous: Option<&Value> = None;
    for (position, member) in collection.elements().iter().enumerate() {
        if matches!(member, Value::UnavailableSequenceOccurrence) {
            return Scan::Stopped(unavailable(node, UnavailableObservation::new(position)));
        }
        let mut repeated = false;
        if let (true, Some(previous)) = (bag, previous) {
            match compare_keys(
                previous,
                member,
                machine.exec.bounds(),
                machine.exec.builder(),
            ) {
                Ok(order) => repeated = order == Some(Ordering::Equal),
                Err(reason) => return Scan::Stopped(stop(node, Outcome::Stopped(reason))),
            }
        }
        previous = Some(member);
        if repeated {
            continue;
        }
        match member_equal(probe, member, machine.exec.bounds(), machine.exec.builder()) {
            Outcome::Completed(true) => return Scan::Found,
            Outcome::Completed(false) => {}
            Outcome::Stopped(reason) => return Scan::Stopped(stop(node, Outcome::Stopped(reason))),
        }
    }
    Scan::Missing
}

// --- queries ----------------------------------------------------------------

/// The number of values a visit form keeps above its source after `visited`
/// occurrences have been visited and their results processed.
const fn extras(visit: Visit, visited: usize) -> usize {
    match visit {
        Visit::Map | Visit::Filter => visited,
        Visit::Count => 1,
        Visit::Sum => {
            if visited == 0 {
                0
            } else {
                1
            }
        }
        Visit::Forall | Visit::Exists | Visit::Only => 0,
    }
}

/// `map`, `filter`, `forall`, `exists`, `count` and `sum` over one collection.
fn query(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    let NodeKind::Query {
        visit,
        slot,
        source,
        body,
        ..
    } = node.kind()
    else {
        return Err(fault("query-step-on-other-node"));
    };
    if phase == 0 {
        machine.schedule_operands(node.id(), 1, &[node.at(*source)]);
        return Ok(Flow::Continue);
    }
    let visited = usize::try_from(phase - 1).map_err(|_| fault("phase-outside-usize"))?;
    if visited == 0 {
        if matches!(visit, Visit::Count) {
            machine.push(Value::Integer(Integer::from(0_u64)));
        }
    } else {
        let result = machine.pop()?;
        if let Some(flow) = record(machine, node, *visit, visited - 1, result)? {
            return Ok(flow);
        }
    }
    let source = source_at(machine, extras(*visit, visited))?;
    let Some(element) = source.elements().get(visited) else {
        return finish_query(machine, node, *visit, &source);
    };
    if let Some(flow) = visit_occurrence(node, visited, element) {
        return Ok(flow);
    }
    let copy = copied!(machine, node, element);
    machine.bind_slot(*slot, Some(copy))?;
    machine.schedule_operands(node.id(), next(phase)?, &[node.at(*body)]);
    Ok(Flow::Continue)
}

/// The source collection `extra` values below the top of the value stack.
fn source_at(
    machine: &Machine<'_, '_>,
    extra: usize,
) -> Result<ValueArc<CollectionValue>, InternalFault> {
    let values = &machine.state.values;
    let position = values
        .len()
        .checked_sub(extra + 1)
        .ok_or_else(|| fault("value-stack-empty"))?;
    match values.get(position) {
        Some(Value::Collection(collection)) => Ok(ValueArc::clone(collection)),
        _ => Err(fault("query-source-not-collection")),
    }
}

/// An unavailable occurrence stops the form at its visit.
fn visit_occurrence(node: CheckedNode<'_>, index: usize, element: &Value) -> Option<Flow> {
    matches!(element, Value::UnavailableSequenceOccurrence)
        .then(|| unavailable(node, UnavailableObservation::new(index)))
}

/// Poll cancellation at one visit of a loop that runs inside one dispatch.
fn poll(machine: &mut Machine<'_, '_>, node: CheckedNode<'_>) -> Option<Flow> {
    machine
        .exec
        .bounds()
        .poll()
        .err()
        .map(|reason| stop(node, Outcome::Stopped(reason)))
}

/// Record the body result of occurrence `index`; a decisive result ends the
/// query now.
fn record(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    visit: Visit,
    index: usize,
    result: Value,
) -> Result<Option<Flow>, InternalFault> {
    match visit {
        Visit::Map => {
            machine.push(result);
            Ok(None)
        }
        Visit::Filter => {
            boolean(&result)?;
            machine.push(result);
            Ok(None)
        }
        Visit::Forall | Visit::Exists => {
            let decided = boolean(&result)?;
            // `forall` is decided by the first false, `exists` by the first true.
            if decided == matches!(visit, Visit::Exists) {
                machine.pop()?;
                machine.push(Value::Boolean(decided));
                return Ok(Some(Flow::Continue));
            }
            Ok(None)
        }
        Visit::Count => {
            let Value::Integer(count) = machine.pop()? else {
                return Err(fault("count-accumulator-not-integer"));
            };
            let count = if boolean(&result)? {
                match machine.exec.add(&count, &Integer::from(1_u64), None) {
                    Outcome::Completed(count) => count,
                    other => {
                        return Ok(Some(
                            machine.finish(node, map_outcome(other, Value::Integer)),
                        ));
                    }
                }
            } else {
                count
            };
            machine.push(Value::Integer(count));
            Ok(None)
        }
        Visit::Sum => sum_occurrence(machine, node, index, result),
        Visit::Only => Err(fault("only-query-not-handled")),
    }
}

/// Add the summand of occurrence `index` to the running total: the first
/// summand seeds it with no addition.
fn sum_occurrence(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    index: usize,
    summand: Value,
) -> Result<Option<Flow>, InternalFault> {
    let Value::Integer(summand) = summand else {
        return Err(fault("sum-over-a-non-integer-family"));
    };
    let domain = sum_domain(node)?;
    if index == 0 {
        if let Some(interval) = domain {
            match machine.exec.add(&summand, &Integer::zero(), Some(interval)) {
                Outcome::Completed(_) => {}
                Outcome::Stopped(KernelStop::Semantic(SemanticStop::Refused(
                    Refusal::IntegerOutOfDomain { .. },
                ))) => {
                    return Ok(Some(stop(
                        sum_summand(node)?,
                        undefined(Undefined::SumOutOfDomain),
                    )));
                }
                other => {
                    return Ok(Some(
                        machine.finish(node, map_outcome(other, Value::Integer)),
                    ));
                }
            }
        }
        machine.push(Value::Integer(summand));
        return Ok(None);
    }
    let Value::Integer(total) = machine.pop()? else {
        return Err(fault("sum-total-not-integer"));
    };
    let outcome = machine.exec.add(&total, &summand, domain);
    Ok(match outcome {
        Outcome::Completed(total) => {
            machine.push(Value::Integer(total));
            None
        }
        Outcome::Stopped(KernelStop::Semantic(SemanticStop::Refused(
            Refusal::IntegerOutOfDomain { .. },
        ))) => Some(stop(node, undefined(Undefined::SumOutOfDomain))),
        other => Some(machine.finish(node, map_outcome(other, Value::Integer))),
    })
}

/// The summand node of a `sum` query.
fn sum_summand(node: CheckedNode<'_>) -> Result<CheckedNode<'_>, InternalFault> {
    match node.kind() {
        NodeKind::Query { body, .. } => Ok(node.at(*body)),
        _ => Err(fault("sum-on-other-node")),
    }
}

/// The interval `sum<N>` and `count<N>` retain into: `None` for `Integer`.
fn sum_domain<'n>(node: CheckedNode<'n>) -> Result<Option<&'n IntegerInterval>, InternalFault> {
    match node.value_type() {
        ValueType::Integer => Ok(None),
        ValueType::Int(interval) => Ok(Some(interval)),
        _ => Err(fault("sum-over-a-non-integer-family")),
    }
}

/// End a query whose source is exhausted (or whose empty source has no value).
fn finish_query(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    visit: Visit,
    source: &CollectionValue,
) -> Result<Flow, InternalFault> {
    let visited = source.elements().len();
    match visit {
        Visit::Map => {
            let results = machine.pop_many(visited)?;
            machine.pop()?;
            let outcome = form(
                collection_type_of(node)?,
                results,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, outcome))
        }
        Visit::Filter => {
            let keep = machine.pop_many(visited)?;
            machine.pop()?;
            let survivors = source
                .elements()
                .iter()
                .zip(&keep)
                .filter(|(_, keep)| matches!(keep, Value::Boolean(true)))
                .map(|(element, _)| element)
                .collect::<Vec<_>>();
            let mut copies = Vec::with_capacity(survivors.len());
            for element in survivors {
                copies.push(copied!(machine, node, element));
            }
            let survivors = copies;
            let outcome = form_grouped(
                collection_type_of(node)?,
                survivors,
                machine.exec.bounds(),
                machine.exec.builder(),
            );
            Ok(machine.finish(node, outcome))
        }
        Visit::Forall | Visit::Exists => {
            machine.pop()?;
            machine.push(Value::Boolean(matches!(visit, Visit::Forall)));
            Ok(Flow::Continue)
        }
        Visit::Count => {
            let Value::Integer(count) = machine.pop()? else {
                return Err(fault("count-accumulator-not-integer"));
            };
            machine.pop()?;
            if let Some(interval) = sum_domain(node)? {
                let outcome = machine.exec.add(&count, &Integer::zero(), Some(interval));
                return Ok(machine.finish(node, map_outcome(outcome, Value::Integer)));
            }
            machine.push(Value::Integer(count));
            Ok(Flow::Continue)
        }
        Visit::Sum => {
            if visited == 0 {
                machine.pop()?;
                if let Some(interval) = sum_domain(node)? {
                    let zero = Integer::zero();
                    match machine.exec.add(&zero, &zero, Some(interval)) {
                        Outcome::Completed(_) => {}
                        Outcome::Stopped(KernelStop::Semantic(SemanticStop::Refused(
                            Refusal::IntegerOutOfDomain { .. },
                        ))) => return Ok(stop(node, undefined(Undefined::SumOutOfDomain))),
                        other => {
                            return Ok(machine.finish(node, map_outcome(other, Value::Integer)));
                        }
                    }
                }
                machine.push(Value::Integer(Integer::zero()));
                return Ok(Flow::Continue);
            }
            let total = machine.pop()?;
            machine.pop()?;
            machine.push(total);
            Ok(Flow::Continue)
        }
        Visit::Only => Err(fault("only-query-not-handled")),
    }
}

// --- folds ------------------------------------------------------------------

/// `fold<A>(acc, x in c: step, identity: i)` and `reduce<A>(acc, x in c: step)`.
///
/// The accumulator lives in its slot; the source stays on the value stack.
fn fold(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    phase: u32,
) -> Result<Flow, InternalFault> {
    let NodeKind::Fold {
        accumulator,
        identity,
        source,
        ..
    } = node.kind()
    else {
        return Err(fault("fold-step-on-other-node"));
    };
    match phase {
        0 => {
            machine.schedule_operands(node.id(), 1, &[node.at(*source)]);
            Ok(Flow::Continue)
        }
        1 => match identity {
            Some(identity) => {
                machine.schedule_operands(node.id(), 2, &[node.at(*identity)]);
                Ok(Flow::Continue)
            }
            None => fold_visits(machine, node, 0),
        },
        2 => {
            let initial = machine.pop()?;
            machine.bind_slot(*accumulator, Some(initial))?;
            fold_visits(machine, node, 0)
        }
        _ => {
            let finished =
                usize::try_from(phase - LOOP).map_err(|_| fault("phase-outside-usize"))?;
            let result = machine.pop()?;
            machine.bind_slot(*accumulator, Some(result))?;
            fold_visits(machine, node, finished + 1)
        }
    }
}

/// Visit occurrences from `visited` on until a step must be evaluated or the
/// source is exhausted.
fn fold_visits(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    mut visited: usize,
) -> Result<Flow, InternalFault> {
    let NodeKind::Fold {
        accumulator,
        binder,
        identity,
        step,
        ..
    } = node.kind()
    else {
        return Err(fault("fold-step-on-other-node"));
    };
    let source = source_at(machine, 0)?;
    loop {
        let Some(element) = source.elements().get(visited) else {
            return finish_fold(machine, node, *accumulator, identity.is_some(), visited);
        };
        if let Some(flow) = visit_occurrence(node, visited, element) {
            return Ok(flow);
        }
        if identity.is_none() && visited == 0 {
            // `reduce`: the first occurrence initializes the accumulator.
            let copy = copied!(machine, node, element);
            machine.bind_slot(*accumulator, Some(copy))?;
            visited += 1;
            continue;
        }
        let copy = copied!(machine, node, element);
        machine.bind_slot(*binder, Some(copy))?;
        let continuation = LOOP
            .checked_add(u32::try_from(visited).map_err(|_| fault("phase-outside-u32"))?)
            .ok_or_else(|| fault("phase-outside-u32"))?;
        machine.schedule_operands(node.id(), continuation, &[node.at(*step)]);
        return Ok(Flow::Continue);
    }
}

/// Retain the accumulator of a finished fold or reduce.
fn finish_fold(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    accumulator: usize,
    has_identity: bool,
    visited: usize,
) -> Result<Flow, InternalFault> {
    machine.pop()?;
    if visited == 0 && !has_identity {
        return Ok(stop(node, undefined(Undefined::EmptyReduction)));
    }
    let result = machine.read_slot(accumulator)?;
    Ok(machine.finish(node, result))
}

// --- shared helpers ---------------------------------------------------------

/// The collection type a node's checked result type names.
fn collection_type_of<'n>(node: CheckedNode<'n>) -> Result<&'n CollectionType, InternalFault> {
    match node.value_type() {
        ValueType::Collection(collection_type) => Ok(&**collection_type),
        _ => Err(fault("result-type-not-a-collection")),
    }
}

/// Push a scalar query result.
fn scalar(machine: &mut Machine<'_, '_>, value: Value) -> Result<Flow, InternalFault> {
    machine.push(value);
    Ok(Flow::Continue)
}

/// End the frame at `node` with the semantic cause of an unavailable occurrence.
fn unavailable(node: CheckedNode<'_>, cause: UnavailableObservation) -> Flow {
    Flow::Stop(Stop {
        outcome: FamilyOutcome::FamilyEvaluated(FamilyResult::Incomplete(Box::new(cause))),
        location: node.location().clone(),
    })
}

fn boolean(value: &Value) -> Result<bool, InternalFault> {
    match value {
        Value::Boolean(value) => Ok(*value),
        _ => Err(fault("predicate-not-boolean")),
    }
}

fn next(phase: u32) -> Result<u32, InternalFault> {
    phase
        .checked_add(1)
        .ok_or_else(|| fault("phase-outside-u32"))
}
