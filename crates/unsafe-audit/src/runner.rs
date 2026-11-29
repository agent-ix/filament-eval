//! Cargo command orchestration for the real evaluator closure.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::implements;
use serde_json::Value;

use crate::inventory::package_keys_match;
use crate::{
    audit_first_party, audit_inventory, parse_scan_report, parse_tree, ClosurePackage, Finding,
    FirstPartyCrate, PackageKey, SourceTarget,
};

const TARGET: &str = "thumbv7em-none-eabi";
const GEIGER_INSTALL: &str = "cargo install --locked cargo-geiger --features vendored-openssl";

/// Run all inputs required by NFR-016 and fail on any finding.
#[implements("NFR-016-AC-1", "NFR-016-AC-8", "NFR-016-M-1")]
pub(crate) fn run(root: &Path) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve workspace root: {error}"))?;
    let root_manifest = root.join("Cargo.toml");
    let tree_text = run_cargo(
        &root,
        &[
            "tree",
            "--locked",
            "--manifest-path",
            path_text(&root_manifest)?,
            "-p",
            "filament-eval",
            "-e",
            "normal,no-proc-macro",
            "--target",
            TARGET,
            "--prefix",
            "depth",
            "--no-dedupe",
            "--format",
            "{p}",
        ],
    )?;
    let rows = parse_tree(&tree_text)?;
    let metadata_text = run_cargo(
        &root,
        &[
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
            path_text(&root_manifest)?,
        ],
    )?;
    let metadata: Value = serde_json::from_str(&metadata_text)
        .map_err(|error| format!("cargo metadata returned invalid JSON: {error}"))?;
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo metadata has no packages array".to_owned())?;
    let workspace_members: BTreeSet<String> = metadata
        .get("workspace_members")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo metadata has no workspace_members array".to_owned())?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let meta_packages: Vec<MetaPackage> = packages
        .iter()
        .map(|package| MetaPackage::read(package, &workspace_members))
        .collect::<Result<_, _>>()?;
    let by_tree_key = |key: &PackageKey| {
        meta_packages
            .iter()
            .find(|package| package_keys_match(key, &package.key))
    };
    let mut closure_map = BTreeMap::<PackageKey, ClosurePackage>::new();
    let mut first_party_sources = BTreeMap::<PackageKey, FirstPartyCrate>::new();
    for row in &rows {
        let Some(package) = by_tree_key(&row.key) else {
            return Err(format!(
                "unscanned: cargo metadata cannot locate closure package {} {}",
                row.key.name, row.key.version
            ));
        };
        closure_map
            .entry(package.key.clone())
            .or_insert_with(|| ClosurePackage {
                key: package.key.clone(),
                first_party: package.first_party,
            });
        if package.first_party {
            first_party_sources
                .entry(package.key.clone())
                .or_insert_with(|| package.source_crate());
        }
    }
    let closure: Vec<ClosurePackage> = closure_map.into_values().collect();
    let geiger_manifest = root.join("crates/filament-eval/Cargo.toml");
    let geiger_output = run_geiger(&root, &geiger_manifest)?;
    let scan = parse_scan_report(&geiger_output)
        .map_err(|error| format!("unscanned: invalid cargo-geiger report: {error}"))?;
    let first_party_names: BTreeSet<&str> = closure
        .iter()
        .filter(|package| package.first_party)
        .map(|package| package.key.name.as_str())
        .collect();
    let mut reachers = BTreeMap::<String, BTreeSet<String>>::new();
    for row in &rows {
        let Some(package) = by_tree_key(&row.key) else {
            continue;
        };
        if package.first_party {
            continue;
        }
        if let Some(ancestor) = row
            .ancestors
            .iter()
            .rev()
            .find(|ancestor| first_party_names.contains(ancestor.name.as_str()))
        {
            reachers
                .entry(row.key.name.clone())
                .or_default()
                .insert(ancestor.name.clone());
        }
    }
    let inventory_path = root.join("unsafe-inventory.toml");
    let inventory = std::fs::read_to_string(&inventory_path).map_err(|error| {
        format!(
            "unscanned: cannot read inventory {}: {error}",
            inventory_path.display()
        )
    })?;
    let mut findings = audit_inventory(&closure, &scan, &reachers, &inventory);
    findings.extend(audit_first_party(
        &first_party_sources.into_values().collect::<Vec<_>>(),
    ));
    findings.sort_by(|left, right| {
        (left.kind, &left.package, &left.detail).cmp(&(right.kind, &right.package, &right.detail))
    });
    if findings.is_empty() {
        println!(
            "unsafe audit ok: {} closure packages; {} inventory entries",
            closure.len(),
            inventory.matches("[[crate]]").count()
        );
        Ok(())
    } else {
        for finding in findings {
            print_finding(&finding);
        }
        Err("audit findings".to_owned())
    }
}

#[implements("NFR-016-AC-8")]
pub(crate) fn missing_geiger_message(stderr: &str) -> String {
    format!(
        "unscanned: cargo-geiger is required; install it with `{GEIGER_INSTALL}`. {}",
        stderr.trim()
    )
}

#[implements("NFR-016-AC-1")]
fn run_cargo(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("cargo")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("unscanned: cannot run cargo {}: {error}", args[0]))?;
    output_text(output, &format!("cargo {}", args[0]))
}

#[implements("NFR-016-AC-1", "NFR-016-AC-8")]
fn run_geiger(root: &Path, manifest: &Path) -> Result<String, String> {
    let manifest = path_text(manifest)?;
    let args = [
        "geiger",
        "--manifest-path",
        manifest,
        "-p",
        "filament-eval",
        "--target",
        TARGET,
        "--locked",
        "--output-format",
        "Json",
        "--quiet",
    ];
    let output = Command::new("cargo")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| {
            format!(
                "unscanned: cannot run cargo-geiger; install it with `{GEIGER_INSTALL}`: {error}"
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("no such command") || stderr.contains("could not execute process") {
            return Err(missing_geiger_message(&stderr));
        }
        return Err(format!(
            "unscanned: cargo-geiger failed ({}): {}",
            output.status,
            stderr.trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("unscanned: cargo-geiger report is not UTF-8: {error}"))
}

fn output_text(output: Output, command: &str) -> Result<String, String> {
    if !output.status.success() {
        return Err(format!(
            "unscanned: {command} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("unscanned: {command} output is not UTF-8: {error}"))
}

fn path_text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("path is not UTF-8: {}", path.display()))
}

fn print_finding(finding: &Finding) {
    eprintln!("{} {}: {}", finding.kind, finding.package, finding.detail);
}

struct MetaPackage {
    key: PackageKey,
    first_party: bool,
    manifest_path: PathBuf,
    targets: Vec<SourceTarget>,
    workspace_manifest: PathBuf,
}

impl MetaPackage {
    #[implements("NFR-016-AC-1", "NFR-016-AC-2", "NFR-016-AC-3")]
    fn read(value: &Value, workspace_members: &BTreeSet<String>) -> Result<Self, String> {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "cargo metadata package has no id".to_owned())?;
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("cargo metadata package {id} has no name"))?;
        let version = value
            .get("version")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("cargo metadata package {name} has no version"))?;
        let manifest_path = value
            .get("manifest_path")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or_else(|| format!("cargo metadata package {name} has no manifest path"))?;
        let source = value
            .get("source")
            .and_then(Value::as_str)
            .map(normalize_metadata_source)
            .or_else(|| {
                Some(format!(
                    "path:{}",
                    manifest_path.parent().unwrap_or(Path::new(".")).display()
                ))
            });
        let first_party = workspace_members.contains(id)
            || value
                .get("source")
                .and_then(Value::as_str)
                .is_some_and(|source| source.starts_with("git+https://github.com/agent-ix/"));
        let targets = value
            .get("targets")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("cargo metadata package {name} has no targets"))?
            .iter()
            .map(|target| {
                let path = target
                    .get("src_path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("cargo metadata target for {name} has no src_path"))?;
                let kinds = target
                    .get("kind")
                    .and_then(Value::as_array)
                    .ok_or_else(|| format!("cargo metadata target for {name} has no kind"))?;
                let requires_forbid = kinds.iter().any(|kind| {
                    matches!(
                        kind.as_str(),
                        Some("lib" | "rlib" | "dylib" | "cdylib" | "staticlib" | "bin")
                    )
                });
                let shipped = requires_forbid
                    || kinds
                        .iter()
                        .any(|kind| kind.as_str() == Some("custom-build"));
                Ok(shipped.then(|| SourceTarget {
                    path: PathBuf::from(path),
                    requires_forbid,
                }))
            })
            .collect::<Result<Vec<_>, String>>()?
            .into_iter()
            .flatten()
            .collect();
        let workspace_manifest = find_workspace_manifest(&manifest_path);
        Ok(Self {
            key: PackageKey {
                name: name.to_owned(),
                version: version.to_owned(),
                source,
            },
            first_party,
            manifest_path,
            targets,
            workspace_manifest,
        })
    }

    fn source_crate(&self) -> FirstPartyCrate {
        FirstPartyCrate {
            name: self.key.name.clone(),
            manifest_path: self.manifest_path.clone(),
            workspace_manifest: self.workspace_manifest.clone(),
            targets: self.targets.clone(),
        }
    }
}

#[implements("NFR-016-AC-1")]
fn normalize_metadata_source(source: &str) -> String {
    if let Some(rest) = source.strip_prefix("git+") {
        let (url, rev) = rest.rsplit_once('#').unwrap_or((rest, ""));
        let url = url.split('?').next().unwrap_or(url);
        return format!("git:{url}#{rev}");
    }
    if let Some(rest) = source.strip_prefix("registry+") {
        return format!("registry:{rest}");
    }
    source.to_owned()
}

#[implements("NFR-016-AC-2")]
pub(crate) fn find_workspace_manifest(manifest: &Path) -> PathBuf {
    let mut directory = manifest.parent();
    while let Some(path) = directory {
        let candidate = path.join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&candidate) {
            if toml::from_str::<toml::Value>(&text)
                .ok()
                .and_then(|value| value.get("workspace").cloned())
                .is_some()
            {
                return candidate;
            }
        }
        directory = path.parent();
    }
    manifest.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[trace("TC-1131", "NFR-016-AC-3", "NFR-016-M-2")]
    #[test]
    fn metadata_keeps_only_shipped_library_and_binary_targets() {
        let package = serde_json::json!({
            "id": "path+file:///checkout/crate#crate@1.0.0",
            "name": "first-party",
            "version": "1.0.0",
            "manifest_path": "/checkout/crate/Cargo.toml",
            "source": null,
            "targets": [
                {"src_path": "/checkout/crate/src/lib.rs", "kind": ["lib"]},
                {"src_path": "/checkout/crate/src/main.rs", "kind": ["bin"]},
                {"src_path": "/checkout/crate/build.rs", "kind": ["custom-build"]},
                {"src_path": "/checkout/crate/tests/fixture.rs", "kind": ["test"]},
                {"src_path": "/checkout/crate/examples/example.rs", "kind": ["example"]}
            ]
        });
        let package = MetaPackage::read(&package, &BTreeSet::new()).expect("metadata package");
        assert_eq!(
            package
                .targets
                .iter()
                .map(|target| target.path.as_path())
                .collect::<Vec<_>>(),
            vec![
                Path::new("/checkout/crate/src/lib.rs"),
                Path::new("/checkout/crate/src/main.rs"),
                Path::new("/checkout/crate/build.rs"),
            ]
        );
        assert_eq!(
            package
                .targets
                .iter()
                .map(|target| target.requires_forbid)
                .collect::<Vec<_>>(),
            vec![true, true, false]
        );
    }
}
