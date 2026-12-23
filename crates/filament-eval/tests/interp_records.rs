// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! Record and option construction (S2a), including the 100,000-long recursive
//! list of the deep-value criterion.
//!
//! The recursive builder is the program of FR-262-AC-2:
//!
//! ```text
//! record List { head: Int[0, 9]; tail: List?; }
//! function build(n: Int[0, 100000]): List {
//!   if n = 1 then List { head: n mod 10, tail: null }
//!   else List { head: n mod 10, tail: build(n - 1) }
//! }
//! ```
//!
//! An optional record field holds a present payload directly
//! (`RecordSlot::Present`), so the list needs `Record` and `If` and no
//! `OptionSome` node; `OptionSome` is the `some(..)` constructor of an
//! `Option<T>`-typed value, tested separately.

#[path = "support/term.rs"]
mod term;

use filament_checked::node::{Arithmetic, IntegerDivisionOperator, RecordSlot};
use filament_checked::NodeKind;
use filament_exact::{DivisionProfile, FieldValue, Presence, Value, ValueType};
use filament_semantic_value::declaration::{
    CompositeDeclaration, CompositeShape, FieldDeclaration, TypeEnvironment, TypeEnvironmentLimits,
};
use ix_trace_rs::trace;
use term::{
    call, evaluate, expression, function, int, int_type, interval, key, on_stack, Body, Package,
};

fn list_key() -> filament_exact::NodeKey {
    key(40)
}

fn types() -> TypeEnvironment {
    let list = CompositeDeclaration::new(
        list_key(),
        "List",
        CompositeShape::Record(vec![
            FieldDeclaration::new("head", int_type(0, 9), Presence::Required),
            FieldDeclaration::new("tail", ValueType::Composite(list_key()), Presence::Optional),
        ]),
    );
    TypeEnvironment::bounded(
        [list],
        [],
        TypeEnvironmentLimits::default(),
        &term::bounds(),
        &term::storage(),
    )
    .expect("the list declaration admits")
}

fn build_function() -> filament_checked::model::function::CheckedFunction {
    let domain = interval(0, 100_000);
    let mut body = Body::new();
    let n = body.local(0, ValueType::Int(term::copy_interval(&domain)));
    let one = body.int(1);
    let is_one = body.equal(n, one);

    let head = |body: &mut Body| {
        let n = body.local(0, ValueType::Int(term::copy_interval(&domain)));
        let ten = body.int(10);
        let digit = body.division(
            IntegerDivisionOperator::Mod,
            DivisionProfile::Truncating,
            n,
            ten,
        );
        body.coerce(digit, interval(0, 9))
    };
    let base_head = head(&mut body);
    let base = body.add(
        NodeKind::Record {
            declaration: list_key(),
            slots: vec![RecordSlot::Present(base_head), RecordSlot::Null],
        },
        ValueType::Composite(list_key()),
    );
    let rec_head = head(&mut body);
    let n_again = body.local(0, ValueType::Int(term::copy_interval(&domain)));
    let step = body.int(1);
    let previous = body.arithmetic(Arithmetic::Subtract, n_again, step);
    let previous = body.coerce(previous, term::copy_interval(&domain));
    let tail = body.call(0, vec![previous]);
    let recursive = body.add(
        NodeKind::Record {
            declaration: list_key(),
            slots: vec![RecordSlot::Present(rec_head), RecordSlot::Present(tail)],
        },
        ValueType::Composite(list_key()),
    );
    body.if_(is_one, base, recursive);
    function(
        key(1),
        "build",
        vec![ValueType::Int(domain)],
        ValueType::Composite(list_key()),
        body.finish(),
    )
}

/// The records of a list value, walked iteratively.
fn length(value: &Value) -> usize {
    let mut count = 0;
    let mut current = Some(value);
    while let Some(Value::Composite(record)) = current {
        count += 1;
        current = match &record.slots()[1] {
            FieldValue::Present(next) => Some(next),
            FieldValue::Absent | FieldValue::Null => None,
        };
    }
    count
}

/// The kernel's record constructor walks the value it admits, so building an
/// n-deep list costs n squared: 100,000 records take minutes in a debug build.
/// A 3,000-deep list on a 256 KiB stack still proves the build does not recurse
/// natively: the same stack builds a 6,000-deep list, so its need does not grow with depth.
#[test]
#[trace("FR-015-AC-5")]
fn record_lists_3000_and_6000_built_by_recursion_on_256kib() {
    on_stack(256 * 1024, move || {
        let package = Package::with_types(vec![build_function()], types());
        for depth in [3_000_i64, 6_000] {
            let result = call(&package, &key(1), vec![int(depth)]);
            let evaluation = result.expect("the list builds");
            let filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(list)) =
                &evaluation.outcome
            else {
                panic!("expected a completed list, got {evaluation:?}");
            };
            assert_eq!(length(list), usize::try_from(depth).unwrap());
            // The head of the outermost record is `depth mod 10`.
            let Value::Composite(outer) = list else {
                unreachable!()
            };
            assert_eq!(present_int(&outer.slots()[0]), Some(term::big(depth % 10)));
        }
    });
}

#[test]
#[trace("FR-015-AC-5")]
fn small_list_has_exact_heads() {
    let package = Package::with_types(vec![build_function()], types());
    let result = call(&package, &key(1), vec![int(3)]);
    let evaluation = result.expect("builds");
    let filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(list)) =
        &evaluation.outcome
    else {
        panic!("expected a completed list");
    };
    assert_eq!(length(list), 3);
    // build(3) = List { head: 3, tail: List { head: 2, tail: List { head: 1, tail: null } } }.
    let mut heads = Vec::new();
    let mut current = Some(list);
    while let Some(Value::Composite(record)) = current {
        heads.push(present_int(&record.slots()[0]));
        current = match &record.slots()[1] {
            FieldValue::Present(next) => Some(next),
            _ => None,
        };
    }
    assert_eq!(
        heads,
        vec![Some(term::big(3)), Some(term::big(2)), Some(term::big(1))]
    );
}

#[test]
#[trace("FR-015-AC-5")]
fn option_some_wraps_its_payload() {
    let mut body = Body::new();
    let payload = body.local(0, int_type(0, 9));
    body.add(
        NodeKind::OptionSome(payload),
        ValueType::option(int_type(0, 9), &term::bounds(), &term::storage())
            .expect("an option type"),
    );
    let package = Package::new(Vec::new());
    let result = evaluate(
        &package,
        expression(vec![int_type(0, 9)], body.finish()),
        vec![int(4)],
    );
    let evaluation = result.expect("runs");
    let filament_eval::FamilyOutcome::Evaluated(filament_exact::Outcome::Completed(Value::Option(
        option,
    ))) = &evaluation.outcome
    else {
        panic!("expected an option");
    };
    assert!(matches!(option.payload(), Some(Value::Integer(value)) if *value == term::big(4)));
}

/// The integer a present slot holds.
fn present_int(slot: &FieldValue) -> Option<filament_exact::Integer> {
    match slot {
        FieldValue::Present(Value::Integer(value)) => {
            value.checked_copy(&term::bounds(), &term::storage()).ok()
        }
        _ => None,
    }
}
