//! Inventory comparison for the locked evaluator closure.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ix_trace_rs::implements;
use serde_json::Value;

use crate::{ClosurePackage, Finding, PackageKey, ScanPackage, ScanReport};

/// Read the cargo-geiger JSON report into package-level unsafe counts.
#[implements("NFR-016-AC-1", "NFR-016-AC-7")]
pub(crate) fn parse_scan_report(text: &str) -> Result<ScanReport, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let packages = value
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo-geiger report has no packages array".to_owned())?
        .iter()
        .map(|entry| {
            let id = entry
                .get("package")
                .and_then(|package| package.get("id"))
                .ok_or_else(|| "cargo-geiger package has no id".to_owned())?;
            Ok(ScanPackage {
                key: key_from_geiger_id(id)?,
                has_unsafe: has_unsafe(entry.get("unsafety"))?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let packages_without_metrics = value
        .get("packages_without_metrics")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo-geiger report has no packages_without_metrics array".to_owned())?
        .iter()
        .map(|entry| {
            let id = entry
                .get("package")
                .and_then(|package| package.get("id"))
                .or_else(|| entry.get("id"))
                .unwrap_or(entry);
            key_from_geiger_id(id)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let used_but_not_scanned_files = value
        .get("used_but_not_scanned_files")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo-geiger report has no used_but_not_scanned_files array".to_owned())?
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(PathBuf::from)
                .ok_or_else(|| "cargo-geiger unscanned-file entry is not a path".to_owned())
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(ScanReport {
        packages,
        packages_without_metrics,
        used_but_not_scanned_files,
    })
}

#[implements("NFR-016-AC-1", "NFR-016-AC-7")]
fn key_from_geiger_id(value: &Value) -> Result<PackageKey, String> {
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "cargo-geiger package id has no name".to_owned())?;
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("cargo-geiger package {name} has no version"))?;
    let source = value.get("source").and_then(source_from_json);
    Ok(PackageKey {
        name: name.to_owned(),
        version: version.to_owned(),
        source,
    })
}

#[implements("NFR-016-AC-1")]
fn source_from_json(value: &Value) -> Option<String> {
    if let Some(source) = value.as_str() {
        if let Some(git) = source.strip_prefix("git+") {
            let (url, rev) = git.rsplit_once('#').unwrap_or((git, ""));
            return Some(format!(
                "git:{}#{}",
                url.split('?').next().unwrap_or(url),
                rev
            ));
        }
        if let Some(registry) = source.strip_prefix("registry+") {
            return Some(format!("registry:{registry}"));
        }
        if let Some(path) = source.strip_prefix("path+") {
            return Some(format!("path:{path}"));
        }
        return Some(source.to_owned());
    }
    if let Some(git) = value.get("Git") {
        let url = git.get("url")?.as_str()?;
        let rev = git.get("rev").and_then(Value::as_str).unwrap_or_default();
        return Some(format!("git:{url}#{rev}"));
    }
    if let Some(registry) = value.get("Registry") {
        return registry
            .get("url")
            .and_then(Value::as_str)
            .map(|url| format!("registry:{url}"));
    }
    if let Some(path) = value.get("Path").and_then(Value::as_str) {
        return Some(format!("path:{path}"));
    }
    None
}

#[implements("NFR-016-AC-1", "NFR-016-AC-7")]
fn has_unsafe(value: Option<&Value>) -> Result<bool, String> {
    let value = value.ok_or_else(|| "cargo-geiger package has no unsafety metrics".to_owned())?;
    let mut any_unsafe = false;
    for group in ["used", "unused"] {
        let counters = value
            .get(group)
            .and_then(Value::as_object)
            .ok_or_else(|| format!("cargo-geiger unsafety metrics have no {group} counters"))?;
        for category in ["functions", "exprs", "item_impls", "item_traits", "methods"] {
            let counts = counters
                .get(category)
                .and_then(Value::as_object)
                .ok_or_else(|| format!("cargo-geiger {group} metrics have no {category} counts"))?;
            for count_kind in ["safe", "unsafe_"] {
                let count = counts
                    .get(count_kind)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| {
                        format!(
                            "cargo-geiger {group} {category} metrics have no valid {count_kind} count"
                        )
                    })?;
                any_unsafe |= count_kind == "unsafe_" && count > 0;
            }
        }
    }
    value
        .get("forbids_unsafe")
        .and_then(Value::as_bool)
        .ok_or_else(|| "cargo-geiger unsafety metrics have no forbids_unsafe flag".to_owned())?;
    Ok(any_unsafe)
}

/// Parse Cargo's depth-prefixed tree output and retain each path to a package.
#[implements("NFR-016-AC-1", "NFR-016-AC-4", "NFR-016-AC-7")]
pub(crate) fn parse_tree(text: &str) -> Result<Vec<TreeRow>, String> {
    let mut rows = Vec::new();
    let mut ancestors = Vec::<PackageKey>::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let digits = line
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if digits == 0 {
            return Err(format!("unrecognized cargo tree row: {line}"));
        }
        let depth: usize = line[..digits]
            .parse()
            .map_err(|_| format!("invalid cargo tree depth: {line}"))?;
        let key = parse_tree_key(&line[digits..])?;
        if depth > ancestors.len() {
            return Err(format!("cargo tree depth jumps before row: {line}"));
        }
        ancestors.truncate(depth);
        rows.push(TreeRow {
            key: key.clone(),
            ancestors: ancestors.clone(),
        });
        ancestors.push(key);
    }
    if rows.is_empty() {
        return Err("cargo tree returned an empty evaluator closure".to_owned());
    }
    Ok(rows)
}

fn parse_tree_key(value: &str) -> Result<PackageKey, String> {
    let value = value.trim();
    let (name, tail) = value
        .split_once(" v")
        .ok_or_else(|| format!("unrecognized cargo tree package: {value}"))?;
    let (version, source_text) = if let Some((version, source)) = tail.split_once(" (") {
        let source = source
            .strip_suffix(')')
            .ok_or_else(|| format!("unclosed cargo tree source: {value}"))?;
        (version, Some(source))
    } else {
        (tail, None)
    };
    let source = source_text.map(normalize_tree_source);
    Ok(PackageKey {
        name: name.to_owned(),
        version: version.to_owned(),
        source,
    })
}

#[implements("NFR-016-AC-1", "NFR-016-AC-4", "NFR-016-AC-7")]
fn normalize_tree_source(value: &str) -> String {
    if let Some(registry) = value.strip_prefix("registry+") {
        return format!("registry:{registry}");
    }
    if let Some(path) = value.strip_prefix("path+file://") {
        return format!("path:{path}");
    }
    if value.starts_with("https://github.com/") || value.starts_with("ssh://") {
        let (url, hash) = value.rsplit_once('#').unwrap_or((value, ""));
        let url = url.split('?').next().unwrap_or(url);
        return format!("git:{url}#{hash}");
    }
    if value.starts_with("/") {
        return format!("path:{value}");
    }
    format!("registry:{value}")
}

/// One package occurrence in the dependency tree, including the route to it.
#[derive(Clone, Debug)]
pub(crate) struct TreeRow {
    pub(crate) key: PackageKey,
    pub(crate) ancestors: Vec<PackageKey>,
}

/// Compare the locked closure, cargo-geiger results, and the exact inventory.
#[implements(
    "NFR-016-AC-4",
    "NFR-016-AC-5",
    "NFR-016-AC-6",
    "NFR-016-AC-7",
    "NFR-016-M-2"
)]
pub(crate) fn audit_inventory(
    closure: &[ClosurePackage],
    scan: &ScanReport,
    reachers: &BTreeMap<String, BTreeSet<String>>,
    inventory_text: &str,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let report_keys: Vec<&PackageKey> = scan.packages.iter().map(|entry| &entry.key).collect();
    let without_metrics: Vec<&PackageKey> = scan.packages_without_metrics.iter().collect();
    for package in closure {
        if !report_keys
            .iter()
            .any(|key| package_keys_match(&package.key, key))
            || without_metrics
                .iter()
                .any(|key| package_keys_match(&package.key, key))
        {
            findings.push(Finding::new(
                "unscanned",
                &package.key.name,
                "closure package is absent from cargo-geiger metrics",
            ));
        }
    }
    for path in &scan.used_but_not_scanned_files {
        if !is_out_dir(path) {
            findings.push(Finding::new(
                "unscanned",
                "cargo-geiger",
                format!("used source was not scanned: {}", path.display()),
            ));
        }
    }

    let inventory = match parse_inventory(inventory_text) {
        Ok(entries) => entries,
        Err(detail) => {
            findings.push(Finding::new(
                "malformed-entry",
                "unsafe-inventory.toml",
                detail,
            ));
            return findings;
        }
    };
    let mut by_name = BTreeMap::<String, InventoryEntry>::new();
    let mut previous = None;
    for entry in inventory {
        if previous
            .as_ref()
            .is_some_and(|name: &String| name >= &entry.name)
        {
            findings.push(Finding::new(
                "malformed-entry",
                &entry.name,
                "inventory entries are not strictly ordered by name",
            ));
        }
        previous = Some(entry.name.clone());
        if by_name.insert(entry.name.clone(), entry.clone()).is_some() {
            findings.push(Finding::new(
                "malformed-entry",
                &entry.name,
                "inventory contains duplicate names",
            ));
        }
    }
    let closure_names: BTreeSet<&str> = closure
        .iter()
        .map(|package| package.key.name.as_str())
        .collect();
    let first_party: BTreeSet<&str> = closure
        .iter()
        .filter(|package| package.first_party)
        .map(|package| package.key.name.as_str())
        .collect();
    let unsafe_names: BTreeSet<&str> = closure
        .iter()
        .filter(|package| {
            !package.first_party
                && scan
                    .packages
                    .iter()
                    .any(|entry| package_keys_match(&package.key, &entry.key) && entry.has_unsafe)
        })
        .map(|package| package.key.name.as_str())
        .collect();

    for entry in by_name.values() {
        if first_party.contains(entry.name.as_str()) {
            findings.push(Finding::new(
                "malformed-entry",
                &entry.name,
                "first-party crates cannot have inventory entries",
            ));
            continue;
        }
        if !closure_names.contains(entry.name.as_str())
            || !unsafe_names.contains(entry.name.as_str())
        {
            findings.push(Finding::new(
                "stale-entry",
                &entry.name,
                "inventory entry is not an unsafe third-party closure package",
            ));
        }
    }
    for name in unsafe_names {
        if !by_name.contains_key(name) {
            let reached_by = reachers
                .get(name)
                .map(|names| names.iter().cloned().collect::<Vec<_>>().join(", "))
                .unwrap_or_else(|| "unknown first-party route".to_owned());
            findings.push(Finding::new(
                "unlisted-unsafe",
                name,
                format!("unsafe third-party package is reached by {reached_by}"),
            ));
        }
    }
    findings.sort_by(|left, right| {
        (left.kind, &left.package, &left.detail).cmp(&(right.kind, &right.package, &right.detail))
    });
    findings
}

#[implements("NFR-016-AC-1", "NFR-016-AC-4", "NFR-016-AC-7")]
pub(crate) fn package_keys_match(left: &PackageKey, right: &PackageKey) -> bool {
    if left.name != right.name || left.version != right.version {
        return false;
    }
    match (&left.source, &right.source) {
        (Some(left), Some(right)) if left.starts_with("git:") && right.starts_with("git:") => {
            let left_url = left.split('#').next().unwrap_or(left);
            let right_url = right.split('#').next().unwrap_or(right);
            let left_rev = left.rsplit('#').next().unwrap_or(left);
            let right_rev = right.rsplit('#').next().unwrap_or(right);
            left_url == right_url
                && (left_rev.starts_with(right_rev) || right_rev.starts_with(left_rev))
        }
        (Some(left_source), Some(right_source))
            if left_source.starts_with("path:") && right_source.starts_with("path:") =>
        {
            normalize_path_source(left_source, &left.version)
                == normalize_path_source(right_source, &right.version)
        }
        (Some(left), Some(right)) => left == right,
        _ => true,
    }
}

#[implements("NFR-016-AC-1", "NFR-016-AC-4", "NFR-016-AC-7")]
fn normalize_path_source(source: &str, _version: &str) -> String {
    let source = source
        .strip_prefix("path:")
        .or_else(|| source.strip_prefix("path+file://"))
        .or_else(|| source.strip_prefix("file://"))
        .unwrap_or(source)
        .replace("%23", "#")
        .replace("%20", " ");
    let source = source.trim_start_matches("//");
    let _ = version;
    source.split('#').next().unwrap_or(&source).to_owned()
}

#[implements("NFR-016-AC-7")]
fn is_out_dir(path: &std::path::Path) -> bool {
    let components: Vec<_> = path.components().collect();
    components
        .windows(3)
        .any(|parts| parts[0].as_os_str() == "build" && parts[2].as_os_str() == "out")
        || path
            .components()
            .any(|component| component.as_os_str() == "OUT_DIR")
}

#[derive(Clone, Debug)]
struct InventoryEntry {
    name: String,
}

#[implements("NFR-016-AC-6")]
fn parse_inventory(text: &str) -> Result<Vec<InventoryEntry>, String> {
    let value: toml::Value = toml::from_str(text).map_err(|error| error.to_string())?;
    let root = value
        .as_table()
        .ok_or_else(|| "inventory root must be a table".to_owned())?;
    if root.keys().any(|key| key != "crate") {
        return Err("inventory has a key outside the repeated crate table".to_owned());
    }
    let Some(tables) = root.get("crate") else {
        return Ok(Vec::new());
    };
    let tables = tables
        .as_array()
        .ok_or_else(|| "crate entries must use repeated [[crate]] tables".to_owned())?;
    let mut names = BTreeSet::new();
    let mut entries = Vec::new();
    for table in tables {
        let table = table
            .as_table()
            .ok_or_else(|| "crate entry must be a table".to_owned())?;
        if table.len() != 3
            || !["name", "purpose", "acceptance"]
                .into_iter()
                .all(|key| table.contains_key(key))
        {
            return Err("crate entry must have exactly name, purpose, acceptance".to_owned());
        }
        let field = |key: &str| -> Result<String, String> {
            let value = table
                .get(key)
                .and_then(toml::Value::as_str)
                .ok_or_else(|| format!("crate entry {key} must be a string"))?;
            if value.trim().is_empty() {
                return Err(format!("crate entry {key} must not be empty"));
            }
            Ok(value.to_owned())
        };
        let name = field("name")?;
        let _purpose = field("purpose")?;
        let _acceptance = field("acceptance")?;
        if !names.insert(name.clone()) {
            return Err(format!("duplicate crate name {name}"));
        }
        entries.push(InventoryEntry { name });
    }
    Ok(entries)
}

impl Finding {
    pub(crate) fn new(kind: &'static str, package: &str, detail: impl Into<String>) -> Self {
        Self {
            kind,
            package: package.to_owned(),
            detail: detail.into(),
        }
    }
}
