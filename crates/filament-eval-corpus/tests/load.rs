// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-018 (TC-008): the case record and the loader.

mod support;

use filament_eval_corpus::{load, LoadCode, LoadRefusal, LoadScope};
use ix_trace_rs::trace;
use serde_json::{json, Value};
use support::{case, Bundle};

/// The canonical text of `case("fr402/count-3")`, written by hand: members in
/// UTF-16 order of their names, no spaces.
const COUNT_3_LINE: &str = concat!(
    r#"{"arguments":[{"integer":"3"}],"case_id":"fr402/count-3","dependencies":[],"#,
    r#""expected":null,"format":"filament.evaluator-case/v1","function":"count","#,
    r#""generated_bodies":[],"limits":{},"object_environment":null,"#,
    r#""package_id":{"identity":"p","sources":[{"authority":"fsl","identity":"u"}],"version":"1"},"#,
    r#""source":{"identity":{"authority":"fsl","identity":"u","revision":"0","#,
    r#""revision_namespace":"none"},"path":"u.fsl","text":"t"}}"#,
    "\n"
);

fn base() -> Value {
    serde_json::from_str(COUNT_3_LINE).expect("base line is JSON")
}

fn bytes(value: &Value) -> Vec<u8> {
    let mut text = serde_json::to_vec(value).expect("encode");
    text.push(b'\n');
    text
}

fn refusal_of(name: &str, bytes: &[u8]) -> LoadRefusal {
    let bundle = Bundle::with_bytes(name, bytes);
    load(bundle.path()).expect_err("the bundle is refused")
}

#[trace("TC-008", "FR-018-AC-2")]
#[test]
fn record_line_is_jcs_text_plus_newline_and_load_round_trips() {
    let record = case("fr402/count-3");
    assert_eq!(record.line().expect("line"), COUNT_3_LINE.as_bytes());

    let bundle = Bundle::with_bytes("roundtrip", COUNT_3_LINE.as_bytes());
    let loaded = load(bundle.path()).expect("the bundle loads");
    assert_eq!(loaded, vec![record]);
}

#[test]
fn integers_are_decimal_strings() {
    let mut value = base();
    value["limits"] = json!({"value_occurrences": "18446744073709551615"});
    let line = bytes(&value);
    let bundle = Bundle::with_bytes("decimal", &line);
    let loaded = load(bundle.path()).expect("loads");
    assert_eq!(loaded[0].line().expect("line"), line);
    let text = String::from_utf8(line).expect("utf-8");
    assert!(text.contains(r#""limits":{"value_occurrences":"18446744073709551615"}"#));
}

#[trace("TC-008", "FR-018-AC-3")]
#[test]
fn bundle_refusals_name_code_scope_line_and_pointer() {
    // Bundle refusals: no line, no member.
    let missing = Bundle::empty_dir("missing");
    let refused = load(missing.path()).expect_err("no cases.jsonl");
    assert_eq!(refused.code, LoadCode::MissingBundle);
    assert_eq!(refused.code.scope(), LoadScope::Bundle);
    assert_eq!(
        (refused.line, refused.case_id, refused.pointer),
        (None, None, None)
    );

    let refused = refusal_of("empty", b"");
    assert_eq!(refused.code, LoadCode::EmptyBundle);
    assert_eq!(refused.line, None);

    // Line refusals at line 1, with no pointer.
    let refused = refusal_of("newline", b"\n");
    assert_eq!(refused.code, LoadCode::MalformedLine);
    assert_eq!((refused.line, refused.pointer), (Some(1), None));
    let unterminated = &COUNT_3_LINE.as_bytes()[..COUNT_3_LINE.len() - 1];
    let refused = refusal_of("unterminated", unterminated);
    assert_eq!(refused.code, LoadCode::MalformedLine);
    assert_eq!(refused.line, Some(1));

    // Members reordered: same members, not JCS order.
    let reordered = br#"{"case_id":"fr402/count-3","arguments":[{"integer":"3"}]}"#;
    let mut line = reordered.to_vec();
    line.push(b'\n');
    let refused = refusal_of("reordered", &line);
    assert_eq!(refused.code, LoadCode::NoncanonicalLine);
    assert_eq!(refused.code.scope(), LoadScope::Line);
    assert_eq!(refused.case_id.as_deref(), Some("fr402/count-3"));
    assert_eq!(refused.pointer, None);

    // Member refusals: one mutation of the base record each.
    let member_cases: [(&str, &str, Value, LoadCode, &str); 11] = [
        (
            "format",
            "format",
            json!("filament.evaluator-case/v2"),
            LoadCode::UnknownFormat,
            "/format",
        ),
        ("note", "note", json!("x"), LoadCode::MemberSet, "/note"),
        (
            "envtrue",
            "object_environment",
            json!(true),
            LoadCode::MemberSet,
            "/object_environment",
        ),
        (
            "caseid",
            "case_id",
            json!("A"),
            LoadCode::InvalidCaseId,
            "/case_id",
        ),
        (
            "limitkey",
            "limits",
            json!({"depth": "1"}),
            LoadCode::InvalidLimit,
            "/limits/depth",
        ),
        (
            "limitneg",
            "limits",
            json!({"value_occurrences": "-1"}),
            LoadCode::InvalidLimit,
            "/limits/value_occurrences",
        ),
        (
            "envobj",
            "object_environment",
            json!({}),
            LoadCode::UnsupportedMember,
            "/object_environment",
        ),
        (
            "bodies",
            "generated_bodies",
            json!(["b", "a"]),
            LoadCode::DependencyOrder,
            "/generated_bodies",
        ),
        (
            "package",
            "package_id",
            json!({"name": "x"}),
            LoadCode::InvalidPackageId,
            "/package_id",
        ),
        (
            "expected",
            "expected",
            json!({}),
            LoadCode::MalformedExpected,
            "/expected",
        ),
        (
            "deps",
            "dependencies",
            json!([
                {"identity": "b", "source": base()["source"].clone()},
                {"identity": "a", "source": base()["source"].clone()},
            ]),
            LoadCode::DependencyOrder,
            "/dependencies",
        ),
    ];
    for (name, member, replacement, code, pointer) in member_cases {
        let mut value = base();
        value[member] = replacement;
        let refused = refusal_of(name, &bytes(&value));
        assert_eq!(refused.code, code, "{name}");
        assert_eq!(refused.code.scope(), LoadScope::Member, "{name}");
        assert_eq!(refused.line, Some(1), "{name}");
        assert_eq!(refused.pointer.as_deref(), Some(pointer), "{name}");
    }

    // A two-line bundle repeating the line refuses `case_order` at line 2.
    let twice = [COUNT_3_LINE, COUNT_3_LINE].concat();
    let refused = refusal_of("twice", twice.as_bytes());
    assert_eq!(refused.code, LoadCode::CaseOrder);
    assert_eq!(refused.line, Some(2));
    assert_eq!(refused.pointer.as_deref(), Some("/case_id"));
}
