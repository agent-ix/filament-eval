// SPDX-License-Identifier: AGPL-3.0-or-later
//! The unsupported-entry and prepare-limit arms of `CallFailure` (FR-007).

use filament_eval::{
    CallFailure, EnvironmentRefusal, ExecutionBackendChoice, PrepareLimitReached, PrepareSetting,
    UnsupportedCause, UnsupportedEntry, UntranslatableConstruct, UntranslatableLocation,
};
use filament_exact::{
    Bounds, Cancel, CancelCause, DecimalType, Integer, NodeKey, PathSegment, PhysicalStop,
    RoundingMode, Stop, StorageBudget, StorageClass, ValueLimits, ValueType,
};
use filament_semantic_value::catalog::Category;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

fn location() -> ExpressionLocation {
    ExpressionLocation::at(ExpressionOwner::Expression, &[2, 0])
}

fn bounds() -> Bounds {
    bounds_with(Cancel::new())
}

fn bounds_with(cancel: Cancel) -> Bounds {
    let limit = u64::MAX / 2;
    Bounds::new(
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
        cancel,
    )
}

fn storage() -> StorageBudget {
    StorageBudget::new(StorageClass::Workspace, u64::MAX / 2)
}

fn node_key() -> NodeKey {
    NodeKey::construct(
        "pkg".into(),
        vec![PathSegment::Text(String::from("op"))],
        3,
        &bounds(),
        &storage(),
    )
    .expect("valid key")
}

fn decimal_type() -> DecimalType {
    DecimalType::from_bounds(
        Integer::from(0_i64),
        Integer::from(9_i64),
        0,
        2,
        RoundingMode::Exact,
        &bounds(),
        &storage(),
    )
    .expect("within limits")
    .expect("valid decimal type")
}

fn untranslatable(construct: UntranslatableConstruct) -> UnsupportedEntry {
    UnsupportedEntry {
        backend: ExecutionBackendChoice::Jit,
        cause: UnsupportedCause::Untranslatable {
            construct,
            location: UntranslatableLocation::Expression(location()),
        },
    }
}

#[trace("FR-007-AC-1", "FR-007-AC-2")]
#[test]
fn unsupported_entry_arms_are_public_catalogued_failures() {
    let expression = let_expression();
    let absent = not_supplied();

    let expression_payload = expression.payload();
    assert_eq!(expression_payload.backend, "jit");
    assert_eq!(expression_payload.construct, Some("expression-form"));
    assert_eq!(expression_payload.construct_name.as_deref(), Some("let"));
    assert_eq!(
        expression_payload.location,
        Some(&UntranslatableLocation::Expression(location()))
    );

    let absent_payload = absent.payload();
    assert_eq!(absent_payload.construct, None);
    assert_eq!(absent_payload.location, None);

    for make in [let_expression, not_supplied] {
        let failure = CallFailure::Unsupported(make());
        assert_eq!(failure.category(), Category::Unsupported);
        assert_eq!(make().catalog_code().code(), "unimplemented_capability");
        assert_eq!(CallFailure::from(make()), failure);
    }

    let decimal = untranslatable(UntranslatableConstruct::ValueType(Box::new(
        ValueType::Decimal(decimal_type()),
    )));
    assert_eq!(decimal.payload().construct, Some("value-type"));
    assert_eq!(decimal.payload().construct_name.as_deref(), Some("Decimal"));

    let operation = untranslatable(UntranslatableConstruct::Operation(node_key()));
    let key_name = format!("{:?}", node_key());
    assert_eq!(operation.payload().construct, Some("operation"));
    assert_eq!(
        operation.payload().construct_name.as_deref(),
        Some(key_name.as_str())
    );
}

fn let_expression() -> UnsupportedEntry {
    untranslatable(UntranslatableConstruct::ExpressionForm(String::from("let")))
}

fn not_supplied() -> UnsupportedEntry {
    UnsupportedEntry {
        backend: ExecutionBackendChoice::Jit,
        cause: UnsupportedCause::NotSupplied,
    }
}

/// Provenance: QSL-3128 (FR-294, FR-560).
#[trace("FR-007-AC-1", "FR-007-AC-2")]
#[test]
fn an_environment_refusal_is_a_named_unsupported_cause_without_expression_location() {
    let refused = || UnsupportedEntry {
        backend: ExecutionBackendChoice::Jit,
        cause: UnsupportedCause::EnvironmentRefused(EnvironmentRefusal::ExecutableMemoryRefused),
    };
    let entry = refused();

    assert_eq!(entry.catalog_code().code(), "unimplemented_capability");
    assert_eq!(entry.catalog_code().cause(), "environment-refused");
    assert_eq!(
        entry.cause,
        UnsupportedCause::EnvironmentRefused(EnvironmentRefusal::ExecutableMemoryRefused)
    );
    assert_eq!(
        CallFailure::from(refused()),
        CallFailure::Unsupported(refused())
    );
    assert_eq!(
        CallFailure::Unsupported(refused()).category(),
        Category::Unsupported
    );
    let payload = entry.payload();
    assert_eq!(payload.backend, "jit");
    assert_eq!(payload.construct, None);
    assert_eq!(payload.construct_name, None);
    assert_eq!(payload.location, None);
}

#[trace("FR-007-AC-1")]
#[test]
fn an_unsupported_entry_is_category_unsupported_with_the_unimplemented_capability_code() {
    for make in [let_expression, not_supplied] {
        let failure = CallFailure::Unsupported(make());
        assert_eq!(failure.category(), Category::Unsupported);
        assert_eq!(make().catalog_code().code(), "unimplemented_capability");
        assert_eq!(CallFailure::from(make()), failure);
    }
}

#[trace("FR-007-AC-2")]
#[test]
fn an_untranslatable_entry_carries_backend_construct_name_and_location() {
    let entry = untranslatable(UntranslatableConstruct::ExpressionForm(String::from("let")));
    assert_eq!(entry.catalog_code().cause(), "untranslatable-entry");
    let payload = entry.payload();
    assert_eq!(payload.backend, "jit");
    assert_eq!(payload.construct, Some("expression-form"));
    assert_eq!(payload.construct_name.as_deref(), Some("let"));
    assert_eq!(
        payload.location,
        Some(&UntranslatableLocation::Expression(location()))
    );
}

#[trace("FR-007-AC-2")]
#[test]
fn an_unlisted_union_parameter_member_carries_its_type_and_parameter_location() {
    let function = node_key();
    let slot = 1;
    let entry = UnsupportedEntry {
        backend: ExecutionBackendChoice::Jit,
        cause: UnsupportedCause::Untranslatable {
            // The backend reports the union member type it cannot represent.
            construct: UntranslatableConstruct::ValueType(Box::new(ValueType::Integer)),
            location: UntranslatableLocation::FunctionParameter {
                function: function.clone(),
                slot,
            },
        },
    };

    let payload = entry.payload();
    assert_eq!(payload.construct, Some("value-type"));
    assert_eq!(payload.construct_name.as_deref(), Some("Integer"));
    assert_eq!(
        payload.location,
        Some(&UntranslatableLocation::FunctionParameter { function, slot })
    );
}

/// Provenance: QSL-2379
#[trace("FR-007-AC-2")]
#[test]
fn a_value_type_and_an_operation_construct_name_their_kind() {
    let by_type = untranslatable(UntranslatableConstruct::ValueType(Box::new(
        ValueType::Decimal(decimal_type()),
    )));
    let payload = by_type.payload();
    assert_eq!(payload.construct, Some("value-type"));
    assert_eq!(payload.construct_name.as_deref(), Some("Decimal"));

    for (value_type, name) in [
        (ValueType::Bytes, "Bytes"),
        (ValueType::JsonObject, "JsonObject"),
        (ValueType::ClockReference, "ClockReference"),
    ] {
        let entry = untranslatable(UntranslatableConstruct::ValueType(Box::new(value_type)));
        assert_eq!(entry.payload().construct_name.as_deref(), Some(name));
    }

    let by_operation = untranslatable(UntranslatableConstruct::Operation(node_key()));
    let payload = by_operation.payload();
    assert_eq!(payload.construct, Some("operation"));
    assert_eq!(payload.construct_name, Some(format!("{:?}", node_key())));
}

#[trace("FR-007-AC-2")]
#[test]
fn a_backend_that_was_not_supplied_has_a_backend_and_no_construct_or_location() {
    let entry = not_supplied();
    assert_eq!(entry.catalog_code().code(), "unimplemented_capability");
    assert_eq!(entry.catalog_code().cause(), "backend-not-supplied");
    let payload = entry.payload();
    assert_eq!(payload.backend, "jit");
    assert_eq!(payload.construct, None);
    assert_eq!(payload.construct_name, None);
    assert_eq!(payload.location, None);
}

/// Trace: FR-007-AC-2.
#[test]
fn every_backend_has_its_lower_case_name() {
    assert_eq!(ExecutionBackendChoice::Interpreter.name(), "interpreter");
    assert_eq!(ExecutionBackendChoice::Aot.name(), "aot");
    assert_eq!(ExecutionBackendChoice::Jit.name(), "jit");
}

#[trace("FR-007-AC-3")]
#[test]
fn a_reached_prepare_limit_is_incomplete_with_the_stage_limit_exceeded_code() {
    let reached = PrepareLimitReached {
        setting: PrepareSetting::CodeBytes,
        bound: 1,
        actual: 2,
    };
    let failure = CallFailure::Limit(reached);
    assert_eq!(failure.category(), Category::Incomplete);
    assert_eq!(reached.code(), "stage_limit_exceeded");
    let CallFailure::Limit(preserved) = CallFailure::Limit(reached) else {
        panic!("limit failure preserves its arm");
    };
    assert_eq!(preserved.setting, PrepareSetting::CodeBytes);
    assert_eq!(preserved.bound, 1);
    assert_eq!(preserved.actual, 2);
    assert_eq!(CallFailure::from(reached), failure);
    assert_ne!(
        failure,
        CallFailure::Limit(PrepareLimitReached {
            setting: PrepareSetting::CompileWorkUnits,
            bound: 1,
            actual: 2,
        })
    );
}

#[trace("FR-007-AC-3")]
#[test]
fn prepare_settings_have_their_published_names() {
    assert_eq!(
        PrepareSetting::CompileWorkUnits.name(),
        "prepare.compile_work_units"
    );
    assert_eq!(PrepareSetting::CodeBytes.name(), "prepare.code_bytes");
}

/// Trace: FR-296-AC-4.
#[test]
fn the_default_backend_choice_is_the_interpreter() {
    assert_eq!(
        ExecutionBackendChoice::default(),
        ExecutionBackendChoice::Interpreter
    );
}

const NAME: usize = 4000;

fn long_owner() -> ExpressionLocation {
    ExpressionLocation::at(
        ExpressionOwner::StateClause {
            clause: "c".repeat(NAME),
            index: 0,
        },
        &[1],
    )
}

fn long_names() -> UnsupportedEntry {
    UnsupportedEntry {
        backend: ExecutionBackendChoice::Aot,
        cause: UnsupportedCause::Untranslatable {
            construct: UntranslatableConstruct::ExpressionForm("f".repeat(NAME)),
            location: UntranslatableLocation::Expression(long_owner()),
        },
    }
}

fn boolean_type() -> UnsupportedEntry {
    untranslatable(UntranslatableConstruct::ValueType(Box::new(
        ValueType::Boolean,
    )))
}

/// The smallest storage bound that admits a copy of `entry`. Every bound below
/// it is tried: each is a workspace limit that retains nothing.
fn admitting_bound(entry: &UnsupportedEntry) -> u64 {
    for bound in 0..1 << 16 {
        let storage = StorageBudget::new(StorageClass::Workspace, bound);
        let result = entry.checked_copy(&bounds(), &storage);
        let admitted = match &result {
            Ok(copy) => {
                assert_eq!(copy, entry);
                true
            }
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit { .. })) => false,
            Err(other) => panic!("expected a workspace limit, got {other:?}"),
        };
        drop(result);
        assert_eq!(storage.live(), 0, "bound {bound} retains no bytes");
        if admitted {
            return bound;
        }
    }
    panic!("no bound up to 64 KiB admitted the copy");
}

#[trace("FR-007-AC-4")]
#[test]
fn an_entry_copy_equals_its_source_for_every_cause_and_construct() {
    let entries = [
        not_supplied(),
        let_expression(),
        long_names(),
        boolean_type(),
        untranslatable(UntranslatableConstruct::ValueType(Box::new(
            ValueType::Decimal(decimal_type()),
        ))),
        untranslatable(UntranslatableConstruct::Operation(node_key())),
        UnsupportedEntry {
            backend: ExecutionBackendChoice::Jit,
            cause: UnsupportedCause::EnvironmentRefused(
                EnvironmentRefusal::ExecutableMemoryRefused,
            ),
        },
    ];
    for entry in entries {
        assert_eq!(
            entry.checked_copy(&bounds(), &storage()).expect("admitted"),
            entry
        );
    }
}

#[trace("FR-007-AC-4")]
#[test]
fn an_entry_copy_reserves_its_names_and_boxed_type_before_growing() {
    assert!(
        admitting_bound(&long_names()) >= 2 * NAME as u64,
        "the construct name and the location owner name are held together"
    );
    let owner_only = UnsupportedEntry {
        backend: ExecutionBackendChoice::Aot,
        cause: UnsupportedCause::Untranslatable {
            construct: UntranslatableConstruct::Operation(node_key()),
            location: UntranslatableLocation::Expression(long_owner()),
        },
    };
    assert!(admitting_bound(&owner_only) >= NAME as u64);
    assert!(admitting_bound(&boolean_type()) >= size_of::<ValueType>() as u64);
}

#[trace("FR-007-AC-4")]
#[test]
fn a_cancelled_entry_copy_is_the_observed_cause() {
    for cause in [CancelCause::Requested, CancelCause::Deadline] {
        let cancel = Cancel::new();
        cancel.cancel(cause);
        let cancelled = bounds_with(cancel);
        let storage = storage();
        assert_eq!(
            long_names().checked_copy(&cancelled, &storage).unwrap_err(),
            Stop::Cancelled { cause }
        );
        assert_eq!(storage.live(), 0);
    }
}
