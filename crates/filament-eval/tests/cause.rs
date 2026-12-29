// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `Value`-family runtime causes: one catalog code, prefix, field set and
//! rendering each (FR-403-AC-11).

use filament_eval::{
    PreconditionFailure, ProtocolReferenceUnsupported, ReferenceUnresolved, StateModelUndefined,
    StepReadNoProtocolPosition,
};
use filament_exact::{
    Bounds, Cancel, EffectiveId, ObjectId, ObjectReference, OriginalDeclarationKey, PathSegment,
    StorageBudget, StorageClass, UniverseId, ValueLimits,
};
use filament_semantic_value::catalog::{
    projection, CatalogCode, CatalogCoded, UndefinedCoded, UndefinedReason,
    STATE_MODEL_CATALOG_PREFIX,
};
use ix_trace_rs::trace;

fn projection_context() -> (Bounds, StorageBudget) {
    let limit = 4096;
    let bounds = Bounds::new(
        ValueLimits {
            integer_bits: limit,
            decimal_digits: limit,
            scale_expansion: limit,
            text_input_bytes: limit,
            text_scalars: limit,
            normalized_scalars: limit,
            unit_edges: limit,
            value_occurrences: limit,
        },
        Cancel::new(),
    );
    let storage = StorageBudget::new(StorageClass::Workspace, 1 << 20);
    (bounds, storage)
}

fn object_reference(bounds: &Bounds, storage: &StorageBudget) -> ObjectReference {
    let key = filament_exact::NodeKey::construct(
        "cause-test".into(),
        vec![PathSegment::Text("receiver".into())],
        0,
        bounds,
        storage,
    )
    .unwrap();
    let universe = UniverseId::construct(key, bounds, storage).unwrap();
    let declaration = OriginalDeclarationKey::construct(
        "cause-test".into(),
        "Receiver".into(),
        bounds,
        storage,
    )
    .unwrap();
    let effective = EffectiveId::construct(None, declaration, bounds, storage).unwrap();
    let object = ObjectId::construct("receiver-1".into(), bounds, storage).unwrap();
    ObjectReference::construct(universe, effective, object, bounds, storage).unwrap()
}

fn assert_catalog_projection(cause: &dyn CatalogCoded, bounds: &Bounds, storage: &StorageBudget) {
    let projected = projection::catalog_fields(cause, bounds, storage, &mut |_| {
        Ok::<_, filament_exact::Stop>(())
    })
    .unwrap()
    .unwrap()
    .unwrap();
    let projected = projected
        .iter()
        .map(|(name, value)| (name, value.to_owned()))
        .collect::<std::collections::BTreeMap<&'static str, String>>();
    assert_eq!(cause.catalog_fields(), Some(projected));
}

fn assert_undefined_projection(
    cause: &dyn UndefinedCoded,
    bounds: &Bounds,
    storage: &StorageBudget,
) {
    let projected = projection::undefined_record(cause, bounds, storage, &mut |_| {
        Ok::<_, filament_exact::Stop>(())
    })
    .unwrap()
    .unwrap();
    assert_eq!(projected.reason, cause.undefined_record().reason);
    let fields = projected
        .fields
        .iter()
        .map(|(name, value)| (name, value.to_owned()))
        .collect::<std::collections::BTreeMap<&'static str, String>>();
    assert_eq!(fields, cause.undefined_record().fields);
}

#[test]
fn state_model_undefined_carries_the_state_model_prefix_and_rendered_fields() {
    let absent = StateModelUndefined::AbsentKey {
        binding: "pop-1".to_owned(),
        key: filament_semantic_value::catalog::render_identity(&[0xFF, 0xFE]),
    };
    assert_eq!(absent.catalog_prefix(), Some("state-model"));
    assert_eq!(absent.catalog_prefix(), Some(STATE_MODEL_CATALOG_PREFIX));
    let record = absent.undefined_record();
    assert_eq!(record.reason, UndefinedReason::AbsentKey);
    assert_eq!(record.fields["binding"], "pop-1");
    assert_eq!(record.fields["key"], "identity bytes 0xfffe (not UTF-8)");
}

#[test]
fn incomplete_closure_and_only_not_one_fill_their_catalog_fields() {
    let closure = StateModelUndefined::IncompleteClosure {
        queried_type: "T".to_owned(),
        uncovered_subtypes: vec!["A".to_owned(), "B".to_owned()],
    }
    .undefined_record();
    assert_eq!(closure.fields["closure"], "subtype");
    assert_eq!(closure.fields["queried_type"], "T");
    assert_eq!(closure.fields["uncovered_subtypes"], "A, B");
    let only = StateModelUndefined::OnlyNotOne {
        population: "P".to_owned(),
        found: 2,
    }
    .undefined_record();
    assert_eq!(only.fields["found"], "2");
}

#[test]
fn unsupported_constructs_name_themselves() {
    let expected = CatalogCode::new("unknown_required_feature", "unsupported-feature");
    assert_eq!(ProtocolReferenceUnsupported.catalog_code(), expected);
    assert_eq!(
        ProtocolReferenceUnsupported.catalog_fields().unwrap()["construct"],
        "protocol"
    );
    assert_eq!(ReferenceUnresolved.catalog_code(), expected);
    assert_eq!(
        ReferenceUnresolved.catalog_fields().unwrap()["construct"],
        "dereference"
    );
}

#[test]
fn a_step_read_without_a_protocol_position_is_a_typed_refusal() {
    let code = StepReadNoProtocolPosition.catalog_code();
    assert_eq!(
        code,
        CatalogCode::new("unknown_required_feature", "unsupported-feature")
    );
    assert_eq!(
        StepReadNoProtocolPosition.catalog_fields().unwrap()["construct"],
        "step-read"
    );
}

#[test]
#[trace("FSL-FR-1059-AC-3")]
fn controlled_family_projections_match_every_legacy_producer_view() {
    let (bounds, storage) = projection_context();
    assert_catalog_projection(&ProtocolReferenceUnsupported, &bounds, &storage);
    assert_catalog_projection(&ReferenceUnresolved, &bounds, &storage);

    let receiver = object_reference(&bounds, &storage);
    let causes = [
        StateModelUndefined::PreconditionFalse(PreconditionFailure::new(
            "submit",
            "submit@base",
            receiver,
        )),
        StateModelUndefined::AbsentKey {
            binding: "customers".into(),
            key: "customer-7".into(),
        },
        StateModelUndefined::IncompleteClosure {
            queried_type: "Customer".into(),
            uncovered_subtypes: vec!["PreferredCustomer".into(), "Guest".into()],
        },
        StateModelUndefined::OnlyNotOne {
            population: "customers".into(),
            found: 2,
        },
    ];
    for cause in &causes {
        assert_undefined_projection(cause, &bounds, &storage);
    }
}
