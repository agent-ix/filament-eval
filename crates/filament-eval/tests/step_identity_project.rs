// SPDX-License-Identifier: AGPL-3.0-or-later
//! FSpec FR-828 `d.index` and `d.message` over a delivery identity: the
//! `StepIdentityProject` node decodes the delivery's canonical bytes and
//! refuses, typed and never by panic, a non-delivery operand or malformed
//! bytes. The expected bytes are written by this test through the canonical
//! writer, not through the code under test.

#[path = "support_family/environment.rs"]
mod env;
#[path = "support/term.rs"]
mod term;

use filament_canonical::{Encode, Error, Limits, Sink, Writer};
use filament_checked::node::StepIdentityMember;
use filament_checked::NodeKind;
use filament_exact::{
    from_admitted_slots, FieldValue, NodeKey, Outcome, PathSegment, Value, ValueType,
};
use ix_trace_rs::trace;
use term::{bounds, completed_int, evaluate, exec, expression, storage, Body, Package};

fn identity_type(kind: &str) -> ValueType {
    let path: Vec<PathSegment> = ["protocol", "step_identity_type", kind]
        .map(|segment| PathSegment::Text(segment.to_owned()))
        .into();
    ValueType::Composite(
        NodeKey::construct("fixture".into(), path, 0, &bounds(), &storage()).unwrap(),
    )
}

fn identity(kind: &str, bytes: Vec<u8>) -> (Value, ValueType) {
    let path: Vec<PathSegment> = ["protocol", "step_identity_type", kind]
        .map(|segment| PathSegment::Text(segment.to_owned()))
        .into();
    let key = NodeKey::construct("fixture".into(), path, 0, &bounds(), &storage()).unwrap();
    let Outcome::Completed(value) = from_admitted_slots(
        key,
        Box::new([FieldValue::Present(
            Value::bytes(&bytes, &bounds(), &storage()).unwrap(),
        )]),
        &bounds(),
        &storage(),
    ) else {
        panic!("a fixture identity is admitted");
    };
    (value, identity_type(kind))
}

struct Occurrence(u64);

impl Encode for Occurrence {
    fn encode_into<S: Sink + ?Sized>(&self, writer: &mut Writer<'_, S>) -> Result<(), Error> {
        writer.begin_object()?;
        writer.name("type")?;
        writer.string("message-occurrence")?;
        writer.name("instance")?;
        writer.string("0")?;
        writer.name("node")?;
        writer.string("Main/Tx")?;
        writer.name("path")?;
        writer.begin_object()?;
        writer.name("type")?;
        writer.string("thread-path")?;
        writer.name("instance")?;
        writer.string("0")?;
        writer.name("steps")?;
        writer.begin_array()?;
        writer.end_array()?;
        writer.end_object()?;
        writer.name("ordinal")?;
        writer.string(&self.0.to_string())?;
        writer.end_object()
    }
}

struct Delivery(u64, String);

impl Encode for Delivery {
    fn encode_into<S: Sink + ?Sized>(&self, writer: &mut Writer<'_, S>) -> Result<(), Error> {
        writer.begin_object()?;
        writer.name("type")?;
        writer.string("delivery-identity")?;
        writer.name("message")?;
        Occurrence(self.0).encode_into(writer)?;
        writer.name("index")?;
        writer.string(&self.1)?;
        writer.end_object()
    }
}

fn bytes_of(value: &impl Encode) -> Vec<u8> {
    filament_canonical::to_vec(value, Limits::new(1 << 16)).unwrap()
}

/// Project `member` from `operand`, typed `result`.
fn project(
    operand: (Value, ValueType),
    member: StepIdentityMember,
    result: ValueType,
) -> filament_eval::Evaluation {
    let mut body = Body::new();
    let operand = body.literal(operand.0, operand.1);
    body.add(NodeKind::StepIdentityProject { operand, member }, result);
    let result = evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
    );
    result.expect("evaluates")
}

fn refused_reason(evaluation: &filament_eval::Evaluation) -> String {
    use filament_eval::{FamilyOutcome, FamilyResult};
    let FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(cause)) = &evaluation.outcome else {
        panic!("not a refusal: {evaluation:?}");
    };
    assert_eq!(cause.catalog_code().code(), "ill_typed");
    cause.catalog_fields().unwrap()["reason"].clone()
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn the_index_of_a_valid_delivery_is_its_integer_index() {
    let delivery = identity("delivery", bytes_of(&Delivery(3, "7".into())));
    let evaluation = project(delivery, StepIdentityMember::Index, ValueType::Integer);
    assert_eq!(completed_int(&evaluation), Some(term::big(7)));
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn the_message_of_a_valid_delivery_is_the_message_identity_bytes() {
    let delivery = identity("delivery", bytes_of(&Delivery(3, "7".into())));
    let message_type = identity_type("message");
    let evaluation = project(delivery, StepIdentityMember::Message, message_type);
    let expected = identity("message", bytes_of(&Occurrence(3))).0;
    match &evaluation.outcome {
        filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(value)) => {
            let (Value::Composite(got), Value::Composite(want)) = (value, &expected) else {
                panic!("not composites: {value:?}");
            };
            assert_eq!(got.declaration(), want.declaration());
            let bytes = |slots: &[FieldValue]| match slots {
                [FieldValue::Present(Value::Bytes(bytes))] => bytes.as_slice().to_vec(),
                other => panic!("not one bytes slot: {other:?}"),
            };
            assert_eq!(bytes(got.slots()), bytes(want.slots()));
        }
        other => panic!("not completed: {other:?}"),
    }
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn malformed_delivery_bytes_are_refused_not_panicked() {
    let valid = bytes_of(&Delivery(0, "1".into()));
    let cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"not json".to_vec(),
        b"[]".to_vec(),
        valid[..valid.len() - 3].to_vec(),
        // A delivery whose index is not decimal digits.
        bytes_of(&Delivery(0, "+1".into())),
        bytes_of(&Delivery(0, "-1".into())),
        bytes_of(&Delivery(0, String::new())),
        bytes_of(&Delivery(0, "99999999999999999999999".into())),
        // Another identity kind's object under the delivery type.
        bytes_of(&Occurrence(0)),
    ];
    for bytes in cases {
        for (member, result) in [
            (StepIdentityMember::Index, ValueType::Integer),
            (StepIdentityMember::Message, identity_type("message")),
        ] {
            let evaluation = project(identity("delivery", bytes.clone()), member, result);
            assert_eq!(refused_reason(&evaluation), "malformed", "{bytes:?}");
        }
    }
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn a_non_delivery_operand_is_refused_not_panicked() {
    let message = identity("message", bytes_of(&Occurrence(0)));
    let evaluation = project(message, StepIdentityMember::Index, ValueType::Integer);
    assert_eq!(refused_reason(&evaluation), "not-delivery");
    let integer = (term::int(1), ValueType::Integer);
    let evaluation = project(integer, StepIdentityMember::Index, ValueType::Integer);
    assert_eq!(refused_reason(&evaluation), "not-delivery");
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn an_admitted_delivery_larger_than_64k_projects_both_members() {
    let node = "n".repeat(70_000);
    let delivery = String::from_utf8(bytes_of(&Delivery(3, "7".into())))
        .unwrap()
        .replace("Main/Tx", &node)
        .into_bytes();
    assert!(delivery.len() > 1 << 16);
    assert!(
        u64::try_from(delivery.len()).unwrap()
            <= filament_semantic_value::identity_limits::IdentityLimits::default().input_bytes
    );
    let evaluation = project(
        identity("delivery", delivery.clone()),
        StepIdentityMember::Index,
        ValueType::Integer,
    );
    assert_eq!(completed_int(&evaluation), Some(term::big(7)));
    let expected = String::from_utf8(bytes_of(&Occurrence(3)))
        .unwrap()
        .replace("Main/Tx", &node)
        .into_bytes();
    let b = bounds();
    let Outcome::Completed(projected) = filament_eval::project_step_identity(
        &identity("delivery", delivery).0,
        StepIdentityMember::Message,
        &identity_type("message"),
        &exec(&b),
    )
    .unwrap() else {
        panic!("the projection completes");
    };
    let Value::Composite(message) = projected else {
        panic!("not a message identity");
    };
    let [FieldValue::Present(Value::Bytes(bytes))] = message.slots() else {
        panic!("not a message identity's bytes slot");
    };
    assert_eq!(bytes.as_slice(), expected.as_slice());
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn both_members_refuse_incomplete_or_malformed_identity_components() {
    let valid = String::from_utf8(bytes_of(&Delivery(3, "7".into()))).unwrap();
    let cases = [
        r#"{"type":"delivery-identity","index":"7"}"#.to_owned(),
        r#"{"type":"delivery-identity","message":{"type":"message-occurrence"},"index":"7"}"#
            .to_owned(),
        valid.replace(r#""instance":"0","#, ""),
        valid.replace(r#""node":"Main/Tx","#, ""),
        valid.replace(r#""ordinal":"3","#, ""),
        valid.replace(
            r#""path":{"instance":"0","steps":[],"type":"thread-path"},"#,
            "",
        ),
        valid.replace(r#""node":"Main/Tx""#, r#""node":3"#),
        valid.replace(r#""instance":"0""#, r#""instance":"-1""#),
        valid.replace(r#""ordinal":"3""#, r#""ordinal":"03""#),
        valid.replace(r#""index":"7""#, r#""index":"07""#),
        valid.replace(r#""steps":[]"#, r#""steps":{}"#),
        valid.replace(r#""steps":[]"#, r#""steps":[{}]"#),
        valid.replace(r#""steps":[]"#, r#""steps":[{"node":"P","ordinal":"0"}]"#),
        valid.replace(
            r#""steps":[]"#,
            r#""steps":[{"template":"T","ordinal":"x"}]"#,
        ),
        valid.replace(r#""steps":[]"#, r#""steps":[{"template":3,"ordinal":"0"}]"#),
        valid.replace(r#""type":"thread-path""#, r#""type":"other""#),
        valid.replace(
            r#""type":"message-occurrence""#,
            r#""extra":"x","type":"message-occurrence""#,
        ),
        valid.replace(r#""path":{"instance":"0""#, r#""path":{"instance":"1""#),
    ];
    for bytes in cases {
        assert_ne!(bytes, valid, "mutant must alter a component");
        for (member, result) in [
            (StepIdentityMember::Index, ValueType::Integer),
            (StepIdentityMember::Message, identity_type("message")),
        ] {
            let evaluation = project(
                identity("delivery", bytes.as_bytes().to_vec()),
                member,
                result,
            );
            assert_eq!(refused_reason(&evaluation), "malformed", "{bytes}");
        }
    }
}

#[trace("FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn a_delivery_with_branch_and_compensation_path_components_projects() {
    let valid = String::from_utf8(bytes_of(&Delivery(0, "0".into()))).unwrap();
    for steps in [
        r#"[{"branch":"left","node":"Main/P","ordinal":"0"}]"#,
        r#"[{"ordinal":"0","template":"Recover"}]"#,
    ] {
        let bytes = valid.replace(r#""steps":[]"#, &format!(r#""steps":{steps}"#));
        let evaluation = project(
            identity("delivery", bytes.into_bytes()),
            StepIdentityMember::Index,
            ValueType::Integer,
        );
        assert_eq!(completed_int(&evaluation), Some(term::big(0)));
    }
}
