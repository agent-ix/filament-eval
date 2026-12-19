// SPDX-License-Identifier: AGPL-3.0-or-later
//! Collection nodes (S4): constructors, size and membership reads, removal,
//! queries, flattening, folds and the `Bytes` reads.
//!
//! Cursor grants follow FR-144/FR-145: a
//! constructor element charges `collection.element` before it is evaluated; a
//! visited occurrence charges `collection.visit` before the binder is bound;
//! a membership comparison charges `collection.member-walk` and
//! `collection.member-test` through the kernel's `member_equal`; formation
//! charges `collection.bound` then `collection.result-retain`; a scalar query
//! result retains one occurrence and one result unit, and an accumulator
//! retains `occ(result)`.
//!
//! Evaluation order inside a query keeps all state on the frame's value stack:
//! the source collection first, then the per-form extras the visits have
//! accumulated, with the number of finished visits carried in the node's phase.
//!
//! Not handled here, and so reported as typed `Unsupported` by the coverage
//! scan: `Map` and `ConvertCollection` (no charge order for a map literal, and
//! no collection variant of `ValueLoss` to carry the conversion's loss) and the
//! `only` query (not an FR-145 form). Questions are recorded on IR-590.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;

use filament_checked::NodeKind;
use filament_checked::node::{CheckedNode, Visit};
use filament_exact::accounting_v2::{EventDescriptor, EventKind, EventLocus, GrantRequest, SizeIncrement};
use filament_exact::{
    CardinalityBound, CollectionKind, CollectionType, CollectionV2Error, CollectionValue,
    IdentityCopyError, Integer, IntegerArithmetic, IntegerInterval, IntegerV2Error, LimitKind,
    Outcome, Refusal, Undefined, Value, ValueArc, ValueType, compare_keys,
    evaluate_integer_arithmetic_v2, form_grouped_v2, form_v2, member_equal_v2,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::incomplete::UnavailableObservation;

use crate::result::{FamilyOutcome, FamilyResult};

use super::machine::{Flow, Machine, Stop, fault, stop, stop_from_admission, stop_from_preflight};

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
            retain_scalar(machine, node, Value::Integer(Integer::from(count)))
        }
        NodeKind::Contains(..) => {
            let mut operands = machine.pop_many(2)?.into_iter();
            let (Some(collection), Some(probe)) = (operands.next(), operands.next()) else {
                return Err(fault("contains-operands-missing"));
            };
            // A map's `contains` tests keys only; FR-144 states no charge for it.
            let Value::Collection(collection) = collection else {
                return Err(fault("contains-over-map-has-no-charge-order"));
            };
            match scan(machine, node, &collection, &probe)? {
                Scan::Found => retain_scalar(machine, node, Value::Boolean(true)),
                Scan::Missing => retain_scalar(machine, node, Value::Boolean(false)),
                Scan::Stopped(flow) => Ok(flow),
            }
        }
        NodeKind::DropFirst(_) => {
            let Value::Collection(source) = machine.pop()? else {
                return Err(fault("drop-first-operand-not-collection"));
            };
            let kind = source.collection_type().kind();
            if !matches!(kind, CollectionKind::Sequence | CollectionKind::OrderedSet) {
                return Err(fault("drop-first-refused-after-checking"));
            }
            let target = shrunk_type(source.collection_type(), true)?;
            let survivors = source.elements().iter().skip(1).cloned().collect();
            form_collection(machine, node, &target, survivors, true)
        }
        NodeKind::RemoveOne(..) => {
            let mut operands = machine.pop_many(2)?.into_iter();
            let (Some(Value::Collection(source)), Some(probe)) = (operands.next(), operands.next())
            else {
                return Err(fault("remove-one-operand-not-collection"));
            };
            let types = machine.unit.scope.types();
            if !types
                .admits(source.collection_type().element(), &probe)
                .map_err(|_| fault("remove-one-admission-failed-after-checking"))?
            {
                return Err(fault("remove-one-refused-after-checking"));
            }
            let target = shrunk_type(source.collection_type(), false)?;
            let mut removed = None;
            let mut previous = None;
            for (index, member) in source.elements().iter().enumerate() {
                if matches!(member, Value::UnavailableSequenceOccurrence) {
                    return Ok(unavailable(node, UnavailableObservation::new(index)));
                }
                let repeated = source.collection_type().kind() == CollectionKind::Bag
                    && previous
                        .is_some_and(|value| compare_keys(value, member) == Some(Ordering::Equal));
                previous = Some(member);
                if repeated {
                    continue;
                }
                let continuation = next_pending(machine, node)?;
                let pending_for = |ordinal| EventDescriptor {
                    stream_ordinal: ordinal,
                    ..continuation.clone()
                };
                match member_equal_v2(&probe, member, machine.cursor, pending_for) {
                    Ok(true) => {
                        removed = Some(index);
                        break;
                    }
                    Ok(false) => {}
                    Err(error) => return collection_error(machine, node, error.into()),
                }
            }
            let survivors = source
                .elements()
                .iter()
                .enumerate()
                .filter(|(index, _)| Some(*index) != removed)
                .map(|(_, value)| value.clone())
                .collect();
            form_collection(machine, node, &target, survivors, true)
        }
        NodeKind::Flatten(_) => {
            let Value::Collection(outer) = machine.pop()? else {
                return Err(fault("flatten-operand-not-collection"));
            };
            let result_type = collection_type_of(node)?;
            let mut occurrences = Vec::new();
            for (position, member) in outer.elements().iter().enumerate() {
                let next_pending = flatten_next_pending(
                    machine,
                    node,
                    &outer,
                    position,
                    None,
                    matches!(member, Value::UnavailableSequenceOccurrence),
                )?;
                if let Some(flow) = visit(machine, node, next_pending)? {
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
                    let next_pending = flatten_next_pending(
                        machine,
                        node,
                        &outer,
                        position,
                        Some(inner_position),
                        matches!(element, Value::UnavailableSequenceOccurrence),
                    )?;
                    if let Some(flow) = visit(machine, node, next_pending)? {
                        return Ok(flow);
                    }
                    if matches!(element, Value::UnavailableSequenceOccurrence) {
                        return Ok(unavailable(
                            node,
                            UnavailableObservation::new(inner_position),
                        ));
                    }
                    occurrences.push(element.clone());
                }
            }
            form_collection(machine, node, result_type, occurrences, false)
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
            match crate::bytes::concat(&left, &right) {
                Ok(bytes) => {
                    machine.push(Value::Bytes(bytes));
                    Ok(Flow::Continue)
                }
                Err(_) => Err(fault("bytes-concat-exceeds-capacity")),
            }
        }
        _ => Err(fault("unreachable-family")),
    }
}

// --- constructors -----------------------------------------------------------

/// `K[e1, .., en]`: one `collection.element` before each element expression,
/// then the kernel's formation (membership comparisons, bound, retain).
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
            let next_pending = pending_at(machine, node.at(*element), EventKind::Span)?;
            if let Some(flow) = visit(machine, node, next_pending)? {
                return Ok(flow);
            }
            machine.schedule_operands(node.id(), next(phase)?, &[node.at(*element)]);
            Ok(Flow::Continue)
        }
        None => {
            let values = machine.pop_many(elements.len())?;
            form_collection(machine, node, collection_type, values, false)
        }
    }
}

// --- membership scan --------------------------------------------------------

/// The result of the `contains` scan over a collection.
enum Scan {
    /// A member equal to the probe.
    Found,
    /// No member is equal.
    Missing,
    /// A charge was denied, the comparison stopped, or an unavailable
    /// occurrence was met first.
    Stopped(Flow),
}

/// Scan `collection` in visiting order, a bag's distinct members once each,
/// stopping at the first member equal to `probe`. An unavailable occurrence
/// met before a match stops the scan with no membership charge for it.
fn scan(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    collection: &CollectionValue,
    probe: &Value,
) -> Result<Scan, InternalFault> {
    let bag = collection.collection_type().kind() == CollectionKind::Bag;
    let mut previous: Option<&Value> = None;
    for (position, member) in collection.elements().iter().enumerate() {
        if matches!(member, Value::UnavailableSequenceOccurrence) {
            return Ok(Scan::Stopped(unavailable(
                node,
                UnavailableObservation::new(position),
            )));
        }
        let repeated = bag
            && previous
                .is_some_and(|previous| compare_keys(previous, member) == Some(Ordering::Equal));
        previous = Some(member);
        if repeated {
            continue;
        }
        let continuation = next_pending(machine, node)?;
        let pending_for = |ordinal| EventDescriptor {
            stream_ordinal: ordinal,
            ..continuation.clone()
        };
        match member_equal_v2(probe, member, machine.cursor, pending_for) {
            Ok(true) => return Ok(Scan::Found),
            Ok(false) => {}
            Err(error) => {
                return Ok(Scan::Stopped(collection_error(
                    machine,
                    node,
                    error.into(),
                )?));
            }
        }
    }
    Ok(Scan::Missing)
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
    let next_pending = pending_at(machine, node.at(*body), EventKind::Span)?;
    if let Some(flow) = visit_occurrence(machine, node, visited, element, next_pending)? {
        return Ok(flow);
    }
    machine.bind_slot(*slot, Some(element.clone()))?;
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

/// Charge the visit of occurrence `index`; an unavailable occurrence stops the
/// form after its visit charge.
fn visit_occurrence(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    index: usize,
    element: &Value,
    next_pending: EventDescriptor,
) -> Result<Option<Flow>, InternalFault> {
    let next_pending = if matches!(element, Value::UnavailableSequenceOccurrence) {
        EventDescriptor {
            kind: EventKind::Span,
            stream_ordinal: next_pending.stream_ordinal,
            phase_block: None,
            locus: EventLocus::Settlement(machine.root.clone()),
        }
    } else {
        next_pending
    };
    if let Some(flow) = visit(machine, node, next_pending)? {
        return Ok(Some(flow));
    }
    Ok(matches!(element, Value::UnavailableSequenceOccurrence)
        .then(|| unavailable(node, UnavailableObservation::new(index))))
}

/// Charge one `collection.visit`.
fn visit(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    next_pending: EventDescriptor,
) -> Result<Option<Flow>, InternalFault> {
    let site = machine.checked_location(node)?;
    Ok(machine
        .collection_visit_checkpoint(site, next_pending)
        .err()
        .map(|stop| Flow::AccountingStop(Box::new(stop))))
}

fn pending_at(
    machine: &Machine<'_, '_>,
    node: CheckedNode<'_>,
    kind: EventKind,
) -> Result<EventDescriptor, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    Ok(EventDescriptor {
        kind,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::Checked(machine.checked_location(node)?),
    })
}

fn settlement_pending(machine: &Machine<'_, '_>) -> Result<EventDescriptor, InternalFault> {
    let ordinal = machine
        .cursor
        .pending()
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    Ok(EventDescriptor {
        kind: EventKind::Span,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::Settlement(machine.root.clone()),
    })
}

fn flatten_next_pending(
    machine: &Machine<'_, '_>,
    node: CheckedNode<'_>,
    outer: &CollectionValue,
    outer_index: usize,
    inner_index: Option<usize>,
    terminal: bool,
) -> Result<EventDescriptor, InternalFault> {
    if terminal {
        return settlement_pending(machine);
    }
    let more_inner = match (inner_index, outer.elements().get(outer_index)) {
        (Some(index), Some(Value::Collection(inner))) => index + 1 < inner.elements().len(),
        (None, Some(Value::Collection(inner))) => !inner.elements().is_empty(),
        _ => false,
    };
    let more_outer = outer.elements()[outer_index + 1..]
        .iter()
        .any(|value| matches!(value, Value::Collection(_)
            | Value::UnavailableSequenceOccurrence));
    pending_at(
        machine,
        node,
        if more_inner || more_outer {
            EventKind::CollectionVisit
        } else {
            EventKind::ResultRetention
        },
    )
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
                return Ok(Some(retain_scalar(machine, node, Value::Boolean(decided))?));
            }
            Ok(None)
        }
        Visit::Count => {
            let Value::Integer(count) = machine.pop()? else {
                return Err(fault("count-accumulator-not-integer"));
            };
            let count = if boolean(&result)? {
                count.add(&Integer::from(1_u64))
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
            if !interval.contains(&summand) {
                return Ok(Some(stop(
                    sum_summand(node)?,
                    Outcome::Undefined(Undefined::SumOutOfDomain),
                )));
            }
        }
        machine.push(Value::Integer(summand));
        return Ok(None);
    }
    let Value::Integer(total) = machine.pop()? else {
        return Err(fault("sum-total-not-integer"));
    };
    let continuation = next_pending(machine, node)?;
    let outcome = evaluate_integer_arithmetic_v2(
        IntegerArithmetic::Add(&total, &summand),
        domain,
        machine.cursor,
        continuation,
    );
    Ok(match outcome {
        Ok(total) => {
            machine.push(Value::Integer(total));
            None
        }
        Err(IntegerV2Error::DomainRefused) => {
            Some(stop(node, Outcome::Undefined(Undefined::SumOutOfDomain)))
        }
        Err(error) => Some(super::integer::handle_integer_v2_error(
            machine, node, error,
        )?),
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
            form_collection(machine, node, collection_type_of(node)?, results, false)
        }
        Visit::Filter => {
            let keep = machine.pop_many(visited)?;
            machine.pop()?;
            let survivors = source
                .elements()
                .iter()
                .zip(&keep)
                .filter(|(_, keep)| matches!(keep, Value::Boolean(true)))
                .map(|(element, _)| element.clone())
                .collect::<Vec<_>>();
            form_collection(machine, node, collection_type_of(node)?, survivors, true)
        }
        Visit::Forall | Visit::Exists => {
            machine.pop()?;
            retain_scalar(
                machine,
                node,
                Value::Boolean(matches!(visit, Visit::Forall)),
            )
        }
        Visit::Count => {
            let Value::Integer(count) = machine.pop()? else {
                return Err(fault("count-accumulator-not-integer"));
            };
            machine.pop()?;
            if let Some(interval) = sum_domain(node)? {
                if !interval.contains(&count) {
                    let target = Box::new(interval.clone());
                    return Ok(stop(
                        node,
                        Outcome::Refused(Refusal::IntegerOutOfDomain { target }),
                    ));
                }
            }
            retain_scalar(machine, node, Value::Integer(count))
        }
        Visit::Sum => {
            if visited == 0 {
                machine.pop()?;
                let admits_zero = match sum_domain(node)? {
                    Some(interval) => interval.contains(&Integer::from(0_u64)),
                    None => true,
                };
                if !admits_zero {
                    return Ok(stop(node, Outcome::Undefined(Undefined::SumOutOfDomain)));
                }
                return retain_scalar(machine, node, Value::Integer(Integer::from(0_u64)));
            }
            let total = machine.pop()?;
            machine.pop()?;
            retain_scalar(machine, node, total)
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
        let next_pending = if identity.is_some() || visited != 0 {
            pending_at(machine, node.at(*step), EventKind::Span)?
        } else if visited + 1 < source.elements().len() {
            pending_at(machine, node, EventKind::CollectionVisit)?
        } else {
            pending_at(machine, node, EventKind::ResultRetention)?
        };
        if let Some(flow) = visit_occurrence(machine, node, visited, element, next_pending)? {
            return Ok(flow);
        }
        if identity.is_none() && visited == 0 {
            // `reduce`: the first occurrence initializes the accumulator.
            machine.bind_slot(*accumulator, Some(element.clone()))?;
            visited += 1;
            continue;
        }
        machine.bind_slot(*binder, Some(element.clone()))?;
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
        return Ok(stop(node, Outcome::Undefined(Undefined::EmptyReduction)));
    }
    let result = machine.read_slot(accumulator)?;
    let occurrences = result
        .occ()
        .to_u64()
        .ok_or_else(|| fault("collection-retain-size-overflow"))?;
    if let Some(flow) = grant_custom(
        machine,
        node,
        EventKind::ResultRetention,
        0,
        occurrences,
        alloc::vec![SizeIncrement {
            kind: LimitKind::ValueOccurrences,
            amount: occurrences,
        }],
    )? {
        return Ok(flow);
    }
    machine.push(result);
    Ok(Flow::Continue)
}

// --- shared helpers ---------------------------------------------------------

/// The collection type a node's checked result type names.
fn collection_type_of<'n>(node: CheckedNode<'n>) -> Result<&'n CollectionType, InternalFault> {
    match node.value_type() {
        ValueType::Collection(collection_type) => Ok(&**collection_type),
        _ => Err(fault("result-type-not-a-collection")),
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

fn form_collection(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    collection_type: &CollectionType,
    values: Vec<Value>,
    grouped: bool,
) -> Result<Flow, InternalFault> {
    let location = machine.checked_location(node)?;
    let continuation = next_pending(machine, node)?;
    let pending_for = |ordinal| EventDescriptor {
        stream_ordinal: ordinal,
        ..continuation.clone()
    };
    let outcome = if grouped {
        form_grouped_v2(
            collection_type,
            values,
            machine.cursor,
            &location,
            pending_for,
        )
    } else {
        form_v2(
            collection_type,
            values,
            machine.cursor,
            &location,
            pending_for,
        )
    };
    match outcome {
        Ok(outcome) => Ok(machine.finish(node, outcome)),
        Err(error) => collection_error(machine, node, error),
    }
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
        CollectionV2Error::Physical(IdentityCopyError::Policy(never)) => match never {},
        CollectionV2Error::Physical(IdentityCopyError::Allocation { requested }) => {
            Ok(Flow::Failed(crate::body::BodyFailure::Allocation {
                requested,
            }))
        }
        CollectionV2Error::Physical(IdentityCopyError::Capacity { requested }) => {
            Ok(Flow::Failed(crate::body::BodyFailure::Capacity {
                requested,
            }))
        }
        CollectionV2Error::SizeOverflow => Ok(Flow::Failed(crate::body::BodyFailure::Capacity {
            requested: usize::MAX,
        })),
    }
}

fn grant_custom(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    event_kind: EventKind,
    work: u64,
    results: u64,
    sizes: Vec<SizeIncrement>,
) -> Result<Option<Flow>, InternalFault> {
    let pending = machine.cursor.pending().clone();
    let ordinal = pending
        .stream_ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let mut event = pending;
    event.kind = event_kind;
    event.phase_block = None;
    event.locus = EventLocus::Checked(machine.checked_location(node)?);
    let next_pending = machine.next_pending(ordinal)?;
    let request = GrantRequest {
        event,
        next_pending,
        work,
        results,
        projection: 0,
        sizes,
    };
    match crate::accounting::grant(machine.cursor, request) {
        Ok(()) => Ok(None),
        Err(stop) => Ok(Some(Flow::AccountingStop(alloc::boxed::Box::new(stop)))),
    }
}

/// The scalar retain of a query result: one occurrence and one result unit.
fn retain_scalar(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    value: Value,
) -> Result<Flow, InternalFault> {
    match grant_custom(
        machine,
        node,
        EventKind::ResultRetention,
        0,
        1,
        alloc::vec![SizeIncrement {
            kind: LimitKind::ValueOccurrences,
            amount: 1,
        }],
    )? {
        Some(flow) => Ok(flow),
        None => {
            machine.push(value);
            Ok(Flow::Continue)
        }
    }
}

fn shrunk_type(
    source: &CollectionType,
    shrink_maximum: bool,
) -> Result<CollectionType, InternalFault> {
    let bound = source
        .bound()
        .map(|bound| {
            CardinalityBound::new(
                bound.minimum().saturating_sub(1),
                if shrink_maximum {
                    bound.maximum().saturating_sub(1)
                } else {
                    bound.maximum()
                },
            )
        })
        .transpose()
        .map_err(|_| fault("collection-result-bound-empty"))?;
    Ok(CollectionType::new(
        source.kind(),
        source.element().clone(),
        bound,
    ))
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
