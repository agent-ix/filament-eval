// SPDX-License-Identifier: AGPL-3.0-or-later
//! Structured nodes (S2b): `Let`, `Field`, `Tuple`, `TupleProject`, `Index`,
//! `Value`, `Present`, `Case` and `UnionValue`.
//!
//! Composite construction and Index use the caller's Cursor. Tuple and union
//! constructors expose their member and result-retention checkpoints; Index
//! charges a collection visit followed by result retention. `Let`, field and
//! position reads, `Present`, `Value` and `Case` selection add no event. A
//! `Case` evaluates only the selected arm.
//!
//! `Seq` and `ReferenceLiteral` are not handled here; the coverage scan
//! reports them as typed `Unsupported` until the questions on IR-590 are
//! answered (the charge order of a `seq` element, and the universe of a
//! reference literal).

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use filament_canonical::{Node, NodeRef};
use filament_checked::NodeKind;
use filament_checked::node::{CheckedNode, IndexedKind, StepIdentityMember};
use filament_exact::accounting_v2::{
    Cursor, EventDescriptor, EventKind, EventLocus, GrantRequest, SizeIncrement,
};
use filament_exact::{
    FieldValue, LimitKind, OptionValue, Outcome, PathSegment, Undefined, Value,
    compare_keys,
};
use filament_semantic_value::catalog::InternalFault;
use filament_semantic_value::declaration::{CompositeEvaluationError, CompositeShape};
use ix_trace_rs::implements;

use super::dispatch::{control_kinds, integer_kinds, record_kinds};
use super::machine::{Flow, Machine, Stop, fault, stop};
use super::records::CompositeDescriptor;
use crate::cause::{StepIdentityProjectRefusal, StepIdentityProjectRefused};
use crate::result::{FamilyOutcome, FamilyResult};

/// Every node kind that another family evaluates.
macro_rules! outside_structured {
    () => {
        control_kinds!()
            | integer_kinds!()
            | NodeKind::Order(..)
            | record_kinds!()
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
            | NodeKind::Dispatch { .. }
            | NodeKind::ImportedCall { .. }
            | NodeKind::ProtocolReference { .. }
            | NodeKind::Pre(_)
            | NodeKind::NamedPopulation { .. }
            | NodeKind::PopulationObjects { .. }
            | NodeKind::History { .. }
    };
}

/// The `Bytes` encoding an identity composite of kind `wire` holds, when
/// `value` is one: a composite of the checker-local step identity type
/// `protocol/step_identity_type/<wire>` with one `Bytes` slot.
fn identity_bytes<'v>(value: &'v Value, wire: &str) -> Option<&'v [u8]> {
    let Value::Composite(composite) = value else {
        return None;
    };
    let path = composite.declaration().path();
    let [
        PathSegment::Text(a),
        PathSegment::Text(b),
        PathSegment::Text(c),
    ] = path.as_slice()
    else {
        return None;
    };
    if a != "protocol" || b != "step_identity_type" || c != wire {
        return None;
    }
    match composite.slots() {
        [FieldValue::Present(Value::Bytes(bytes))] => Some(bytes),
        _ => None,
    }
}

fn identity_text<'d>(value: NodeRef<'d>, name: &str) -> Option<&'d str> {
    match value.get(name)?.node() {
        Node::String(text) => Some(text),
        _ => None,
    }
}

fn identity_fields(value: NodeRef<'_>, names: &[&str]) -> bool {
    let Node::Object(mut members) = value.node() else {
        return false;
    };
    members.len() == names.len() && members.all(|(name, _)| names.contains(&name))
}

fn identity_ordinal(value: NodeRef<'_>, name: &str) -> Option<u64> {
    let digits = identity_text(value, name)?;
    if digits.is_empty()
        || (digits.len() > 1 && digits.starts_with('0'))
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    digits.parse().ok()
}

/// The canonical shape emitted by FSL's `MessageOccurrence::enc`,
/// `ThreadPath::enc` and `PathStep::enc`, including every identity component.
#[implements("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
fn message_identity(value: NodeRef<'_>) -> Option<()> {
    if !identity_fields(value, &["type", "instance", "node", "path", "ordinal"])
        || identity_text(value, "type")? != "message-occurrence"
    {
        return None;
    }
    let instance = identity_ordinal(value, "instance")?;
    identity_text(value, "node")?;
    identity_ordinal(value, "ordinal")?;
    let path = value.get("path")?;
    if !identity_fields(path, &["type", "instance", "steps"])
        || identity_text(path, "type")? != "thread-path"
        || identity_ordinal(path, "instance")? != instance
    {
        return None;
    }
    let Node::Array(steps) = path.get("steps")?.node() else {
        return None;
    };
    for step in steps {
        if identity_fields(step, &["node", "branch", "ordinal"]) {
            identity_text(step, "node")?;
            identity_text(step, "branch")?;
        } else if identity_fields(step, &["template", "ordinal"]) {
            identity_text(step, "template")?;
        } else {
            return None;
        }
        identity_ordinal(step, "ordinal")?;
    }
    Some(())
}

/// Decode a delivery identity (FSpec FR-828 "Identities and types"): the
/// canonical object `{"type":"delivery-identity","message":<message>,
/// "index":"<decimal>"}` into its `member`, the message identity typed
/// `result_type` or the index. Refuses, never panics, on a non-delivery
/// operand or malformed bytes.
#[implements("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
pub fn project_step_identity(
    operand: &Value,
    member: StepIdentityMember,
    result_type: &filament_exact::ValueType,
) -> Result<Value, StepIdentityProjectRefused> {
    use filament_canonical::{Limits, read};
    let refuse = |reason| StepIdentityProjectRefused { reason };
    let bytes = identity_bytes(operand, "delivery")
        .ok_or_else(|| refuse(StepIdentityProjectRefusal::NotDelivery))?;
    let malformed = || refuse(StepIdentityProjectRefusal::Malformed);
    // The operand has already passed the caller's identity admission. A
    // projection must not impose a second, smaller identity byte allowance.
    let admitted_bytes = u64::try_from(bytes.len()).map_err(|_| malformed())?;
    let document = read(bytes, admitted_bytes).map_err(|_| malformed())?;
    let root = document.root();
    if !identity_fields(root, &["type", "message", "index"])
        || identity_text(root, "type") != Some("delivery-identity")
    {
        return Err(malformed());
    }
    let index = identity_ordinal(root, "index").ok_or_else(malformed)?;
    let message = root.get("message").ok_or_else(malformed)?;
    message_identity(message).ok_or_else(malformed)?;
    let canonical =
        filament_canonical::to_vec(&root, Limits::new(admitted_bytes)).map_err(|_| malformed())?;
    if canonical != bytes {
        return Err(malformed());
    }
    match member {
        StepIdentityMember::Index => Ok(Value::Integer(filament_exact::Integer::from(index))),
        StepIdentityMember::Message => {
            let filament_exact::ValueType::Composite(key) = result_type else {
                return Err(malformed());
            };
            let encoded = filament_canonical::to_vec(&message, Limits::new(admitted_bytes))
                .map_err(|_| malformed())?;
            Ok(filament_exact::from_admitted_slots(
                key.clone(),
                Box::new([FieldValue::Present(Value::Bytes(encoded))]),
            ))
        }
    }
}

/// Whether this family evaluates `kind`.
pub(crate) fn handles(kind: &NodeKind) -> bool {
    match kind {
        NodeKind::Let { .. }
        | NodeKind::Field { .. }
        | NodeKind::Tuple { .. }
        | NodeKind::TupleProject { .. }
        | NodeKind::Index { .. }
        | NodeKind::Value(_)
        | NodeKind::Present(_)
        | NodeKind::StepIdentityProject { .. }
        | NodeKind::Case { .. }
        | NodeKind::UnionValue { .. } => true,
        NodeKind::ReferenceLiteral { .. } | NodeKind::Seq { .. } => false,
        outside_structured!() => false,
    }
}

/// The form name `Unsupported` reports for one of this family's kinds.
pub(crate) fn form_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Let { .. } => "let",
        NodeKind::Field { .. } => "field",
        NodeKind::Tuple { .. } => "tuple",
        NodeKind::TupleProject { .. } => "tuple_project",
        NodeKind::Index { .. } => "index",
        NodeKind::Value(_) => "value",
        NodeKind::Present(_) => "present",
        NodeKind::StepIdentityProject { .. } => "step_identity_project",
        NodeKind::ReferenceLiteral { .. } => "reference_literal",
        NodeKind::Case { .. } => "case",
        NodeKind::UnionValue { .. } => "union_value",
        NodeKind::Seq { .. } => "seq",
        outside_structured!() => "structured",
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
        NodeKind::Let {
            slot, value, body, ..
        } => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*value)]);
                Ok(Flow::Continue)
            }
            _ => {
                let bound = machine.pop()?;
                machine.bind_slot(*slot, Some(bound))?;
                machine.schedule(*body, 0);
                Ok(Flow::Continue)
            }
        },
        NodeKind::Case {
            scrutinee,
            declaration,
            arms,
        } => match phase {
            0 => {
                machine.schedule_operands(node.id(), 1, &[node.at(*scrutinee)]);
                Ok(Flow::Continue)
            }
            _ => {
                let Value::Union(union) = machine.pop()? else {
                    return Err(fault("case-scrutinee-not-union"));
                };
                let members = union_members(machine, declaration)?;
                let arm = arms
                    .iter()
                    .find(|arm| {
                        members
                            .get(arm.member)
                            .and_then(|member| member.member())
                            .is_some_and(|binding| binding.variant() == union.variant())
                    })
                    .ok_or_else(|| fault("case-arm-matches-no-member"))?;
                if arm.binders.len() != union.payload().len() {
                    return Err(fault("case-binders-differ-from-payload"));
                }
                for (slot, payload) in arm.binders.iter().zip(union.payload()) {
                    machine.bind_slot(*slot, Some(payload.clone()))?;
                }
                machine.schedule(arm.body, 0);
                Ok(Flow::Continue)
            }
        },
        _ if phase == 0 => {
            let operands = node.children();
            machine.schedule_operands(node.id(), 1, &operands);
            Ok(Flow::Continue)
        }
        NodeKind::StepIdentityProject { member, .. } => {
            let operand = machine.pop()?;
            match project_step_identity(&operand, *member, node.value_type()) {
                Ok(value) => {
                    machine.push(value);
                    Ok(Flow::Continue)
                }
                Err(refusal) => Ok(Flow::Stop(Stop {
                    outcome: FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(Box::new(
                        refusal,
                    ))),
                    location: node.location().clone(),
                })),
            }
        }
        NodeKind::Field {
            field, optional, ..
        } => {
            let operand = machine.pop()?;
            let Value::Composite(composite) = operand else {
                return Err(fault("field-operand-not-record"));
            };
            let types = machine.unit.scope.types();
            let declared = match types.composite(field.declaration()) {
                Some(declaration) => match declaration.shape() {
                    CompositeShape::Record(fields) => fields,
                    CompositeShape::Tuple(_) | CompositeShape::Union(_) => {
                        return Err(fault("field-declaration-not-a-record"));
                    }
                },
                None => return Err(fault("field-declaration-unknown")),
            };
            let position = declared
                .iter()
                .position(|declared| declared.name() == field.name())
                .ok_or_else(|| fault("field-not-declared"))?;
            let slot = composite
                .slots()
                .get(position)
                .ok_or_else(|| fault("field-slot-outside-record"))?;
            if *optional {
                // An optional field reads as an option: present for a present
                // slot, none for an absent or null one.
                let payload_type = declared[position].value_type().clone();
                let option = match slot {
                    FieldValue::Present(value) => OptionValue::present(payload_type, value.clone())
                        .map_err(|_| fault("optional-field-not-admitted"))?,
                    FieldValue::Absent | FieldValue::Null => OptionValue::none(payload_type),
                };
                machine.push(option);
            } else {
                match slot {
                    FieldValue::Present(value) => machine.push(value.clone()),
                    FieldValue::Absent | FieldValue::Null => {
                        return Err(fault("required-field-has-no-value"));
                    }
                }
            }
            Ok(Flow::Continue)
        }
        NodeKind::TupleProject { position, .. } => {
            let Value::Composite(tuple) = machine.pop()? else {
                return Err(fault("tuple-project-operand-not-tuple"));
            };
            match tuple.slots().get(*position) {
                Some(FieldValue::Present(value)) => {
                    machine.push(value.clone());
                    Ok(Flow::Continue)
                }
                Some(FieldValue::Absent | FieldValue::Null) | None => {
                    Err(fault("tuple-position-has-no-value"))
                }
            }
        }
        NodeKind::Tuple {
            declaration,
            arguments,
        } => {
            let mut values = machine.pop_many(arguments.len())?.into_iter();
            let positions = arguments
                .iter()
                .map(|_| {
                    let value = values.next();
                    let deferred: filament_semantic_value::declaration::Deferred<'_> =
                        Box::new(move |_: &mut Cursor<'_>| {
                            Ok(match value {
                                Some(value) => Outcome::Completed(value),
                                None => Outcome::Completed(Value::UnavailableSequenceOccurrence),
                            })
                        });
                    deferred
                })
                .collect::<Vec<_>>();
            let descriptor = CompositeDescriptor::new(machine, node)?;
            match machine.unit.scope.types().evaluate_tuple(
                declaration.clone(),
                positions,
                machine.cursor,
                &|checkpoint, ordinal| descriptor.describe(checkpoint, ordinal),
            ) {
                Ok(outcome) => Ok(machine.finish(node, outcome)),
                Err(CompositeEvaluationError::Accounting(stop)) => {
                    Ok(Flow::AccountingStop(Box::new(stop.into())))
                }
                Err(CompositeEvaluationError::Environment(failure)) => Ok(Flow::Failed(
                    crate::body::BodyFailure::fsv_environment(failure, None),
                )),
                Err(CompositeEvaluationError::Construction(_)) => {
                    Err(fault("tuple-construction-refused"))
                }
            }
        }
        NodeKind::UnionValue {
            declaration,
            member,
            arguments,
        } => {
            let mut values = machine.pop_many(arguments.len())?.into_iter();
            let members = union_members(machine, declaration)?;
            let variant = members
                .get(*member)
                .and_then(|member| member.member())
                .map(|binding| binding.variant().clone())
                .ok_or_else(|| fault("union-member-unsealed"))?;
            let payload = arguments
                .iter()
                .map(|_| {
                    let value = values.next();
                    let deferred: filament_semantic_value::declaration::Deferred<'_> =
                        Box::new(move |_: &mut Cursor<'_>| {
                            Ok(match value {
                                Some(value) => Outcome::Completed(value),
                                None => Outcome::Completed(Value::UnavailableSequenceOccurrence),
                            })
                        });
                    deferred
                })
                .collect::<Vec<_>>();
            let descriptor = CompositeDescriptor::new(machine, node)?;
            match machine.unit.scope.types().evaluate_union(
                declaration.clone(),
                variant,
                payload,
                machine.cursor,
                &|checkpoint, ordinal| descriptor.describe(checkpoint, ordinal),
            ) {
                Ok(outcome) => Ok(machine.finish(node, outcome)),
                Err(CompositeEvaluationError::Accounting(stop)) => {
                    Ok(Flow::AccountingStop(Box::new(stop.into())))
                }
                Err(CompositeEvaluationError::Environment(failure)) => Ok(Flow::Failed(
                    crate::body::BodyFailure::fsv_environment(failure, None),
                )),
                Err(CompositeEvaluationError::Construction(_)) => {
                    Err(fault("union-construction-refused"))
                }
            }
        }
        NodeKind::Present(_) => {
            let Value::Option(option) = machine.pop()? else {
                return Err(fault("present-operand-not-option"));
            };
            machine.push(Value::Boolean(option.payload().is_some()));
            Ok(Flow::Continue)
        }
        NodeKind::Value(_) => {
            let Value::Option(option) = machine.pop()? else {
                return Err(fault("value-operand-not-option"));
            };
            match option.payload() {
                Some(payload) => {
                    machine.push(payload.clone());
                    Ok(Flow::Continue)
                }
                None => Ok(stop(node, Outcome::Undefined(Undefined::NoneValue))),
            }
        }
        NodeKind::Index { kind, .. } => {
            let operands = machine.pop_many(2)?;
            let element = match (kind, &operands[0], &operands[1]) {
                (IndexedKind::Sequence | IndexedKind::OrderedSet, Value::Collection(c), index) => {
                    let Value::Integer(index) = index else {
                        return Err(fault("index-operand-not-integer"));
                    };
                    index
                        .to_u64()
                        .and_then(|position| usize::try_from(position).ok())
                        .and_then(|position| c.elements().get(position))
                }
                (IndexedKind::Map, Value::Map(map), key) => map
                    .entries()
                    .iter()
                    .find(|(candidate, _)| {
                        compare_keys(candidate, key) == Some(core::cmp::Ordering::Equal)
                    })
                    .map(|(_, value)| value),
                _ => return Err(fault("index-operands-do-not-match-kind")),
            };
            // An unmet index obligation is undefined before the collection
            // visit checkpoint.
            let Some(element) = element else {
                return Ok(stop(node, Outcome::Undefined(Undefined::NoElement)));
            };
            let location = machine.checked_location(node)?;
            let next_ordinal = machine
                .cursor
                .pending()
                .stream_ordinal
                .checked_add(1)
                .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
            let next_pending = EventDescriptor {
                kind: EventKind::ResultRetention,
                stream_ordinal: next_ordinal,
                phase_block: None,
                locus: EventLocus::Checked(location.clone()),
            };
            if let Err(stop) = machine.collection_visit_checkpoint(location, next_pending) {
                return Ok(Flow::AccountingStop(Box::new(stop)));
            }
            let occ = element.occ();
            let Some(occurrences) = occ.to_u64() else {
                let event = machine.cursor.pending().clone();
                let pending = event.clone();
                let paid = machine.cursor.snapshot();
                return Ok(Flow::AccountingStop(Box::new(
                    crate::accounting::AccountingStop::AmountOverflow {
                        event,
                        pending,
                        paid,
                    },
                )));
            };
            if let Some(flow) = index_grant(
                machine,
                node,
                EventKind::ResultRetention,
                0,
                occurrences,
                vec![SizeIncrement {
                    kind: LimitKind::ValueOccurrences,
                    amount: occurrences,
                }],
                EventKind::Span,
            )? {
                return Ok(flow);
            }
            machine.push(element.clone());
            Ok(Flow::Continue)
        }
        _ => Err(fault("unreachable-family")),
    }
}

/// Charge the two Cursor checkpoints owned by a structured Index operation.
fn index_grant(
    machine: &mut Machine<'_, '_>,
    node: CheckedNode<'_>,
    kind: EventKind,
    work: u64,
    results: u64,
    sizes: Vec<SizeIncrement>,
    next_kind: EventKind,
) -> Result<Option<Flow>, InternalFault> {
    let ordinal = machine.cursor.pending().stream_ordinal;
    let next_ordinal = ordinal
        .checked_add(1)
        .ok_or_else(|| fault("accounting-stream-ordinal-overflow"))?;
    let location = machine.checked_location(node)?;
    let event = EventDescriptor {
        kind,
        stream_ordinal: ordinal,
        phase_block: None,
        locus: EventLocus::Checked(location.clone()),
    };
    let next_pending = if next_kind == EventKind::ResultRetention {
        EventDescriptor {
            kind: next_kind,
            stream_ordinal: next_ordinal,
            phase_block: None,
            locus: EventLocus::Checked(location),
        }
    } else {
        machine.next_pending(next_ordinal)?
    };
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
        Err(stop) => Ok(Some(Flow::AccountingStop(Box::new(stop)))),
    }
}

/// The resolved members of the union `declaration`, in declaration order.
fn union_members<'m>(
    machine: &Machine<'m, '_>,
    declaration: &filament_exact::NodeKey,
) -> Result<&'m [filament_semantic_value::declaration::UnionMemberDeclaration], InternalFault> {
    let types = machine.unit.scope.types();
    match types.composite(declaration.clone()) {
        Some(declared) => match declared.shape() {
            CompositeShape::Union(members) => Ok(members),
            CompositeShape::Record(_) | CompositeShape::Tuple(_) => {
                Err(fault("union-declaration-not-a-union"))
            }
        },
        None => Err(fault("union-declaration-unknown")),
    }
}
