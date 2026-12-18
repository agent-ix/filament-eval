// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fixtures for the S5 environment-node tests: a two-package closure for
//! imported calls, and readers for family-owned results.
//!
//! Route evidence comes from the caller-owned Cursor snapshot.
#![allow(dead_code)] // Each integration test uses a different part of this module.

use filament_checked::NodeKind;
use filament_checked::construct;
use filament_checked::model::function::FormedUnits;
use filament_checked::node::Arithmetic;
use filament_eval::interp::env::ClosureEnvironment;
use filament_eval::interp::{FunctionClosure, FunctionContinuationVerifier};
use filament_eval::{
    CallFailure, CheckedClosure, CheckedOriginMaps, Evaluation, FamilyOutcome, FamilyResult,
    Registry, SessionLimits,
    accounting::{checked_event, route_event},
};
use filament_exact::accounting_v2::EventKind;
use filament_exact::{NodeKey, Value, ValueType};
use filament_semantic_value::catalog::CatalogCode;

use super::term::{AccountingEvidence, Body, Package, environment, fixture, function, key};

/// The root package's function `top(n: Integer) = callee(n + 1)`, where `callee`
/// is `imported` in the dependency package.
pub fn top_function() -> filament_checked::model::function::CheckedFunction {
    let mut body = Body::new();
    let n = body.local(0, ValueType::Integer);
    let one = body.int(1);
    let argument = body.arithmetic(Arithmetic::Add, n, one);
    body.add(
        NodeKind::ImportedCall {
            callee: callee_key(),
            function: 0,
            arguments: vec![argument],
        },
        ValueType::Integer,
    );
    function(
        key(1),
        "top",
        vec![ValueType::Integer],
        ValueType::Integer,
        body.finish(),
    )
}

/// The identity of the dependency's function.
pub fn callee_key() -> NodeKey {
    key(2)
}

/// The dependency function `callee(x: Integer) = x + 10`.
///
/// `callable_by_name` says whether a caller could apply it by name; an
/// imported call reaches it by identity either way.
pub fn callee_function(
    callable_by_name: bool,
) -> filament_checked::model::function::CheckedFunction {
    let mut body = Body::new();
    let x = body.local(0, ValueType::Integer);
    let ten = body.int(10);
    body.arithmetic(Arithmetic::Add, x, ten);
    let body = body.finish();
    let slots = body.frame_slots(1);
    construct::checked_function(
        callee_key(),
        "callee".into(),
        vec![("x".into(), ValueType::Integer)],
        ValueType::Integer,
        body,
        slots,
        FormedUnits::default(),
        callable_by_name,
        true,
    )
}

/// Apply `top` in the root package, whose dependency package holds `callee`.
pub fn call_across_packages(
    callee_by_name: bool,
    argument: Value,
    work_units: u64,
) -> (Result<Evaluation, CallFailure>, AccountingEvidence) {
    let root = Package::new(vec![top_function()]);
    let dependency = Package::new(vec![callee_function(callee_by_name)]);
    let mut registry: Registry<FunctionClosure<'_, ClosureEnvironment>> = Registry::qualified(
        FunctionClosure::new(vec![root.unit(), dependency.unit()]),
        FunctionContinuationVerifier,
    );
    let environment = environment();
    let root_graph = root.graph();
    let dependency_graph = dependency.graph();
    let units = [&root_graph, &dependency_graph];
    let origins = CheckedOriginMaps {
        units: &units,
        expression: None,
    };
    let first = registry
        .closure()
        .root_call_site(&key(1), &origins)
        .map_or_else(
            || route_event(EventKind::FunctionCall, 1, 0),
            |origin| checked_event(EventKind::FunctionCall, origin.root, 0),
        );
    let mut account = fixture::account(work_units, first);
    let mut cursor = account.cursor();
    let result = registry
        .begin_call(
            key(1),
            vec![argument],
            SessionLimits::default(),
            &environment,
            &origins,
            &mut cursor,
        )
        .and_then(filament_eval::Session::run);
    (result, AccountingEvidence::at(&cursor))
}

/// The catalog code and cause of a family-owned refusal, with its location.
pub fn refusal(evaluation: &Evaluation) -> Option<(CatalogCode, Option<String>)> {
    let FamilyOutcome::FamilyEvaluated(FamilyResult::Refused(cause)) = &evaluation.outcome else {
        return None;
    };
    let construct = cause
        .catalog_fields()
        .and_then(|fields| fields.get("construct").cloned());
    Some((cause.catalog_code(), construct))
}
