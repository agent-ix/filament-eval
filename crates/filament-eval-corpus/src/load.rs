// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bundle loader (FSL FR-402 "Load refusals").

use core::fmt;
use std::collections::BTreeMap;
use std::path::Path;

use filament_exact::LimitKind;
use serde_json::{Map, Value};

use crate::compared::ComparedRecord;
use crate::encode::{is_canonical_u64, jcs, token};
use crate::record::{
    CaseMembers, CaseRecord, Dependency, PackageId, Source, SourceLabels, SourceRef, FORMAT,
};

/// The thirteen load refusal codes, in FR-402's order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadCode {
    /// The directory or its `cases.jsonl` is absent or unreadable.
    MissingBundle,
    /// `cases.jsonl` has zero bytes.
    EmptyBundle,
    /// A line is unterminated, empty, not UTF-8 or not one JSON object.
    MalformedLine,
    /// A line differs from the JCS text of what it decodes to.
    NoncanonicalLine,
    /// `format` is absent or not the case format.
    UnknownFormat,
    /// A member is missing, unknown or of the wrong JSON type.
    MemberSet,
    /// `case_id` is empty, too long or holds a byte outside its set.
    InvalidCaseId,
    /// `case_id` is not strictly greater than the previous line's.
    CaseOrder,
    /// A `limits` key or value is invalid.
    InvalidLimit,
    /// `object_environment` is an object.
    UnsupportedMember,
    /// `dependencies` or `generated_bodies` is not strictly ascending.
    DependencyOrder,
    /// `package_id` is not of the stated shape.
    InvalidPackageId,
    /// `expected` is neither `null` nor a compared record.
    MalformedExpected,
}

impl LoadCode {
    /// The code's wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingBundle => "missing_bundle",
            Self::EmptyBundle => "empty_bundle",
            Self::MalformedLine => "malformed_line",
            Self::NoncanonicalLine => "noncanonical_line",
            Self::UnknownFormat => "unknown_format",
            Self::MemberSet => "member_set",
            Self::InvalidCaseId => "invalid_case_id",
            Self::CaseOrder => "case_order",
            Self::InvalidLimit => "invalid_limit",
            Self::UnsupportedMember => "unsupported_member",
            Self::DependencyOrder => "dependency_order",
            Self::InvalidPackageId => "invalid_package_id",
            Self::MalformedExpected => "malformed_expected",
        }
    }

    /// What the refusal names.
    #[must_use]
    pub const fn scope(self) -> LoadScope {
        match self {
            Self::MissingBundle | Self::EmptyBundle => LoadScope::Bundle,
            Self::MalformedLine | Self::NoncanonicalLine => LoadScope::Line,
            Self::UnknownFormat
            | Self::MemberSet
            | Self::InvalidCaseId
            | Self::CaseOrder
            | Self::InvalidLimit
            | Self::UnsupportedMember
            | Self::DependencyOrder
            | Self::InvalidPackageId
            | Self::MalformedExpected => LoadScope::Member,
        }
    }
}

/// What a load refusal names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadScope {
    /// The bundle as a whole: no line, no member.
    Bundle,
    /// A line: its number, and its `case_id` when that decoded.
    Line,
    /// A member of a line: also the member's JSON pointer.
    Member,
}

/// The one refusal of a whole bundle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadRefusal {
    /// The refusal code.
    pub code: LoadCode,
    /// The 1-based line number, for a line or member refusal.
    pub line: Option<usize>,
    /// The line's `case_id`, when it decoded.
    pub case_id: Option<String>,
    /// The member's JSON pointer, for a member refusal.
    pub pointer: Option<String>,
}

impl fmt::Display for LoadRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code.as_str())?;
        if let Some(line) = self.line {
            write!(f, " at line {line}")?;
        }
        if let Some(pointer) = &self.pointer {
            write!(f, " member {pointer}")?;
        }
        Ok(())
    }
}

impl std::error::Error for LoadRefusal {}

const CASE_ID_LIMIT: usize = 128;

struct Member {
    code: LoadCode,
    pointer: String,
}

fn member(code: LoadCode, pointer: impl Into<String>) -> Member {
    Member {
        code,
        pointer: pointer.into(),
    }
}

fn bundle_refusal(code: LoadCode) -> LoadRefusal {
    LoadRefusal {
        code,
        line: None,
        case_id: None,
        pointer: None,
    }
}

fn line_refusal(code: LoadCode, line: usize, case_id: Option<&str>) -> LoadRefusal {
    LoadRefusal {
        code,
        line: Some(line),
        case_id: case_id.map(str::to_owned),
        pointer: None,
    }
}

fn str_of<'a>(map: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    map.get(name).and_then(Value::as_str)
}

fn owned(map: &Map<String, Value>, name: &str) -> String {
    str_of(map, name).unwrap_or_default().to_owned()
}

/// Check that `value` is an object with exactly `names`, each a string, and
/// report the first problem under `at`.
fn string_object(value: &Value, names: &[&str], at: &str) -> Result<(), Member> {
    let Value::Object(map) = value else {
        return Err(member(LoadCode::MemberSet, at));
    };
    if let Some(extra) = map.keys().find(|key| !names.contains(&key.as_str())) {
        return Err(member(
            LoadCode::MemberSet,
            format!("{at}/{}", token(extra)),
        ));
    }
    for name in names {
        if !matches!(map.get(*name), Some(Value::String(_))) {
            return Err(member(LoadCode::MemberSet, format!("{at}/{name}")));
        }
    }
    Ok(())
}

fn check_source(value: &Value, at: &str) -> Result<(), Member> {
    let Value::Object(map) = value else {
        return Err(member(LoadCode::MemberSet, at));
    };
    if let Some(extra) = map
        .keys()
        .find(|key| !["identity", "path", "text"].contains(&key.as_str()))
    {
        return Err(member(
            LoadCode::MemberSet,
            format!("{at}/{}", token(extra)),
        ));
    }
    for name in ["path", "text"] {
        if !matches!(map.get(name), Some(Value::String(_))) {
            return Err(member(LoadCode::MemberSet, format!("{at}/{name}")));
        }
    }
    match map.get("identity") {
        Some(identity) => string_object(
            identity,
            &["authority", "identity", "revision_namespace", "revision"],
            &format!("{at}/identity"),
        ),
        None => Err(member(LoadCode::MemberSet, format!("{at}/identity"))),
    }
}

const MEMBERS: [&str; 11] = [
    "format",
    "case_id",
    "source",
    "dependencies",
    "package_id",
    "function",
    "arguments",
    "object_environment",
    "limits",
    "generated_bodies",
    "expected",
];

/// Check 6: the member set and each member's JSON type.
fn check_member_set(map: &Map<String, Value>) -> Result<(), Member> {
    if let Some(extra) = map.keys().find(|key| !MEMBERS.contains(&key.as_str())) {
        return Err(member(LoadCode::MemberSet, format!("/{}", token(extra))));
    }
    if let Some(missing) = MEMBERS.iter().find(|name| !map.contains_key(**name)) {
        return Err(member(LoadCode::MemberSet, format!("/{missing}")));
    }
    let typed = |name: &str, ok: bool| -> Result<(), Member> {
        if ok {
            Ok(())
        } else {
            Err(member(LoadCode::MemberSet, format!("/{name}")))
        }
    };
    typed("case_id", map["case_id"].is_string())?;
    check_source(&map["source"], "/source")?;
    let Value::Array(dependencies) = &map["dependencies"] else {
        return typed("dependencies", false);
    };
    for (index, entry) in dependencies.iter().enumerate() {
        let at = format!("/dependencies/{index}");
        let Value::Object(fields) = entry else {
            return Err(member(LoadCode::MemberSet, at));
        };
        if let Some(extra) = fields
            .keys()
            .find(|key| !["identity", "source"].contains(&key.as_str()))
        {
            return Err(member(
                LoadCode::MemberSet,
                format!("{at}/{}", token(extra)),
            ));
        }
        if !matches!(fields.get("identity"), Some(Value::String(_))) {
            return Err(member(LoadCode::MemberSet, format!("{at}/identity")));
        }
        match fields.get("source") {
            Some(source) => check_source(source, &format!("{at}/source"))?,
            None => return Err(member(LoadCode::MemberSet, format!("{at}/source"))),
        }
    }
    typed("package_id", map["package_id"].is_object())?;
    typed("function", map["function"].is_string())?;
    typed("arguments", map["arguments"].is_array())?;
    typed(
        "object_environment",
        map["object_environment"].is_null() || map["object_environment"].is_object(),
    )?;
    typed("limits", map["limits"].is_object())?;
    let Value::Array(bodies) = &map["generated_bodies"] else {
        return typed("generated_bodies", false);
    };
    match bodies.iter().position(|body| !body.is_string()) {
        Some(index) => Err(member(
            LoadCode::MemberSet,
            format!("/generated_bodies/{index}"),
        )),
        None => Ok(()),
    }
}

fn valid_case_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= CASE_ID_LIMIT
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'/'))
}

fn strictly_ascending<'a>(items: impl Iterator<Item = &'a str>) -> bool {
    let mut previous: Option<&str> = None;
    for item in items {
        if previous.is_some_and(|before| before.as_bytes() >= item.as_bytes()) {
            return false;
        }
        previous = Some(item);
    }
    true
}

fn check_limits(limits: &Map<String, Value>) -> Result<(), Member> {
    for (name, amount) in limits {
        let known = LimitKind::from_code(name).is_some();
        let canonical = matches!(amount, Value::String(text) if is_canonical_u64(text));
        if !known || !canonical {
            return Err(member(
                LoadCode::InvalidLimit,
                format!("/limits/{}", token(name)),
            ));
        }
    }
    Ok(())
}

fn check_package_id(value: &Value) -> bool {
    let Value::Object(map) = value else {
        return false;
    };
    if map.len() != 3
        || !["identity", "version"]
            .iter()
            .all(|n| matches!(map.get(*n), Some(Value::String(_))))
    {
        return false;
    }
    let Some(Value::Array(sources)) = map.get("sources") else {
        return false;
    };
    let mut labels = Vec::new();
    for source in sources {
        let Value::Object(fields) = source else {
            return false;
        };
        let (Some(authority), Some(identity)) =
            (str_of(fields, "authority"), str_of(fields, "identity"))
        else {
            return false;
        };
        if fields.len() != 2 {
            return false;
        }
        labels.push((authority, identity));
    }
    labels.windows(2).all(|pair| {
        (pair[0].0.as_bytes(), pair[0].1.as_bytes()) < (pair[1].0.as_bytes(), pair[1].1.as_bytes())
    })
}

fn labels(map: &Map<String, Value>) -> SourceLabels {
    SourceLabels {
        authority: owned(map, "authority"),
        identity: owned(map, "identity"),
        revision_namespace: owned(map, "revision_namespace"),
        revision: owned(map, "revision"),
    }
}

fn source_of(value: &Value) -> Source {
    let empty = Map::new();
    let map = value.as_object().unwrap_or(&empty);
    Source {
        identity: labels(
            map.get("identity")
                .and_then(Value::as_object)
                .unwrap_or(&empty),
        ),
        path: owned(map, "path"),
        text: owned(map, "text"),
    }
}

fn members_of(map: &Map<String, Value>) -> CaseMembers {
    let empty = Map::new();
    let array = |name: &str| {
        map.get(name)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let package = map
        .get("package_id")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    CaseMembers {
        case_id: owned(map, "case_id"),
        source: source_of(&map["source"]),
        dependencies: array("dependencies")
            .iter()
            .map(|entry| {
                let fields = entry.as_object().unwrap_or(&empty);
                Dependency {
                    identity: owned(fields, "identity"),
                    source: source_of(fields.get("source").unwrap_or(&Value::Null)),
                }
            })
            .collect(),
        package_id: PackageId {
            identity: owned(package, "identity"),
            version: owned(package, "version"),
            sources: package
                .get("sources")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|entry| {
                    let fields = entry.as_object().unwrap_or(&empty);
                    SourceRef {
                        authority: owned(fields, "authority"),
                        identity: owned(fields, "identity"),
                    }
                })
                .collect(),
        },
        function: owned(map, "function"),
        arguments: array("arguments"),
        object_environment: map
            .get("object_environment")
            .and_then(Value::as_object)
            .cloned(),
        limits: map
            .get("limits")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(name, amount)| {
                Some((LimitKind::from_code(name)?, amount.as_str()?.parse().ok()?))
            })
            .collect::<BTreeMap<_, _>>(),
        generated_bodies: array("generated_bodies")
            .iter()
            .filter_map(|body| body.as_str().map(str::to_owned))
            .collect(),
        expected: map
            .get("expected")
            .filter(|expected| !expected.is_null())
            .and_then(|expected| ComparedRecord::from_value(expected.clone())),
    }
}

/// Checks 5 to 13 of one decoded line.
fn check_line(map: &Map<String, Value>, previous: Option<&str>) -> Result<CaseRecord, Member> {
    if str_of(map, "format") != Some(FORMAT) {
        return Err(member(LoadCode::UnknownFormat, "/format"));
    }
    check_member_set(map)?;
    let case_id = str_of(map, "case_id").unwrap_or_default();
    if !valid_case_id(case_id) {
        return Err(member(LoadCode::InvalidCaseId, "/case_id"));
    }
    if previous.is_some_and(|before| before.as_bytes() >= case_id.as_bytes()) {
        return Err(member(LoadCode::CaseOrder, "/case_id"));
    }
    if let Some(Value::Object(limits)) = map.get("limits") {
        check_limits(limits)?;
    }
    if map["object_environment"].is_object() {
        return Err(member(LoadCode::UnsupportedMember, "/object_environment"));
    }
    let dependency_ids = map["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| str_of(entry.as_object()?, "identity"));
    if !strictly_ascending(dependency_ids) {
        return Err(member(LoadCode::DependencyOrder, "/dependencies"));
    }
    let bodies = map["generated_bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    if !strictly_ascending(bodies) {
        return Err(member(LoadCode::DependencyOrder, "/generated_bodies"));
    }
    if !check_package_id(&map["package_id"]) {
        return Err(member(LoadCode::InvalidPackageId, "/package_id"));
    }
    if !map["expected"].is_null() && ComparedRecord::from_value(map["expected"].clone()).is_none() {
        return Err(member(LoadCode::MalformedExpected, "/expected"));
    }
    Ok(CaseRecord::new(members_of(map)))
}

/// Load a bundle: every case record of `dir/cases.jsonl`, or one refusal for
/// the whole bundle.
///
/// # Errors
///
/// The first [`LoadRefusal`], bundle checks first, then each line in file
/// order with its checks in FR-402's order.
pub fn load(dir: &Path) -> Result<Vec<CaseRecord>, LoadRefusal> {
    let bytes = std::fs::read(dir.join("cases.jsonl"))
        .map_err(|_| bundle_refusal(LoadCode::MissingBundle))?;
    if bytes.is_empty() {
        return Err(bundle_refusal(LoadCode::EmptyBundle));
    }
    let terminated = bytes.ends_with(b"\n");
    let body = if terminated {
        &bytes[..bytes.len() - 1]
    } else {
        &bytes[..]
    };
    let lines: Vec<&[u8]> = body.split(|byte| *byte == b'\n').collect();
    let mut records: Vec<CaseRecord> = Vec::with_capacity(lines.len());
    for (index, raw) in lines.iter().enumerate() {
        let number = index + 1;
        let last_unterminated = !terminated && number == lines.len();
        let parsed = std::str::from_utf8(raw)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let (false, Some(Value::Object(map))) = (last_unterminated, parsed) else {
            return Err(line_refusal(LoadCode::MalformedLine, number, None));
        };
        let case_id = str_of(&map, "case_id").map(str::to_owned);
        let canonical = jcs(&Value::Object(map.clone()))
            .map_err(|_| line_refusal(LoadCode::NoncanonicalLine, number, case_id.as_deref()))?;
        if canonical.as_slice() != *raw {
            return Err(line_refusal(
                LoadCode::NoncanonicalLine,
                number,
                case_id.as_deref(),
            ));
        }
        let previous = records.last().map(CaseRecord::case_id);
        match check_line(&map, previous) {
            Ok(record) => records.push(record),
            Err(refused) => {
                return Err(LoadRefusal {
                    code: refused.code,
                    line: Some(number),
                    case_id,
                    pointer: Some(refused.pointer),
                })
            }
        }
    }
    Ok(records)
}
