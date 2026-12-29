// SPDX-License-Identifier: AGPL-3.0-or-later
//! Focused tests of the owning result codec and its checked adapter boundary.

use alloc::{boxed::Box, vec};

use filament_canonical::Limits;
use filament_exact::{
    CallFrame, Cancel, IeeeExactLoss, LimitKind, Outcome, PathSegment, StorageBudget, StorageClass,
    ValueLimits, ValueType,
};
use filament_semantic_value::{catalog::InternalFault, location::ExpressionOwner};
use ix_trace_rs::trace;

use crate::{
    origins::CheckedOriginMaps, BodyFailure, EnvironmentRefusal, Exec, ExecutionBackendChoice,
    FamilyOutcome, FrameRecord, ReferenceUnresolved, StopRecord, StorageLimits, UnsupportedCause,
    UntranslatableConstruct, UntranslatableLocation,
};

use super::*;

struct Owners;

macro_rules! unsupported_leaves {
    ($($leaf:ty),+ $(,)?) => {
        $(impl ResultLeaf<$leaf> for Owners {
            fn write<S: Sink + ?Sized>(&self, _: &$leaf, _: &mut Writer<'_, S>) -> WireResult<()> {
                Err(ResultWireError::UnsupportedOwner)
            }

            fn read(&self, _: NodeRef<'_>, _: &mut ResultReadScope<'_>) -> WireResult<$leaf> {
                Err(ResultWireError::UnsupportedOwner)
            }
        })+
    };
}

unsupported_leaves!(
    Location,
    CheckedInvariantCause,
    CallAdmissionFailure,
    EnvironmentFailure,
    SuppliedStop,
    UnsupportedHelperStop,
);

impl ResultLeaf<UnsupportedEntry> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        value: &UnsupportedEntry,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        write_unsupported_entry(value, self, writer)
    }

    fn read(
        &self,
        node: NodeRef<'_>,
        scope: &mut ResultReadScope<'_>,
    ) -> WireResult<UnsupportedEntry> {
        read_unsupported_entry(node, self, scope)
    }
}

impl ResultLeaf<ValueType> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        value: &ValueType,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        if !matches!(value, ValueType::Timestamp) {
            return Err(ResultWireError::UnsupportedOwner);
        }
        Ok(writer.string("fixture-timestamp")?)
    }

    fn read(&self, node: NodeRef<'_>, _: &mut ResultReadScope<'_>) -> WireResult<ValueType> {
        match text(node)? {
            "fixture-timestamp" => Ok(ValueType::Timestamp),
            _ => Err(ResultWireError::Invalid),
        }
    }
}

impl ResultLeaf<InputRefusal> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        value: &InputRefusal,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        write_input_refusal(value, writer)
    }

    fn read(&self, node: NodeRef<'_>, scope: &mut ResultReadScope<'_>) -> WireResult<InputRefusal> {
        read_input_refusal(node, scope)
    }
}

impl ResultLeaf<ExpressionLocation> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        _: &ExpressionLocation,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        Ok(writer.string("fixture-expression")?)
    }

    fn read(
        &self,
        value: NodeRef<'_>,
        _: &mut ResultReadScope<'_>,
    ) -> WireResult<ExpressionLocation> {
        if text(value)? != "fixture-expression" {
            return Err(ResultWireError::Invalid);
        }
        Ok(ExpressionLocation::at(ExpressionOwner::Expression, &[]))
    }
}

impl ResultLeaf<ValueLoss> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        value: &ValueLoss,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        write_value_loss(value, writer, |_, _| Err(ResultWireError::UnsupportedOwner))
    }

    fn read(&self, value: NodeRef<'_>, scope: &mut ResultReadScope<'_>) -> WireResult<ValueLoss> {
        read_value_loss(value, scope, |_, _| Err(ResultWireError::UnsupportedOwner))
    }
}

fn key(ordinal: u64, bounds: &Bounds, storage: &StorageBudget) -> WireResult<NodeKey> {
    Ok(NodeKey::construct(
        "fixture".into(),
        vec![PathSegment::Text("call".into())],
        ordinal,
        bounds,
        storage,
    )?)
}

impl ResultLeaf<NodeKey> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        value: &NodeKey,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        write_count(writer, value.ordinal())
    }

    fn read(&self, node: NodeRef<'_>, scope: &mut ResultReadScope<'_>) -> WireResult<NodeKey> {
        key(count(node)?, scope.bounds(), scope.storage())
    }
}

impl ResultLeaf<Stop> for Owners {
    fn write<S: Sink + ?Sized>(&self, stop: &Stop, writer: &mut Writer<'_, S>) -> WireResult<()> {
        let Stop::ValueLimit {
            limit,
            bound,
            needed: Needed::Exact(needed),
        } = stop
        else {
            return Err(ResultWireError::UnsupportedOwner);
        };
        writer.begin_array()?;
        writer.string(match limit {
            LimitKind::LiveOccurrences => "live-frames",
            LimitKind::IntegerBits => "value-limit",
            _ => return Err(ResultWireError::UnsupportedOwner),
        })?;
        write_count(writer, *bound)?;
        write_count(writer, *needed)?;
        Ok(writer.end_array()?)
    }

    fn read(&self, node: NodeRef<'_>, _: &mut ResultReadScope<'_>) -> WireResult<Stop> {
        let [kind, bound, needed] = fields(node)?;
        Ok(Stop::ValueLimit {
            limit: fixture_limit(kind)?,
            bound: count(bound)?,
            needed: Needed::Exact(count(needed)?),
        })
    }
}

impl ResultLeaf<filament_exact::StopRecord> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        stop: &filament_exact::StopRecord,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        let Some(filament_exact::StopNeeded {
            amount: Needed::Exact(needed),
            ..
        }) = stop.needed
        else {
            return Err(ResultWireError::UnsupportedOwner);
        };
        writer.begin_array()?;
        writer.string(stop.cause.as_str())?;
        write_count(writer, stop.bound.ok_or(ResultWireError::Invalid)?)?;
        write_count(writer, needed)?;
        match stop.steps {
            Some(steps) => write_count(writer, steps)?,
            None => writer.null()?,
        }
        writer.begin_array()?;
        for frame in &stop.call_stack {
            writer.string(&frame.callee)?;
        }
        writer.end_array()?;
        match stop.position {
            Some(position) => write_count(writer, position.index)?,
            None => writer.null()?,
        }
        Ok(writer.end_array()?)
    }

    fn read(
        &self,
        node: NodeRef<'_>,
        scope: &mut ResultReadScope<'_>,
    ) -> WireResult<filament_exact::StopRecord> {
        let [kind, bound, needed, steps, frames, position] = fields(node)?;
        let limit = fixture_limit(kind)?;
        let mut stop = filament_exact::StopRecord::from_kernel(
            Stop::ValueLimit {
                limit,
                bound: count(bound)?,
                needed: Needed::Exact(count(needed)?),
            },
            "storage.session_bytes",
        )
        .map_err(|_| ResultWireError::Invalid)?;
        stop.steps = match steps.node() {
            Node::Null => None,
            _ => Some(count(steps)?),
        };
        stop.position = match position.node() {
            Node::Null => None,
            _ => Some(filament_exact::RoutePosition {
                kind: "sample",
                index: count(position)?,
            }),
        };
        let frames = array(frames)?;
        stop.call_stack = scope.list(frames.len())?;
        for frame in frames {
            stop.call_stack.push(CallFrame {
                callee: scope.copy_text(text(frame)?)?,
                location: None,
            });
        }
        Ok(stop)
    }
}

fn fixture_limit(node: NodeRef<'_>) -> WireResult<LimitKind> {
    match text(node)? {
        "live-frames" => Ok(LimitKind::LiveOccurrences),
        "value-limit" => Ok(LimitKind::IntegerBits),
        _ => Err(ResultWireError::Invalid),
    }
}

impl ResultLeaf<Value> for Owners {
    fn write<S: Sink + ?Sized>(&self, value: &Value, writer: &mut Writer<'_, S>) -> WireResult<()> {
        let Value::Boolean(value) = value else {
            return Err(ResultWireError::UnsupportedOwner);
        };
        writer.begin_object()?;
        writer.name("type")?;
        writer.string("boolean")?;
        writer.name("value")?;
        writer.bool(*value)?;
        Ok(writer.end_object()?)
    }

    fn read(&self, value: NodeRef<'_>, _: &mut ResultReadScope<'_>) -> WireResult<Value> {
        let Node::Object(mut members) = value.node() else {
            return Err(ResultWireError::Invalid);
        };
        let (Some(("type", kind)), Some(("value", value)), None) =
            (members.next(), members.next(), members.next())
        else {
            return Err(ResultWireError::Invalid);
        };
        let Node::Bool(value) = value.node() else {
            return Err(ResultWireError::Invalid);
        };
        if text(kind)? != "boolean" {
            return Err(ResultWireError::Invalid);
        }
        Ok(Value::Boolean(value))
    }
}

impl ResultLeaf<FamilyResult> for Owners {
    fn write<S: Sink + ?Sized>(
        &self,
        value: &FamilyResult,
        writer: &mut Writer<'_, S>,
    ) -> WireResult<()> {
        let FamilyResult::Refused(cause) = value else {
            return Err(ResultWireError::UnsupportedOwner);
        };
        let reference = &ReferenceUnresolved as &dyn filament_semantic_value::catalog::CatalogCoded;
        if cause.catalog_code() != reference.catalog_code()
            || cause.catalog_fields() != reference.catalog_fields()
        {
            return Err(ResultWireError::UnsupportedOwner);
        }
        Ok(writer.string("reference-unresolved")?)
    }

    fn read(
        &self,
        value: NodeRef<'_>,
        scope: &mut ResultReadScope<'_>,
    ) -> WireResult<FamilyResult> {
        if text(value)? != "reference-unresolved" {
            return Err(ResultWireError::UnsupportedOwner);
        }
        Ok(FamilyResult::Refused(scope.boxed(ReferenceUnresolved)?))
    }
}

impl ResultOwners for Owners {
    fn fault_identity(&self, stage: &str, invariant: &str) -> Option<FaultIdentity> {
        (stage == "fixture" && invariant == "call-site").then_some(FaultIdentity {
            stage: "fixture",
            invariant: "call-site",
            fields: &["node"],
            kernel_cause: false,
        })
    }

    fn operation_identity(&self, operation: &str) -> Option<&'static str> {
        (operation == "fixture.operation").then_some("fixture.operation")
    }
}

const fn limits() -> ValueLimits {
    ValueLimits {
        integer_bits: 1024,
        decimal_digits: 1024,
        scale_expansion: 1024,
        text_input_bytes: 4096,
        text_scalars: 4096,
        normalized_scalars: 4096,
        unit_edges: 64,
        value_occurrences: 256,
    }
}

fn encode(result: &Result<Evaluation, CallFailure>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut writer = Writer::new(&mut bytes, Limits::new(4096));
    write_result(result, &Owners, &mut writer).unwrap();
    writer.finish().unwrap();
    bytes
}

fn decode(bytes: &[u8], storage: &StorageBudget) -> WireResult<RetainedResult> {
    let document = filament_canonical::read(bytes, 4096).expect("PL-3 fixture document");
    let bounds = Bounds::new(limits(), Cancel::new());
    read_result(document.root(), &Owners, &bounds, storage)
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn unsupported_entries_round_trip_native_causes_constructs_and_locations() {
    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let keys = StorageBudget::new(StorageClass::Retained, 4096);
    let bounds = Bounds::new(limits(), Cancel::new());
    let expression = || {
        UntranslatableLocation::Expression(ExpressionLocation::root(ExpressionOwner::Expression))
    };
    for (backend, cause) in [
        (
            ExecutionBackendChoice::Interpreter,
            UnsupportedCause::NotSupplied,
        ),
        (
            ExecutionBackendChoice::Jit,
            UnsupportedCause::EnvironmentRefused(EnvironmentRefusal::ExecutableMemoryRefused),
        ),
        (
            ExecutionBackendChoice::Aot,
            UnsupportedCause::Untranslatable {
                construct: UntranslatableConstruct::ExpressionForm("case".into()),
                location: expression(),
            },
        ),
        (
            ExecutionBackendChoice::Jit,
            UnsupportedCause::Untranslatable {
                construct: UntranslatableConstruct::ValueType(Box::new(ValueType::Timestamp)),
                location: UntranslatableLocation::FunctionParameter {
                    function: key(7, &bounds, &keys).unwrap(),
                    slot: usize::MAX,
                },
            },
        ),
        (
            ExecutionBackendChoice::Aot,
            UnsupportedCause::Untranslatable {
                construct: UntranslatableConstruct::Operation(key(9, &bounds, &keys).unwrap()),
                location: expression(),
            },
        ),
    ] {
        let original = Err(CallFailure::Unsupported(UnsupportedEntry {
            backend,
            cause,
        }));
        let bytes = encode(&original);
        let retained = decode(&bytes, &storage).unwrap();
        assert_eq!(
            retained.as_result().as_ref().unwrap_err(),
            original.as_ref().unwrap_err()
        );
        drop(retained);
        assert_eq!(storage.live(), 0);
    }
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn unsupported_entry_denies_bad_members_and_keeps_names_and_boxes_charged() {
    for payload in [
        r#"["gpu",["not-supplied",null]]"#,
        r#"["aot",["not-supplied",{}]]"#,
        r#"["jit",["environment-refused","unknown-resource"]]"#,
        r#"["aot",["untranslatable",[["expression-form","case"]]]]"#,
        r#"["aot",["untranslatable",[["value-type","Timestamp"],["expression","fixture-expression"]]]]"#,
        r#"["jit",["untranslatable",[["expression-form","case"],["function-parameter",["7","01"]]]]]"#,
        r#"["aot",["untranslatable",[["expression-form","case"],["expression","fixture-expression","extra"]]]]"#,
    ] {
        let bytes = alloc::format!(
            r#"["filament.evaluation-result/v2","call-failure",["unsupported",{payload}]]"#
        );
        let storage = StorageBudget::new(StorageClass::Retained, 4096);
        assert!(matches!(
            decode(bytes.as_bytes(), &storage),
            Err(ResultWireError::Invalid)
        ));
        assert_eq!(storage.live(), 0);
    }

    for (construct, retained_bytes) in [
        (UntranslatableConstruct::ExpressionForm("case".into()), 4),
        (
            UntranslatableConstruct::ValueType(Box::new(ValueType::Timestamp)),
            core::mem::size_of::<ValueType>(),
        ),
    ] {
        let original = Err(CallFailure::Unsupported(UnsupportedEntry {
            backend: ExecutionBackendChoice::Aot,
            cause: UnsupportedCause::Untranslatable {
                construct,
                location: UntranslatableLocation::Expression(ExpressionLocation::root(
                    ExpressionOwner::Expression,
                )),
            },
        }));
        let bytes = encode(&original);
        let retained_bytes = filament_exact::length_amount(retained_bytes);
        let storage = StorageBudget::new(StorageClass::Retained, retained_bytes);
        let retained = decode(&bytes, &storage).unwrap();
        assert_eq!(storage.live(), retained_bytes);
        drop(retained);
        assert_eq!(storage.live(), 0);

        let small = StorageBudget::new(StorageClass::Retained, retained_bytes - 1);
        assert!(matches!(
            decode(&bytes, &small),
            Err(ResultWireError::Stopped(Stop::Physical(
                PhysicalStop::WorkspaceLimit { .. }
            )))
        ));
        assert_eq!(small.live(), 0);
    }
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn ieee_loss_members_preserve_variants_and_reject_noncanonical_flags() {
    use filament_exact::IeeeFlag;
    use filament_semantic_value::loss::LocatedLoss;

    let storage = StorageBudget::new(StorageClass::Retained, 1 << 20);
    let mut evaluation = Evaluation::completed(Value::Boolean(true));
    evaluation.losses = [
        ValueLoss::IeeeExact(IeeeExactLoss::NegativeZeroSign),
        ValueLoss::IeeeFlags(
            [IeeeFlag::Overflow, IeeeFlag::Inexact]
                .into_iter()
                .collect(),
        ),
    ]
    .into_iter()
    .map(|loss| LocatedLoss {
        location: ExpressionLocation::at(ExpressionOwner::Expression, &[]),
        loss,
    })
    .collect();
    let expected = Ok(evaluation);
    let bytes = encode(&expected);
    let retained = decode(&bytes, &storage).unwrap();
    assert_eq!(
        retained.as_result().as_ref().unwrap().losses,
        expected.as_ref().unwrap().losses,
    );
    drop(retained);
    assert_eq!(storage.live(), 0);
    let source = core::str::from_utf8(&bytes).unwrap();
    let expected_flags = r#"["overflow","inexact"]"#;
    assert!(source.contains(expected_flags));
    for malformed in [
        r#"[]"#,
        r#"["inexact","overflow"]"#,
        r#"["overflow","overflow"]"#,
    ] {
        let edited = source.replace(expected_flags, malformed);
        assert!(matches!(
            decode(edited.as_bytes(), &storage),
            Err(ResultWireError::Invalid)
        ));
        assert_eq!(storage.live(), 0);
    }
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn input_refusals_keep_every_native_variant_and_reject_wrong_shapes() {
    let storage = StorageBudget::new(StorageClass::Retained, 64);
    for refusal in [
        InputRefusal::UnknownFunction("f".into()),
        InputRefusal::Arity {
            declared: 1,
            supplied: 2,
        },
        InputRefusal::WrongValueKind { parameter: 0 },
        InputRefusal::DanglingReference {
            parameter: usize::MAX,
        },
        InputRefusal::UnknownClause("C".into()),
        InputRefusal::ObservationsMismatch,
        InputRefusal::DuplicateClause("C".into()),
    ] {
        let expected = Err(CallFailure::Input(refusal));
        let bytes = encode(&expected);
        let retained = decode(&bytes, &storage).unwrap();
        assert_eq!(
            retained.as_result().as_ref().unwrap_err(),
            expected.as_ref().unwrap_err()
        );
    }

    for payload in [
        r#"["missing-name","f"]"#,
        r#"["unknown-function",null]"#,
        r#"["unknown-clause","C","extra"]"#,
        r#"["arity",["1"]]"#,
        r#"["wrong-value-kind","01"]"#,
        r#"["dangling-reference",1]"#,
        r#"["observations-mismatch",[]]"#,
    ] {
        let bytes = alloc::format!(
            r#"["filament.evaluation-result/v2","call-failure",["input",{payload}]]"#
        );
        assert!(matches!(
            decode(bytes.as_bytes(), &storage),
            Err(ResultWireError::Invalid)
        ));
        assert_eq!(storage.live(), 0);
    }
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn input_refusal_name_stays_charged_until_drop_and_denial_retains_nothing() {
    let bytes = encode(&Err(CallFailure::Input(InputRefusal::UnknownFunction(
        "name".into(),
    ))));
    let storage = StorageBudget::new(StorageClass::Retained, 4);
    let retained = decode(&bytes, &storage).unwrap();
    assert_eq!(storage.live(), 4);
    drop(retained);
    assert_eq!(storage.live(), 0);

    let small = StorageBudget::new(StorageClass::Retained, 3);
    assert!(matches!(
        decode(&bytes, &small),
        Err(ResultWireError::Stopped(Stop::Physical(
            PhysicalStop::WorkspaceLimit { .. }
        )))
    ));
    assert_eq!(small.live(), 0);
}

#[test]
#[trace("FSL-FR-1059-AC-3")]
fn in_process_results_keep_their_typed_evaluation_or_failure() {
    let result = RetainedResult::in_process(Ok(Evaluation::completed(Value::Boolean(true))));
    let evaluation = result.as_result().as_ref().unwrap();
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));

    let cause = BodyFailure::Capacity {
        requested: Needed::Unrepresentable,
    };
    let result = RetainedResult::in_process(Err(CallFailure::Body(Box::new(cause))));
    let failure = result.as_result().as_ref().unwrap_err();
    assert!(matches!(
        failure,
        CallFailure::Body(cause) if matches!(**cause, BodyFailure::Capacity { requested: Needed::Unrepresentable })
    ));
}

#[test]
#[trace("FSL-FR-1059-AC-3")]
fn completed_values_are_canonical_typed_nodes_and_exact_counts() {
    let mut evaluation = Evaluation::completed(Value::Boolean(true));
    evaluation.peak_live_occurrences = u64::MAX;
    let bytes = encode(&Ok(evaluation));
    assert_eq!(bytes.as_slice(), br#"["filament.evaluation-result/v2","evaluation",[["completed",{"type":"boolean","value":true}],null,[],null,"18446744073709551615"]]"#);
    let storage = StorageBudget::new(StorageClass::Retained, 512);
    let retained = decode(&bytes, &storage).unwrap();
    let value = retained.as_result().as_ref().unwrap();
    assert!(matches!(
        value.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));
    assert_eq!(value.peak_live_occurrences, u64::MAX);
    assert_eq!(storage.live(), 0);
    let bare =
        br#"["filament.evaluation-result/v2","evaluation",[["completed",true],null,[],null,"1"]]"#;
    assert!(matches!(
        decode(bare, &storage),
        Err(ResultWireError::Invalid)
    ));
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn family_owner_and_evaluator_frame_metadata_survive_exactly() {
    let value = Evaluation {
        outcome: FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(Box::new(
            ReferenceUnresolved,
        ))),
        location: None,
        losses: Vec::new(),
        stop: Some(Box::new(StopRecord {
            operation: None,
            location: None,
            frames: vec![FrameRecord {
                callee: None,
                site: None,
            }],
            depth: 1,
            steps: u64::MAX,
            canonical: None,
        })),
        peak_live_occurrences: 17,
    };
    let bytes = encode(&Ok(value));
    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let retained = decode(&bytes, &storage).unwrap();
    let value = retained.as_result().as_ref().unwrap();
    assert!(matches!(
        value.outcome,
        FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(_))
    ));
    let stop = value.stop.as_ref().unwrap();
    assert_eq!(stop.frames.len(), 1);
    assert_eq!(stop.depth, 1);
    assert_eq!(stop.steps, u64::MAX);
    assert_eq!(
        storage.live(),
        filament_exact::length_amount(
            core::mem::size_of::<StopRecord>() + core::mem::size_of::<FrameRecord>()
        )
    );

    let malformed = core::str::from_utf8(&bytes)
        .unwrap()
        .replace("family-refused", "family-undefined");
    let before = storage.live();
    assert!(matches!(
        decode(malformed.as_bytes(), &storage),
        Err(ResultWireError::Invalid)
    ));
    assert_eq!(storage.live(), before);
    drop(retained);
    assert_eq!(storage.live(), 0);
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn stop_operation_round_trips_only_through_static_owner_identity() {
    let value = Evaluation {
        outcome: FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(Box::new(
            ReferenceUnresolved,
        ))),
        location: None,
        losses: Vec::new(),
        stop: Some(Box::new(StopRecord {
            operation: Some("fixture.operation"),
            location: None,
            frames: Vec::new(),
            depth: 0,
            steps: 1,
            canonical: None,
        })),
        peak_live_occurrences: 0,
    };
    let bytes = encode(&Ok(value));
    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let retained = decode(&bytes, &storage).unwrap();
    assert_eq!(
        retained
            .as_result()
            .as_ref()
            .unwrap()
            .stop
            .as_ref()
            .unwrap()
            .operation,
        Some("fixture.operation")
    );
    drop(retained);
    assert_eq!(storage.live(), 0);

    let invalid = core::str::from_utf8(&bytes)
        .unwrap()
        .replace("fixture.operation", "unknown.operation");
    assert!(matches!(
        decode(invalid.as_bytes(), &storage),
        Err(ResultWireError::UnsupportedOwner)
    ));
    assert_eq!(storage.live(), 0);

    let malformed = core::str::from_utf8(&bytes)
        .unwrap()
        .replace("\"fixture.operation\"", "9");
    assert!(matches!(
        decode(malformed.as_bytes(), &storage),
        Err(ResultWireError::Invalid)
    ));
    assert_eq!(storage.live(), 0);

    let unauthorized = Evaluation {
        outcome: FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(Box::new(
            ReferenceUnresolved,
        ))),
        location: None,
        losses: Vec::new(),
        stop: Some(Box::new(StopRecord {
            operation: Some("unknown.operation"),
            location: None,
            frames: Vec::new(),
            depth: 0,
            steps: 1,
            canonical: None,
        })),
        peak_live_occurrences: 0,
    };
    let mut rejected = Vec::new();
    let mut writer = Writer::new(&mut rejected, Limits::new(4096));
    assert!(matches!(
        write_result(&Ok(unauthorized), &Owners, &mut writer),
        Err(ResultWireError::UnsupportedOwner)
    ));
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn wire_preserves_owned_failure_and_rolls_back_unknown_static_payload() {
    let original = CallFailure::Body(Box::new(BodyFailure::Capacity {
        requested: Needed::Unrepresentable,
    }));
    let bytes = encode(&Err(original));
    let allocation = filament_exact::length_amount(core::mem::size_of::<BodyFailure>());
    let storage = StorageBudget::new(StorageClass::Retained, allocation + 13);
    let _preexisting = storage.reserve(13).unwrap();
    let retained = decode(&bytes, &storage).unwrap();
    let failure = retained.as_result().as_ref().unwrap_err();
    assert!(
        matches!(failure, CallFailure::Body(cause) if matches!(**cause, BodyFailure::Capacity { requested: Needed::Unrepresentable }))
    );
    assert_eq!(storage.live(), allocation + 13);
    drop(retained);
    assert_eq!(storage.live(), 13);
    let small = StorageBudget::new(StorageClass::Retained, allocation + 12);
    let _preexisting = small.reserve(13).unwrap();
    assert!(matches!(
        decode(&bytes, &small),
        Err(ResultWireError::Stopped(Stop::Physical(
            PhysicalStop::WorkspaceLimit { .. }
        )))
    ));
    assert_eq!(small.live(), 13);

    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let _preexisting = storage.reserve(13).unwrap();
    let fault =
        InternalFault::new("fixture", "call-site").with_named(vec![("node", "value".into())]);
    let fault = encode(&Err(CallFailure::Fault(fault)));
    let retained = decode(&fault, &storage).unwrap();
    let decoded = retained.as_result().as_ref().unwrap_err();
    assert!(matches!(decoded, CallFailure::Fault(error) if error.named()[0].0 == "node"));
    let invalid = br#"["filament.evaluation-result/v2","call-failure",["fault",["fixture","call-site",null,[["node","value"],["foreign-key","discard"]]]]]"#;
    let before = storage.live();
    assert!(matches!(
        decode(invalid, &storage),
        Err(ResultWireError::Invalid)
    ));
    assert_eq!(storage.live(), before);
    drop(retained);
    assert_eq!(storage.live(), 13);
}

#[test]
#[trace("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
fn common_stop_matches_the_native_cause_and_executed_frame_order() {
    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let bounds = Bounds::new(limits(), Cancel::new());
    let origins = CheckedOriginMaps {
        units: &[],
        expression: None,
    };
    let mut exec = Exec::new(&bounds, &origins, StorageLimits::default());
    let evaluate = |exec: &Exec<'_>| {
        let stop = Stop::ValueLimit {
            limit: LimitKind::LiveOccurrences,
            bound: 3,
            needed: Needed::Exact(4),
        };
        let record = exec.stop_record(Some(&stop), None);
        Ok(Evaluation {
            outcome: FamilyOutcome::Evaluated(Outcome::Stopped(stop)),
            location: None,
            losses: Vec::new(),
            stop: Some(Box::new(record)),
            peak_live_occurrences: 0,
        })
    };
    let bytes = encode(&evaluate(&exec));
    let pre_body = decode(&bytes, &storage).unwrap();
    let record = pre_body
        .as_result()
        .as_ref()
        .unwrap()
        .stop
        .as_ref()
        .unwrap();
    assert!(record.frames.is_empty());
    assert_eq!(record.depth, 0);
    assert_eq!(record.steps, 0);
    drop(pre_body);

    let pre_body = core::str::from_utf8(&bytes).unwrap();
    for invalid in [
        pre_body.replace("live-frames", "value-limit"),
        pre_body.replace(
            "\"live-frames\",\"3\",\"4\",\"0\",[],null",
            "\"live-frames\",\"3\",\"4\",\"0\",[],\"5\"",
        ),
    ] {
        assert_ne!(invalid, pre_body);
        assert!(matches!(
            decode(invalid.as_bytes(), &storage),
            Err(ResultWireError::Invalid)
        ));
    }

    for ordinal in [1, 2] {
        exec.push_frame(FrameRecord {
            callee: Some(key(ordinal, &bounds, &storage).unwrap()),
            site: None,
        });
    }
    assert_eq!(exec.begin_dispatch().unwrap(), 1);
    exec.set_carried(0, 3);
    let document = encode(&evaluate(&exec));
    let retained = decode(&document, &storage).unwrap();
    let record = retained
        .as_result()
        .as_ref()
        .unwrap()
        .stop
        .as_ref()
        .unwrap();
    assert_eq!(record.depth, 4);
    assert_eq!(record.steps, 1);
    assert_eq!(record.frames.len(), 2);
    assert_eq!(record.frames[0].callee.as_ref().unwrap().ordinal(), 2);
    assert_eq!(record.frames[1].callee.as_ref().unwrap().ordinal(), 1);
    let live = storage.live();
    let document = core::str::from_utf8(&document).unwrap();
    let common_prefix = r#"["live-frames","3","4","1","#;
    let cause_mismatch = document.replacen(common_prefix, r#"["value-limit","3","4","1","#, 1);
    let bound_mismatch = document.replacen(common_prefix, r#"["live-frames","2","4","1","#, 1);
    for (invalid, expected_common) in [
        (&cause_mismatch, ("value-limit", 3)),
        (&bound_mismatch, ("live-frames", 2)),
    ] {
        let parsed = filament_canonical::read(invalid.as_bytes(), 4096).unwrap();
        let [_, _, evaluation] = fields(parsed.root()).unwrap();
        let [outcome, _, _, wrapper, _] = fields(evaluation).unwrap();
        let [_, native] = fields(outcome).unwrap();
        let [_, _, _, _, _, common] = fields(wrapper).unwrap();
        let [native_cause, native_bound, _] = fields(native).unwrap();
        let [common_cause, common_bound, _, _, _, _] = fields(common).unwrap();
        let native_summary = (text(native_cause).unwrap(), count(native_bound).unwrap());
        let common_summary = (text(common_cause).unwrap(), count(common_bound).unwrap());
        assert_eq!(native_summary, ("live-frames", 3));
        assert_eq!(common_summary, expected_common);
        assert_ne!(common_summary, native_summary);
    }
    for invalid in [
        cause_mismatch,
        bound_mismatch,
        document.replace(
            "\"live-frames\",\"3\",\"4\",\"1\"",
            "\"live-frames\",\"3\",\"4\",\"2\"",
        ),
        document.replace(
            "\"live-frames\",\"3\",\"4\",\"1\"",
            "\"live-frames\",\"3\",\"4\",null",
        ),
        document.replace(
            "\"4\",\"1\",[\"live-frames\",\"3\",\"4\",\"1\"",
            "\"4\",\"0\",[\"live-frames\",\"3\",\"4\",\"0\"",
        ),
        document.replace("[[\"2\",null],[\"1\",null]]", "[[\"1\",null],[\"2\",null]]"),
        document.replace("[[\"2\",null],[\"1\",null]]", "[[\"2\",null]]"),
    ] {
        assert_ne!(invalid, document);
        assert!(
            matches!(
                decode(invalid.as_bytes(), &storage),
                Err(ResultWireError::Invalid)
            ),
            "{invalid}"
        );
        assert_eq!(storage.live(), live);
    }
}

#[test]
#[trace("FSL-FR-1059-AC-4")]
fn individually_valid_result_metadata_cannot_contradict_the_native_outcome() {
    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let cases = [
        br#"["filament.evaluation-result/v2","evaluation",[["completed",{"type":"boolean","value":true}],"fixture-expression",[],null,"0"]]"#.as_slice(),
            br#"["filament.evaluation-result/v2","evaluation",[["completed",{"type":"boolean","value":true}],null,[],[null,null,[],"0","0",null],"0"]]"#.as_slice(),
        br#"["filament.evaluation-result/v2","evaluation",[["family-refused","reference-unresolved"],null,[["fixture-expression",["ieee-negative-zero-sign",null]]],null,"0"]]"#.as_slice(),
        br#"["filament.evaluation-result/v2","evaluation",[["family-refused","reference-unresolved"],null,[],[null,null,[],"0","1",["live-frames","3","4","1",[],null]],"0"]]"#.as_slice(),
    ];
    for bytes in cases {
        assert!(matches!(
            decode(bytes, &storage),
            Err(ResultWireError::Invalid)
        ));
        assert_eq!(storage.live(), 0);
    }

    let preflight = br#"["filament.evaluation-result/v2","evaluation",[["family-refused","reference-unresolved"],null,[],null,"0"]]"#;
    let retained = decode(preflight, &storage).unwrap();
    assert!(retained.as_result().as_ref().unwrap().stop.is_none());
}
