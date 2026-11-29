//! Checker for NFR-016's evaluator dependency closure and unsafe inventory.

mod inventory;
mod runner;
mod sources;

use ix_trace_rs::implements;
use std::path::Path;

#[cfg(test)]
use inventory::package_keys_match;
pub(crate) use inventory::{audit_inventory, parse_scan_report, parse_tree};
pub(crate) use sources::{audit_first_party, FirstPartyCrate, SourceTarget};

/// A Cargo package identity as represented by the closure and scan reports.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct PackageKey {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) source: Option<String>,
}

/// A package in Cargo's locked evaluator closure.
#[derive(Clone, Debug)]
pub(crate) struct ClosurePackage {
    pub(crate) key: PackageKey,
    pub(crate) first_party: bool,
}

/// Unsafe presence recorded by cargo-geiger for one package.
#[derive(Clone, Debug)]
pub(crate) struct ScanPackage {
    pub(crate) key: PackageKey,
    pub(crate) has_unsafe: bool,
}

/// The cargo-geiger report sections consumed by NFR-016.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScanReport {
    pub(crate) packages: Vec<ScanPackage>,
    pub(crate) packages_without_metrics: Vec<PackageKey>,
    pub(crate) used_but_not_scanned_files: Vec<std::path::PathBuf>,
}

/// One actionable checker finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Finding {
    pub(crate) kind: &'static str,
    pub(crate) package: String,
    pub(crate) detail: String,
}

/// Run NFR-016 from the filament-eval workspace root.
#[implements("NFR-016-AC-1", "NFR-016-AC-8", "NFR-016-M-1")]
pub fn run(root: &Path) -> Result<(), String> {
    runner::run(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(label: &str) -> Self {
            let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("unsafe-audit-{label}-{}-{id}", std::process::id()));
            fs::create_dir_all(&path).expect("fixture directory");
            Self(path)
        }

        fn write(&self, relative: &str, contents: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("parent directory")).expect("parent");
            fs::write(&path, contents).expect("fixture source");
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn key(name: &str) -> PackageKey {
        PackageKey {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            source: None,
        }
    }

    #[trace("TC-1131", "NFR-016-AC-1", "NFR-016-M-2")]
    #[test]
    fn cargo_tree_sources_match_cargo_metadata_source_forms() {
        let rows = parse_tree(
            "0filament-eval v0.1.6\n1serde v1.0.228 (registry+https://github.com/rust-lang/crates.io-index)\n2filament-exact v0.3.0 (https://github.com/agent-ix/filament-exact?rev=55faa981#55faa981)\n",
        )
        .expect("depth-prefixed rows");
        assert!(package_keys_match(
            &rows[1].key,
            &PackageKey {
                name: "serde".to_owned(),
                version: "1.0.228".to_owned(),
                source: Some("registry:https://github.com/rust-lang/crates.io-index".to_owned()),
            }
        ));
        assert!(package_keys_match(
            &rows[2].key,
            &PackageKey {
                name: "filament-exact".to_owned(),
                version: "0.3.0".to_owned(),
                source: Some("git:https://github.com/agent-ix/filament-exact#55faa981".to_owned()),
            }
        ));
        assert!(package_keys_match(
            &PackageKey {
                name: "filament-eval".to_owned(),
                version: "0.1.6".to_owned(),
                source: Some("path:file:///repo/crates/filament-eval%230.1.".to_owned(),),
            },
            &PackageKey {
                name: "filament-eval".to_owned(),
                version: "0.1.6".to_owned(),
                source: Some("path:/repo/crates/filament-eval".to_owned(),),
            }
        ));
    }

    #[trace("TC-1131", "NFR-016-AC-1", "NFR-016-AC-7", "NFR-016-M-2")]
    #[test]
    fn cargo_geiger_report_package_ids_and_counts_are_read() {
        let report = r#"{
            "packages": [{
                "package": {"id": {
                    "name": "serde",
                    "version": "1.0.228",
                    "source": {"Registry": {
                        "name": "crates-io",
                        "url": "https://github.com/rust-lang/crates.io-index"
                    }}
                }},
                "unsafety": {
                    "used": {
                        "functions": {"safe": 2, "unsafe_": 1},
                        "exprs": {"safe": 0, "unsafe_": 0},
                        "item_impls": {"safe": 0, "unsafe_": 0},
                        "item_traits": {"safe": 0, "unsafe_": 0},
                        "methods": {"safe": 0, "unsafe_": 0}
                    },
                    "unused": {
                        "functions": {"safe": 0, "unsafe_": 0},
                        "exprs": {"safe": 0, "unsafe_": 0},
                        "item_impls": {"safe": 0, "unsafe_": 0},
                        "item_traits": {"safe": 0, "unsafe_": 0},
                        "methods": {"safe": 0, "unsafe_": 0}
                    },
                    "forbids_unsafe": false
                }
            }],
            "packages_without_metrics": [],
            "used_but_not_scanned_files": []
        }"#;
        let parsed = parse_scan_report(report).expect("cargo-geiger JSON");
        assert_eq!(parsed.packages.len(), 1);
        assert!(parsed.packages[0].has_unsafe);
        assert_eq!(
            parsed.packages[0].key.source.as_deref(),
            Some("registry:https://github.com/rust-lang/crates.io-index")
        );
        assert!(parsed.packages_without_metrics.is_empty());
        assert!(parsed.used_but_not_scanned_files.is_empty());
    }

    #[trace("TC-1131", "NFR-016-AC-1", "NFR-016-AC-7", "NFR-016-M-2")]
    #[test]
    fn cargo_geiger_missing_or_incomplete_metrics_fail_closed() {
        let valid_counts = r#"{
            "functions": {"safe": 0, "unsafe_": 0},
            "exprs": {"safe": 0, "unsafe_": 0},
            "item_impls": {"safe": 0, "unsafe_": 0},
            "item_traits": {"safe": 0, "unsafe_": 0},
            "methods": {"safe": 0, "unsafe_": 0}
        }"#;
        let valid = format!(
            r#"{{"packages":[{{"package":{{"id":{{"name":"pkg","version":"1.0.0","source":null}}}},"unsafety":{{"used":{valid_counts},"unused":{valid_counts},"forbids_unsafe":false}}}}],"packages_without_metrics":[],"used_but_not_scanned_files":[]}}"#
        );
        assert!(parse_scan_report(&valid).is_ok());

        let missing_unsafety = r#"{
            "packages": [{
                "package": {"id": {"name": "pkg", "version": "1.0.0", "source": null}}
            }],
            "packages_without_metrics": [],
            "used_but_not_scanned_files": []
        }"#;
        assert!(parse_scan_report(missing_unsafety).is_err());

        let invalid_metrics = [
            r#"null"#,
            r#"{"used":{},"unused":{},"forbids_unsafe":false}"#,
            r#"{"used":{"functions":{"safe":0}},"unused":{},"forbids_unsafe":false}"#,
            r#"{"used":{"functions":{"safe":0,"unsafe_":0}},"unused":{},"forbids_unsafe":false}"#,
            r#"{"used":{},"unused":{},"forbids_unsafe":"false"}"#,
        ];
        for metrics in invalid_metrics {
            let report = format!(
                r#"{{"packages":[{{"package":{{"id":{{"name":"pkg","version":"1.0.0","source":null}}}},"unsafety":{metrics}}}],"packages_without_metrics":[],"used_but_not_scanned_files":[]}}"#
            );
            assert!(
                parse_scan_report(&report).is_err(),
                "incomplete metrics accepted: {metrics}"
            );
        }
    }

    fn closure(name: &str, first_party: bool) -> ClosurePackage {
        ClosurePackage {
            key: key(name),
            first_party,
        }
    }

    fn scan(name: &str, has_unsafe: bool) -> ScanPackage {
        ScanPackage {
            key: key(name),
            has_unsafe,
        }
    }

    fn inventory_entry(name: &str) -> String {
        format!(
            "[[crate]]\nname = \"{name}\"\npurpose = \"uses unsafe memory operations\"\nacceptance = \"the evaluator uses the audited dependency behind a safe interface\"\n"
        )
    }

    fn first_party_fixture(
        fixture: &Fixture,
        name: &str,
        manifest: &str,
        workspace_manifest: &str,
        files: &[(&str, &str)],
    ) -> FirstPartyCrate {
        let (manifest_path, package_dir) = if workspace_manifest == "<same>" {
            let manifest_path = fixture.write(&format!("{name}/Cargo.toml"), manifest);
            (manifest_path, name.to_owned())
        } else {
            fixture.write(&format!("{name}/Cargo.toml"), workspace_manifest);
            let package_dir = format!("{name}/crate");
            let manifest_path = fixture.write(&format!("{package_dir}/Cargo.toml"), manifest);
            (manifest_path, package_dir)
        };
        let workspace_path = runner::find_workspace_manifest(&manifest_path);
        let mut targets = Vec::new();
        for (relative, source) in files {
            let path = fixture.write(&format!("{package_dir}/{relative}"), source);
            if !relative.starts_with("tests/") {
                targets.push(SourceTarget {
                    path,
                    requires_forbid: relative.ends_with("lib.rs") || relative.ends_with("main.rs"),
                });
            }
        }
        FirstPartyCrate {
            name: name.to_owned(),
            manifest_path,
            workspace_manifest: workspace_path,
            targets,
        }
    }

    #[trace("TC-1131", "NFR-016-AC-4", "NFR-016-M-2")]
    #[test]
    fn unsafe_third_party_requires_exactly_one_inventory_entry() {
        let closure = [
            closure("filament-eval", true),
            closure("third-party", false),
        ];
        let scan = ScanReport {
            packages: vec![scan("filament-eval", false), scan("third-party", true)],
            ..ScanReport::default()
        };
        let reachers = BTreeMap::from([(
            "third-party".to_owned(),
            BTreeSet::from(["filament-eval".to_owned()]),
        )]);
        let findings = audit_inventory(&closure, &scan, &reachers, "");
        assert!(findings.iter().any(|finding| {
            finding.kind == "unlisted-unsafe"
                && finding.package == "third-party"
                && finding.detail.contains("filament-eval")
        }));
        let listed = audit_inventory(&closure, &scan, &reachers, &inventory_entry("third-party"));
        assert!(
            listed.is_empty(),
            "a complete entry clears the finding: {listed:?}"
        );
    }

    #[trace("TC-1131", "NFR-016-AC-2", "NFR-016-M-2")]
    #[test]
    fn first_party_forbid_declarations_accept_only_the_specified_forms() {
        let fixture = Fixture::new("forbid");
        let plain = "[package]\nname='crate-a'\nversion='1.0.0'\n";
        let forbid_manifest =
            "[package]\nname='crate-a'\nversion='1.0.0'\n[lints.rust]\nunsafe_code='forbid'\n";
        let table_manifest = "[package]\nname='crate-a'\nversion='1.0.0'\n[lints.rust.unsafe_code]\nlevel='forbid'\npriority=1\n";
        let root = "pub fn safe() {}\n";
        let crates = vec![
            first_party_fixture(&fixture, "manifest", forbid_manifest, "<same>", &[("src/lib.rs", root)]),
            first_party_fixture(&fixture, "table", table_manifest, "<same>", &[("src/lib.rs", root)]),
            first_party_fixture(
                &fixture,
                "workspace",
                "[package]\nname='crate-a'\nversion='1.0.0'\n[lints]\nworkspace=true\n",
                "[workspace]\nmembers=[]\n[workspace.lints.rust]\nunsafe_code='forbid'\n",
                &[("src/lib.rs", root)],
            ),
            first_party_fixture(
                &fixture,
                "workspace-root-package",
                "[package]\nname='crate-a'\nversion='1.0.0'\n[lints]\nworkspace=true\n[workspace]\nmembers=[]\n[workspace.lints.rust]\nunsafe_code='forbid'\n",
                "<same>",
                &[("src/lib.rs", root)],
            ),
            first_party_fixture(&fixture, "root-attr", plain, "<same>", &[("src/lib.rs", "#![forbid(unsafe_code)]\npub fn safe() {}\n")]),
            first_party_fixture(
                &fixture,
                "workspace-without-forbid",
                "[package]\nname='crate-a'\nversion='1.0.0'\n[lints]\nworkspace=true\n",
                "[workspace]\nmembers=[]\n",
                &[("src/lib.rs", root)],
            ),
            first_party_fixture(
                &fixture,
                "workspace-overridden",
                "[package]\nname='crate-a'\nversion='1.0.0'\n[lints]\nworkspace=true\n[lints.rust]\nunsafe_code='deny'\n",
                "[workspace]\nmembers=[]\n[workspace.lints.rust]\nunsafe_code='forbid'\n",
                &[("src/lib.rs", root)],
            ),
            first_party_fixture(
                &fixture,
                "deny-only",
                "[package]\nname='crate-a'\nversion='1.0.0'\n[lints.rust]\nunsafe_code='deny'\n",
                "<same>",
                &[("src/lib.rs", root)],
            ),
            first_party_fixture(&fixture, "missing", plain, "<same>", &[("src/lib.rs", root)]),
        ];
        let findings = audit_first_party(&crates);
        let denied: BTreeSet<&str> = findings
            .iter()
            .filter(|finding| finding.kind == "first-party-not-forbidden")
            .map(|finding| finding.package.as_str())
            .collect();
        assert_eq!(
            denied,
            BTreeSet::from([
                "deny-only",
                "missing",
                "workspace-overridden",
                "workspace-without-forbid",
            ])
        );
    }

    #[trace("TC-1131", "NFR-016-AC-3", "NFR-016-M-2")]
    #[test]
    fn shipped_module_path_include_and_cfg_sources_are_scanned_but_test_files_are_not() {
        let fixture = Fixture::new("source-tree");
        let manifest =
            "[package]\nname='crate-a'\nversion='1.0.0'\n[lints.rust]\nunsafe_code='forbid'\n";
        let root = "#![forbid(unsafe_code)]\n#[cfg(any())] mod hidden;\n#[path=\"gen/raw.rs\"] mod raw;\nmod normal;\ninclude!(\"gen/table.rs\");\ninclude!(\"gen/OUT_DIR-manual.rs\");\ninclude!(concat!(env!(\"OUT_DIR\"), \"/generated.rs\"));\n";
        let crate_info = first_party_fixture(
            &fixture,
            "crate-a",
            manifest,
            "<same>",
            &[
                ("src/lib.rs", root),
                ("src/hidden.rs", "pub fn probe() { unsafe {} }\n"),
                ("src/gen/raw.rs", "pub unsafe fn raw() {}\n"),
                ("src/gen/table.rs", "pub fn table() { unsafe {} }\n"),
                ("build.rs", "unsafe fn build_probe() {}\n"),
                (
                    "src/gen/OUT_DIR-manual.rs",
                    "pub fn manual() { unsafe {} }\n",
                ),
                (
                    "src/normal.rs",
                    "pub struct Marker; unsafe impl Send for Marker {}\n",
                ),
                ("tests/ignored.rs", "pub fn ignored() { unsafe {} }\n"),
            ],
        );
        let findings = audit_first_party(&[crate_info]);
        let unsafe_files: BTreeSet<&str> = findings
            .iter()
            .filter(|finding| finding.kind == "first-party-unsafe")
            .filter_map(|finding| {
                assert_eq!(finding.package, "crate-a");
                Path::new(&finding.detail).file_name()?.to_str()
            })
            .collect();
        assert_eq!(
            unsafe_files,
            BTreeSet::from([
                "OUT_DIR-manual.rs",
                "hidden.rs",
                "build.rs",
                "normal.rs",
                "raw.rs",
                "table.rs",
            ])
        );
        assert!(!unsafe_files.contains("ignored.rs"));

        let missing = first_party_fixture(
            &fixture,
            "missing-module",
            manifest,
            "<same>",
            &[(
                "src/lib.rs",
                "#![forbid(unsafe_code)]\n#[path=\"absent.rs\"] mod missing;\n",
            )],
        );
        let findings = audit_first_party(&[missing]);
        assert!(findings.iter().any(|finding| {
            finding.kind == "unscanned"
                && finding.package == "missing-module"
                && finding.detail.contains("absent.rs")
        }));

        let unparsable = first_party_fixture(
            &fixture,
            "unparsable-source",
            manifest,
            "<same>",
            &[("src/lib.rs", "#![forbid(unsafe_code)]\npub fn {")],
        );
        let findings = audit_first_party(&[unparsable]);
        assert!(findings.iter().any(|finding| {
            finding.kind == "unscanned" && finding.package == "unparsable-source"
        }));
    }

    #[trace("TC-1131", "NFR-016-AC-5", "NFR-016-M-2")]
    #[test]
    fn stale_inventory_entries_fail_for_absent_or_safe_packages() {
        let closure = [closure("filament-eval", true), closure("safe-crate", false)];
        let scan = ScanReport {
            packages: vec![scan("filament-eval", false), scan("safe-crate", false)],
            ..ScanReport::default()
        };
        for name in ["absent-crate", "safe-crate"] {
            let findings =
                audit_inventory(&closure, &scan, &BTreeMap::new(), &inventory_entry(name));
            assert!(findings
                .iter()
                .any(|finding| { finding.kind == "stale-entry" && finding.package == name }));
        }
    }

    #[trace("TC-1131", "NFR-016-AC-6", "NFR-016-M-2")]
    #[test]
    fn malformed_inventory_shapes_are_rejected() {
        let closure = [
            closure("filament-eval", true),
            closure("third-party", false),
        ];
        let scan = ScanReport {
            packages: vec![scan("filament-eval", false), scan("third-party", true)],
            ..ScanReport::default()
        };
        let cases = [
            "[[crate]]\nname='third-party'\nversion='1'\npurpose='why'\nacceptance='ok'\n",
            "[[crate]]\nname='third-party'\nreached_through='filament-eval'\npurpose='why'\nacceptance='ok'\n",
            "[[crate]]\nname='third-party'\npurpose='why'\n",
            "[[crate]]\nname='third-party'\nacceptance='ok'\n",
            "[[crate]]\nname='third-party'\npurpose='why'\nacceptance=''\n",
            "[[crate]]\nname='third-party'\npurpose='why'\nacceptance='ok'\n[[crate]]\nname='third-party'\npurpose='why'\nacceptance='ok'\n",
            "[[crate]]\nname='z-crate'\npurpose='why'\nacceptance='ok'\n[[crate]]\nname='a-crate'\npurpose='why'\nacceptance='ok'\n",
            "[[crate]]\nname='filament-eval'\npurpose='why'\nacceptance='ok'\n",
        ];
        for inventory in cases {
            let findings = audit_inventory(&closure, &scan, &BTreeMap::new(), inventory);
            assert!(
                findings
                    .iter()
                    .any(|finding| finding.kind == "malformed-entry"),
                "{inventory}: {findings:?}"
            );
        }
    }

    #[trace("TC-1131", "NFR-016-AC-7", "NFR-016-M-2")]
    #[test]
    fn proc_macro_packages_are_outside_the_closure_and_unscanned_reports_fail() {
        let closure = [closure("filament-eval", true), closure("runtime", false)];
        let scan_report = ScanReport {
            packages: vec![
                scan("filament-eval", false),
                scan("runtime", false),
                scan("proc-macro", true),
                scan("proc-only-dependency", true),
            ],
            ..ScanReport::default()
        };
        assert!(audit_inventory(&closure, &scan_report, &BTreeMap::new(), "").is_empty());
        let stale = audit_inventory(
            &closure,
            &scan_report,
            &BTreeMap::new(),
            &inventory_entry("proc-macro"),
        );
        assert!(stale.iter().any(|finding| finding.kind == "stale-entry"));

        let missing_report = ScanReport {
            packages: vec![scan("filament-eval", false)],
            ..ScanReport::default()
        };
        assert!(
            audit_inventory(&closure, &missing_report, &BTreeMap::new(), "")
                .iter()
                .any(|finding| { finding.kind == "unscanned" && finding.package == "runtime" })
        );
        let without_metrics = ScanReport {
            packages: vec![scan("filament-eval", false), scan("runtime", false)],
            packages_without_metrics: vec![key("runtime")],
            used_but_not_scanned_files: vec![],
        };
        let findings = audit_inventory(&closure, &without_metrics, &BTreeMap::new(), "");
        assert!(findings
            .iter()
            .any(|finding| { finding.kind == "unscanned" && finding.package == "runtime" }));
        let build_output = ScanReport {
            packages: vec![scan("filament-eval", false), scan("runtime", false)],
            used_but_not_scanned_files: vec![PathBuf::from(
                "/tmp/target/debug/build/runtime-123/out/generated.rs",
            )],
            ..ScanReport::default()
        };
        assert!(audit_inventory(&closure, &build_output, &BTreeMap::new(), "").is_empty());
        let unscanned_source = ScanReport {
            packages: vec![scan("filament-eval", false), scan("runtime", false)],
            used_but_not_scanned_files: vec![PathBuf::from("src/unchecked.rs")],
            ..ScanReport::default()
        };
        assert!(
            audit_inventory(&closure, &unscanned_source, &BTreeMap::new(), "")
                .iter()
                .any(|finding| finding.kind == "unscanned" && finding.package == "cargo-geiger")
        );
        assert!(
            !audit_inventory(&closure, &scan_report, &BTreeMap::new(), "")
                .iter()
                .any(|finding| finding.package == "cargo-geiger")
        );
    }

    #[trace("TC-1130", "NFR-016-AC-8", "NFR-016-M-2")]
    #[test]
    fn missing_cargo_geiger_message_has_the_required_install_command() {
        let message = runner::missing_geiger_message("error: no such command: `geiger`");
        assert!(message.contains("cargo install --locked cargo-geiger"));
        assert!(message.contains("no such command"));
    }
}
