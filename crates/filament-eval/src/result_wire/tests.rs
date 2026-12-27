// SPDX-License-Identifier: AGPL-3.0-or-later
//! Focused tests of the owning result codec and its checked adapter boundary.

use alloc::{boxed::Box, vec};

use filament_canonical::Limits;
use filament_exact::{Cancel, Outcome, StorageBudget, StorageClass, ValueLimits};
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::trace;

use crate::{BodyFailure, FamilyOutcome, FrameRecord, ReferenceUnresolved, StopRecord};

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
    ValueLoss,
    ExpressionLocation,
    Location,
    NodeKey,
    Stop,
    filament_exact::StopRecord,
    CheckedInvariantCause,
    InputRefusal,
    CallAdmissionFailure,
    EnvironmentFailure,
    SuppliedStop,
    UnsupportedHelperStop,
    UnsupportedEntry,
);

impl ResultLeaf<Value> for Owners {
    fn write<S: Sink + ?Sized>(&self, value: &Value, writer: &mut Writer<'_, S>) -> WireResult<()> {
        let Value::Boolean(value) = value else {
            return Err(ResultWireError::UnsupportedOwner);
        };
        Ok(writer.bool(*value)?)
    }

    fn read(&self, value: NodeRef<'_>, _: &mut ResultReadScope<'_>) -> WireResult<Value> {
        match value.node() {
            Node::Bool(value) => Ok(Value::Boolean(value)),
            _ => Err(ResultWireError::Invalid),
        }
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

fn decode(
    bytes: &[u8],
    metadata: &mut StorageLease,
) -> WireResult<Result<Evaluation, CallFailure>> {
    let document = filament_canonical::read(bytes, 4096).expect("PL-3 fixture document");
    let bounds = Bounds::new(limits(), Cancel::new());
    read_result(
        document.root(),
        &Owners,
        &mut ResultReadScope::new(&bounds, metadata),
    )
}

#[test]
#[trace("FSL-FR-1059-AC-3")]
fn completed_values_are_canonical_typed_nodes_and_exact_counts() {
    let mut evaluation = Evaluation::completed(Value::Boolean(true));
    evaluation.peak_live_occurrences = u64::MAX;
    let bytes = encode(&Ok(evaluation));
    assert_eq!(bytes, br#"["filament.evaluation-result/v1","evaluation",[["completed",true],null,[],null,"18446744073709551615"]]"#);
    let storage = StorageBudget::new(StorageClass::Retained, 512);
    let mut metadata = storage.reserve(0).unwrap();
    let value = decode(&bytes, &mut metadata).unwrap().unwrap();
    assert!(matches!(
        value.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(Value::Boolean(true)))
    ));
    assert_eq!(value.peak_live_occurrences, u64::MAX);
    assert_eq!(metadata.bytes(), 0);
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
    let mut metadata = storage.reserve(0).unwrap();
    let value = decode(&bytes, &mut metadata).unwrap().unwrap();
    assert!(matches!(
        value.outcome,
        FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(_))
    ));
    let stop = value.stop.unwrap();
    assert_eq!(stop.frames.len(), 1);
    assert_eq!(stop.depth, 1);
    assert_eq!(stop.steps, u64::MAX);
    assert_eq!(
        metadata.bytes(),
        filament_exact::length_amount(
            core::mem::size_of::<StopRecord>() + core::mem::size_of::<FrameRecord>()
        )
    );

    let malformed = core::str::from_utf8(&bytes)
        .unwrap()
        .replace("family-refused", "family-undefined");
    let before = metadata.bytes();
    assert!(matches!(
        decode(malformed.as_bytes(), &mut metadata),
        Err(ResultWireError::Invalid)
    ));
    assert_eq!(metadata.bytes(), before);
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
    let mut metadata = storage.reserve(13).unwrap();
    let failure = decode(&bytes, &mut metadata).unwrap().unwrap_err();
    assert!(
        matches!(failure, CallFailure::Body(cause) if matches!(*cause, BodyFailure::Capacity { requested: Needed::Unrepresentable }))
    );
    assert_eq!(metadata.bytes(), allocation + 13);
    let small = StorageBudget::new(StorageClass::Retained, allocation + 12);
    let mut metadata = small.reserve(13).unwrap();
    assert!(matches!(
        decode(&bytes, &mut metadata),
        Err(ResultWireError::Stopped(Stop::Physical(
            PhysicalStop::WorkspaceLimit { .. }
        )))
    ));
    assert_eq!(metadata.bytes(), 13);

    let storage = StorageBudget::new(StorageClass::Retained, 4096);
    let mut metadata = storage.reserve(13).unwrap();
    let fault =
        InternalFault::new("fixture", "call-site").with_named(vec![("node", "value".into())]);
    let fault = encode(&Err(CallFailure::Fault(fault)));
    let decoded = decode(&fault, &mut metadata).unwrap().unwrap_err();
    assert!(matches!(decoded, CallFailure::Fault(error) if error.named()[0].0 == "node"));
    let invalid = br#"["filament.evaluation-result/v1","call-failure",["fault",["fixture","call-site",null,[["node","value"],["foreign-key","discard"]]]]]"#;
    let before = metadata.bytes();
    assert!(matches!(
        decode(invalid, &mut metadata),
        Err(ResultWireError::Invalid)
    ));
    assert_eq!(metadata.bytes(), before);
}
