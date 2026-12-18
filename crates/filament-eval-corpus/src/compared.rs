// SPDX-License-Identifier: AGPL-3.0-or-later
//! The compared record of one run (FSL FR-402 "The compared record").

use core::fmt;
use std::collections::BTreeSet;

use filament_eval::{CallFailure, Evaluation, FamilyOutcome, FamilyResult};
use filament_exact::{LimitKind, Meter, Outcome, Undefined, Value as Kernel};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner, OperationClauseKind};
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use ix_trace_rs::implements;
use serde_json::{Map, Value};

use crate::encode::{dec, is_canonical_u64, jcs, token};

/// A completed run whose value the version-1 record cannot encode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unencodable {
    /// The value's kind in snake case, such as `text`.
    pub kind: &'static str,
}

impl fmt::Display for Unencodable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unencodable_value: a completed value of kind {}",
            self.kind
        )
    }
}

impl std::error::Error for Unencodable {}

/// The first member at which two records differ, as an RFC 6901 pointer with
/// both values' JCS text (`None` where a side has no member there).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Difference {
    /// The pointer.
    pub pointer: String,
    /// The first record's value there.
    pub left: Option<String>,
    /// The second record's value there.
    pub right: Option<String>,
}

/// The compared record of one run: `{result, consumed, charges}` as JCS bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComparedRecord {
    value: Value,
    bytes: Vec<u8>,
}

fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, text)
}

const fn value_kind(value: &Kernel) -> &'static str {
    match value {
        Kernel::UnavailableSequenceOccurrence => "unavailable_sequence_occurrence",
        Kernel::Boolean(_) => "boolean",
        Kernel::Integer(_) => "integer",
        Kernel::Rational(_) => "rational",
        Kernel::Decimal(_) => "decimal",
        Kernel::Float(_) => "float",
        Kernel::Quantity(_) => "quantity",
        Kernel::Text(_) => "text",
        Kernel::String(_) => "string",
        Kernel::Bytes(_) => "bytes",
        Kernel::JsonObject(_) => "json_object",
        Kernel::ClockReference(_) => "clock_reference",
        Kernel::Uuid(_) => "uuid",
        Kernel::Timestamp(_) => "timestamp",
        Kernel::Enum(_) => "enum",
        Kernel::Population(_) => "population",
        Kernel::Option(_) => "option",
        Kernel::Composite(_) => "composite",
        Kernel::Union(_) => "union",
        Kernel::Collection(_) => "collection",
        Kernel::Map(_) => "map",
        Kernel::Reference(_) => "reference",
    }
}

const fn undefined_reason(reason: &Undefined) -> &'static str {
    match reason {
        Undefined::DivisionByZero => "division_by_zero",
        Undefined::IeeeNotFinite => "ieee_not_finite",
        Undefined::EmptyReduction => "empty_reduction",
        Undefined::NoneValue => "none_value",
        Undefined::NoElement => "no_element",
        Undefined::SumOutOfDomain => "sum_out_of_domain",
        Undefined::MalformedNumber => "malformed_number",
    }
}

fn origin(owner: &ExpressionOwner) -> Value {
    match owner {
        ExpressionOwner::Body { function, index } => object([
            ("kind", text("body")),
            ("function", text(function)),
            ("index", dec(index)),
        ]),
        ExpressionOwner::Measure { function, index } => object([
            ("kind", text("measure")),
            ("function", text(function)),
            ("index", dec(index)),
        ]),
        ExpressionOwner::Expression => object([("kind", text("expression"))]),
        ExpressionOwner::TypeDeclaration { name } => {
            object([("kind", text("type_declaration")), ("name", text(name))])
        }
        ExpressionOwner::StateClause { clause, index } => object([
            ("kind", text("state_clause")),
            ("clause", text(clause)),
            ("index", dec(index)),
        ]),
        ExpressionOwner::ProtocolAttempt { protocol, attempt } => object([
            ("kind", text("protocol_attempt")),
            ("protocol", dec(protocol)),
            ("attempt", dec(attempt)),
        ]),
        // FR-402 names the variant's `kind` field `kind`, which collides with
        // the discriminator; the field is written as `clause_kind`.
        ExpressionOwner::ModelOperationClause {
            operation,
            kind,
            position,
        } => object([
            ("kind", text("model_operation_clause")),
            ("operation", text(operation)),
            (
                "clause_kind",
                text(match kind {
                    OperationClauseKind::Requires => "requires",
                    OperationClauseKind::Ensures => "ensures",
                }),
            ),
            ("position", dec(position)),
        ]),
    }
}

fn location(at: &ExpressionLocation) -> Value {
    object([
        ("origin", origin(&at.origin)),
        ("path", Value::Array(at.path().iter().map(dec).collect())),
    ])
}

fn loss(located: &LocatedLoss) -> Value {
    let kind = match located.loss {
        ValueLoss::Decimal(_) => "decimal",
        ValueLoss::IeeeExact(_) => "ieee_exact",
        ValueLoss::IeeeFlags(_) => "ieee_flags",
    };
    object([
        ("location", location(&located.location)),
        ("kind", text(kind)),
    ])
}

fn fields(map: Map<String, Value>) -> Value {
    Value::Object(map)
}

fn family(result: &FamilyResult) -> Value {
    match result {
        FamilyResult::Refused(cause) => {
            let code = cause.catalog_code();
            object([
                ("arm", text("family_refused")),
                ("code", text(code.code())),
                ("cause", text(code.cause())),
            ])
        }
        FamilyResult::Undefined(cause) => {
            let record = cause.undefined_record();
            let members = record
                .fields
                .iter()
                .map(|(name, value)| ((*name).to_owned(), text(value)))
                .collect();
            object([
                ("arm", text("family_undefined")),
                ("reason", text(record.reason.as_str())),
                ("fields", fields(members)),
            ])
        }
        FamilyResult::Incomplete(cause) => {
            let code = cause.catalog_code();
            object([
                ("arm", text("family_incomplete")),
                ("code", text(code.code())),
                ("cause", text(code.cause())),
            ])
        }
    }
}

fn outcome(outcome: &FamilyOutcome<Kernel>) -> Result<Value, Unencodable> {
    match outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(value)) => {
            let member = match value {
                Kernel::Boolean(flag) => object([("boolean", Value::Bool(*flag))]),
                Kernel::Integer(integer) => object([("integer", dec(integer))]),
                other => {
                    return Err(Unencodable {
                        kind: value_kind(other),
                    })
                }
            };
            Ok(object([("arm", text("completed")), ("value", member)]))
        }
        FamilyOutcome::Evaluated(Outcome::Incomplete(record)) => Ok(object([
            ("arm", text("incomplete")),
            ("limit_kind", text(record.limit_kind.as_str())),
            ("charge_point", text(record.charge_point.as_str())),
            ("limit", dec(record.limit)),
            ("consumed", dec(record.consumed)),
            ("next_charge", dec(&record.next_charge)),
        ])),
        FamilyOutcome::Evaluated(Outcome::Refused(refusal)) => Ok(object([
            ("arm", text("refused")),
            ("code", optional(refusal.code())),
            ("cause", optional(refusal.cause())),
        ])),
        FamilyOutcome::Evaluated(Outcome::Undefined(reason)) => Ok(object([
            ("arm", text("undefined")),
            ("reason", text(undefined_reason(reason))),
        ])),
        FamilyOutcome::FamilyEvaluated(result) => Ok(family(result)),
    }
}

fn failure(failure: &CallFailure) -> Value {
    let (arm, payload): (&str, Vec<(&str, Value)>) = match failure {
        CallFailure::Input(refusal) => (
            "input",
            vec![
                ("code", text(refusal.code())),
                ("cause", text(refusal.cause())),
            ],
        ),
        CallFailure::Admission(_) => ("admission", Vec::new()),
        CallFailure::Accounting(_) => ("accounting", Vec::new()),
        CallFailure::ContinuationFootprint { .. } => {
            ("continuation_footprint", Vec::new())
        }
        CallFailure::ExpressionContinuationFootprint => {
            ("expression_continuation_footprint", Vec::new())
        }
        CallFailure::Fault(fault) => (
            "fault",
            vec![
                ("stage", text(fault.stage())),
                ("invariant", text(fault.invariant())),
            ],
        ),
        CallFailure::Body(_) => ("body", Vec::new()),
        CallFailure::Cancelled(_) => ("cancelled", Vec::new()),
        CallFailure::Storage { parameter, .. } => ("storage", vec![("parameter", dec(parameter))]),
        CallFailure::Supplied(_) => ("supplied", Vec::new()),
        CallFailure::UnsupportedHelper(_) => ("unsupported_helper", Vec::new()),
        CallFailure::Unsupported(entry) => (
            "unsupported",
            vec![
                ("backend", text(entry.backend.name())),
                ("cause", text(entry.catalog_code().cause())),
            ],
        ),
        CallFailure::Limit(_) => ("limit", Vec::new()),
    };
    let mut members = Map::new();
    members.insert("kind".to_owned(), text("call_failure"));
    members.insert("arm".to_owned(), text(arm));
    for (name, value) in payload {
        members.insert(name.to_owned(), value);
    }
    Value::Object(members)
}

fn result(result: &Result<Evaluation, CallFailure>) -> Result<Value, Unencodable> {
    match result {
        Ok(evaluation) => Ok(object([
            ("kind", text("evaluation")),
            ("outcome", outcome(&evaluation.outcome)?),
            (
                "location",
                evaluation.location.as_ref().map_or(Value::Null, location),
            ),
            (
                "losses",
                Value::Array(evaluation.losses.iter().map(loss).collect()),
            ),
        ])),
        Err(error) => Ok(failure(error)),
    }
}

#[cfg(feature = "charge-log")]
fn charges(meter: &Meter) -> Value {
    if meter.charge_log_truncated() {
        return Value::Null;
    }
    let entries = meter
        .admitted_charges()
        .iter()
        .map(|charge| {
            let sizes = [
                (LimitKind::IntegerBits, charge.integer_bits),
                (LimitKind::DecimalDigits, charge.decimal_digits),
                (LimitKind::ScaleExpansion, charge.scale_expansion),
                (LimitKind::TextInputBytes, charge.text_input_bytes),
                (LimitKind::TextScalars, charge.text_scalars),
                (LimitKind::NormalizedScalars, charge.normalized_scalars),
                (LimitKind::UnitEdges, charge.unit_edges),
                (LimitKind::ValueOccurrences, charge.value_occurrences),
            ]
            .into_iter()
            .filter_map(|(kind, amount)| Some((kind.as_str().to_owned(), dec(amount?))))
            .collect();
            object([
                ("point", text(charge.point.as_str())),
                ("sizes", Value::Object(sizes)),
            ])
        })
        .collect();
    Value::Array(entries)
}

#[cfg(not(feature = "charge-log"))]
fn charges(_meter: &Meter) -> Value {
    Value::Null
}

fn consumed(meter: &Meter) -> Value {
    Value::Object(
        LimitKind::ALL
            .into_iter()
            .map(|kind| (kind.as_str().to_owned(), dec(meter.consumed(kind))))
            .collect(),
    )
}

// ---- form validation -----------------------------------------------------

fn keys_are(map: &Map<String, Value>, expected: &[&str]) -> bool {
    map.len() == expected.len() && expected.iter().all(|name| map.contains_key(*name))
}

fn is_text(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(_)))
}

fn is_text_or_null(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(_) | Value::Null))
}

fn is_integer_text(value: Option<&Value>) -> bool {
    let Some(Value::String(digits)) = value else {
        return false;
    };
    let magnitude = digits.strip_prefix('-').unwrap_or(digits);
    let canonical = !magnitude.is_empty()
        && magnitude.bytes().all(|byte| byte.is_ascii_digit())
        && (magnitude == "0" || !magnitude.starts_with('0'));
    canonical && digits != "-0"
}

fn texts(map: &Map<String, Value>, names: &[&str]) -> bool {
    names.iter().all(|name| is_text(map.get(*name)))
}

fn origin_ok(value: Option<&Value>) -> bool {
    let Some(Value::Object(map)) = value else {
        return false;
    };
    let Some(Value::String(kind)) = map.get("kind") else {
        return false;
    };
    let (names, integers): (&[&str], &[&str]) = match kind.as_str() {
        "body" | "measure" => (&["function"], &["index"]),
        "expression" => (&[], &[]),
        "type_declaration" => (&["name"], &[]),
        "state_clause" => (&["clause"], &["index"]),
        "protocol_attempt" => (&[], &["protocol", "attempt"]),
        "model_operation_clause" => (&["operation", "clause_kind"], &["position"]),
        _ => return false,
    };
    let mut all: Vec<&str> = vec!["kind"];
    all.extend(names);
    all.extend(integers);
    let clause_kind_ok = kind != "model_operation_clause"
        || matches!(
            map.get("clause_kind"),
            Some(Value::String(label)) if label == "requires" || label == "ensures"
        );
    keys_are(map, &all)
        && texts(map, names)
        && integers
            .iter()
            .all(|name| is_integer_text(map.get(*name)) && is_unsigned(map.get(*name)))
        && clause_kind_ok
}

fn is_unsigned(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(digits)) if is_canonical_u64(digits))
}

fn location_ok(value: Option<&Value>) -> bool {
    let Some(Value::Object(map)) = value else {
        return false;
    };
    keys_are(map, &["origin", "path"])
        && origin_ok(map.get("origin"))
        && matches!(map.get("path"), Some(Value::Array(steps))
            if steps.iter().all(|step| is_unsigned(Some(step))))
}

fn loss_ok(value: &Value) -> bool {
    let Value::Object(map) = value else {
        return false;
    };
    keys_are(map, &["location", "kind"])
        && location_ok(map.get("location"))
        && matches!(map.get("kind"), Some(Value::String(kind))
            if matches!(kind.as_str(), "decimal" | "ieee_exact" | "ieee_flags"))
}

fn outcome_ok(value: Option<&Value>) -> bool {
    let Some(Value::Object(map)) = value else {
        return false;
    };
    let Some(Value::String(arm)) = map.get("arm") else {
        return false;
    };
    match arm.as_str() {
        "completed" => {
            keys_are(map, &["arm", "value"])
                && match map.get("value") {
                    Some(Value::Object(inner)) => {
                        (keys_are(inner, &["boolean"])
                            && matches!(inner.get("boolean"), Some(Value::Bool(_))))
                            || (keys_are(inner, &["integer"])
                                && is_integer_text(inner.get("integer")))
                    }
                    _ => false,
                }
        }
        "incomplete" => {
            keys_are(
                map,
                &[
                    "arm",
                    "limit_kind",
                    "charge_point",
                    "limit",
                    "consumed",
                    "next_charge",
                ],
            ) && texts(map, &["limit_kind", "charge_point"])
                && ["limit", "consumed", "next_charge"]
                    .iter()
                    .all(|name| is_integer_text(map.get(*name)))
        }
        "refused" => {
            keys_are(map, &["arm", "code", "cause"])
                && is_text_or_null(map.get("code"))
                && is_text_or_null(map.get("cause"))
        }
        "undefined" => keys_are(map, &["arm", "reason"]) && texts(map, &["reason"]),
        "family_refused" | "family_incomplete" => {
            keys_are(map, &["arm", "code", "cause"]) && texts(map, &["code", "cause"])
        }
        "family_undefined" => {
            keys_are(map, &["arm", "reason", "fields"])
                && texts(map, &["reason"])
                && matches!(map.get("fields"), Some(Value::Object(inner))
                    if inner.values().all(Value::is_string))
        }
        _ => false,
    }
}

fn result_ok(value: Option<&Value>) -> bool {
    let Some(Value::Object(map)) = value else {
        return false;
    };
    let Some(Value::String(kind)) = map.get("kind") else {
        return false;
    };
    match kind.as_str() {
        "evaluation" => {
            keys_are(map, &["kind", "outcome", "location", "losses"])
                && outcome_ok(map.get("outcome"))
                && (matches!(map.get("location"), Some(Value::Null))
                    || location_ok(map.get("location")))
                && matches!(map.get("losses"), Some(Value::Array(losses)) if losses.iter().all(loss_ok))
        }
        "call_failure" => {
            let Some(Value::String(arm)) = map.get("arm") else {
                return false;
            };
            match arm.as_str() {
                "input" => {
                    keys_are(map, &["kind", "arm", "code", "cause"])
                        && texts(map, &["code", "cause"])
                }
                "fault" => {
                    keys_are(map, &["kind", "arm", "stage", "invariant"])
                        && texts(map, &["stage", "invariant"])
                }
                "storage" => {
                    keys_are(map, &["kind", "arm", "parameter"])
                        && is_unsigned(map.get("parameter"))
                }
                "unsupported" => {
                    keys_are(map, &["kind", "arm", "backend", "cause"])
                        && texts(map, &["backend", "cause"])
                }
                "cancelled"
                | "supplied"
                | "unsupported_helper"
                | "admission"
                | "body"
                | "limit"
                | "accounting"
                | "continuation_footprint"
                | "expression_continuation_footprint" => keys_are(map, &["kind", "arm"]),
                _ => false,
            }
        }
        _ => false,
    }
}

fn consumed_ok(value: Option<&Value>) -> bool {
    let Some(Value::Object(map)) = value else {
        return false;
    };
    map.len() == LimitKind::ALL.len()
        && LimitKind::ALL
            .iter()
            .all(|kind| is_unsigned(map.get(kind.as_str())))
}

#[implements("FR-018-AC-4", "FR-018-AC-6")]
fn charges_ok(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Null) => true,
        Some(Value::Array(entries)) => entries.iter().all(|entry| {
            let Value::Object(map) = entry else {
                return false;
            };
            keys_are(map, &["point", "sizes"])
                && is_text(map.get("point"))
                && matches!(map.get("sizes"), Some(Value::Object(sizes))
                if sizes.iter().all(|(name, amount)| {
                    LimitKind::from_code(name).is_some_and(|kind| !kind.is_cumulative())
                        && is_unsigned(Some(amount))
                }))
        }),
        _ => false,
    }
}

fn form_ok(value: &Value) -> bool {
    let Value::Object(map) = value else {
        return false;
    };
    keys_are(map, &["result", "consumed", "charges"])
        && result_ok(map.get("result"))
        && consumed_ok(map.get("consumed"))
        && charges_ok(map.get("charges"))
}

// ---- comparison ----------------------------------------------------------

fn shown(value: &Value) -> String {
    jcs(value).map_or_else(
        |_| value.to_string(),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn utf16_order(left: &str, right: &str) -> core::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn first_difference(left: &Value, right: &Value, at: &str) -> Option<Difference> {
    if left == right {
        return None;
    }
    let here = |left: Option<&Value>, right: Option<&Value>| Difference {
        pointer: at.to_owned(),
        left: left.map(shown),
        right: right.map(shown),
    };
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            let names: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            let mut ordered: Vec<&String> = names.into_iter().collect();
            ordered.sort_by(|x, y| utf16_order(x, y));
            ordered.into_iter().find_map(|name| {
                let next = format!("{at}/{}", token(name));
                match (a.get(name), b.get(name)) {
                    (Some(x), Some(y)) => first_difference(x, y, &next),
                    (x, y) => Some(Difference {
                        pointer: next,
                        left: x.map(shown),
                        right: y.map(shown),
                    }),
                }
            })
        }
        (Value::Array(a), Value::Array(b)) => (0..a.len().max(b.len())).find_map(|index| {
            let next = format!("{at}/{index}");
            match (a.get(index), b.get(index)) {
                (Some(x), Some(y)) => first_difference(x, y, &next),
                (x, y) => Some(Difference {
                    pointer: next,
                    left: x.map(shown),
                    right: y.map(shown),
                }),
            }
        }),
        _ => Some(here(Some(left), Some(right))),
    }
}

impl ComparedRecord {
    /// The record of one run: its result and the meter it ran against.
    ///
    /// `charges` is the meter's ordered charge log under the `charge-log`
    /// feature, and `null` without it or when the log was truncated.
    ///
    /// # Errors
    ///
    /// [`Unencodable`] when the run completed with a value that is neither
    /// `Boolean` nor `Integer`.
    pub fn build(
        run: &Result<Evaluation, CallFailure>,
        meter: &Meter,
    ) -> Result<Self, Unencodable> {
        let value = object([
            ("result", result(run)?),
            ("consumed", consumed(meter)),
            ("charges", charges(meter)),
        ]);
        Self::from_value(value).ok_or(Unencodable {
            kind: "unencodable",
        })
    }

    /// A record from a JSON value, or `None` when the value is not a
    /// compared record of the FR-402 form.
    #[must_use]
    pub fn from_value(value: Value) -> Option<Self> {
        if !form_ok(&value) {
            return None;
        }
        let bytes = jcs(&value).ok()?;
        Some(Self { value, bytes })
    }

    /// The record as a JSON value.
    #[must_use]
    pub fn as_value(&self) -> &Value {
        &self.value
    }

    /// The record's JCS bytes.
    #[must_use]
    pub fn jcs_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The first member, in JCS member order, at which the two records differ.
    #[must_use]
    pub fn difference(&self, other: &Self) -> Option<Difference> {
        first_difference(&self.value, &other.value, "")
    }

    /// As [`Self::difference`] over `result`, `consumed` and, when
    /// `with_charges`, `charges`: the check of a recorded expectation.
    #[must_use]
    pub fn difference_on(&self, other: &Self, with_charges: bool) -> Option<Difference> {
        let members: &[&str] = if with_charges {
            &["charges", "consumed", "result"]
        } else {
            &["consumed", "result"]
        };
        members.iter().find_map(|name| {
            let a = self.value.get(*name)?;
            let b = other.value.get(*name)?;
            first_difference(a, b, &format!("/{name}"))
        })
    }
}
