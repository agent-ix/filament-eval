//! Integration tests for the unsafe-audit Make gate.
#![cfg(unix)]

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use ix_trace_rs::trace;

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new(label: &str) -> Self {
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!(
            "unsafe-audit-gate-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("fixture root");
        Self(root)
    }

    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_repository(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("copy destination");
    for entry in fs::read_dir(source).expect("read repository directory") {
        let entry = entry.expect("repository entry");
        let name = entry.file_name();
        if matches!(name.to_str(), Some(".git" | ".tools" | "target")) {
            continue;
        }
        let source_path = entry.path();
        let destination_path = destination.join(name);
        let kind = entry.file_type().expect("repository entry type");
        if kind.is_dir() {
            copy_repository(&source_path, &destination_path);
        } else if kind.is_file() {
            fs::copy(source_path, destination_path).expect("copy repository file");
        }
    }
}

fn executable_in_path(name: &str) -> PathBuf {
    env::split_paths(&env::var_os("PATH").expect("PATH"))
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("{name} is not available in PATH"))
}

fn fake_cargo(fixture: &Fixture) -> PathBuf {
    let bin_dir = fixture.root().join("test-bin");
    fs::create_dir_all(&bin_dir).expect("test bin directory");
    let shim = bin_dir.join("cargo");
    fs::write(
        &shim,
        "#!/bin/sh\ncase \"$1\" in\n  run) shift; exec \"$UNSAFE_AUDIT_BIN\" \"$@\" ;;\n  geiger)\n    if [ \"$UNSAFE_AUDIT_GEIGER_MODE\" = missing ]; then\n      echo \"error: no such command: geiger\" >&2\n      exit 101\n    fi\n    printf '%s\\n' '{\"packages\":[],\"packages_without_metrics\":[],\"used_but_not_scanned_files\":[]}'\n    ;;\n  *) exec \"$UNSAFE_AUDIT_REAL_CARGO\" \"$@\" ;;\nesac\n",
    )
    .expect("write cargo shim");
    let mut permissions = fs::metadata(&shim).expect("shim metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&shim, permissions).expect("make shim executable");
    shim
}

fn run_make_gate(root: &Path, shim: &Path, missing_geiger: bool) -> Output {
    let path = env::var_os("PATH").expect("PATH");
    let path = env::join_paths(
        std::iter::once(shim.parent().expect("shim directory").to_path_buf())
            .chain(env::split_paths(&path)),
    )
    .expect("joined PATH");
    Command::new(executable_in_path("make"))
        .arg("audit-unsafe")
        .arg(format!("CARGO={}", shim.display()))
        .current_dir(root)
        .env("PATH", path)
        .env("UNSAFE_AUDIT_BIN", env!("CARGO_BIN_EXE_unsafe-audit"))
        .env("UNSAFE_AUDIT_REAL_CARGO", executable_in_path("cargo"))
        .env(
            "UNSAFE_AUDIT_GEIGER_MODE",
            if missing_geiger { "missing" } else { "report" },
        )
        .output()
        .expect("run make audit-unsafe")
}

fn scratch_repository(label: &str) -> Fixture {
    let fixture = Fixture::new(label);
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("repository root");
    copy_repository(source, fixture.root());
    fixture
}

#[trace("TC-1131", "NFR-016-AC-3", "NFR-016-M-2")]
#[test]
fn make_gate_rejects_cfg_disabled_unsafe_probe_in_scratch_copy() {
    let fixture = scratch_repository("cfg-probe");
    let lib = fixture.root().join("crates/filament-eval/src/lib.rs");
    let mut contents = fs::read_to_string(&lib).expect("evaluator lib");
    contents.push_str("\n#[cfg(any())]\nmod probe;\n");
    fs::write(lib, contents).expect("add cfg-disabled probe module");
    fs::write(
        fixture.root().join("crates/filament-eval/src/probe.rs"),
        "pub fn probe() { unsafe {} }\n",
    )
    .expect("write unsafe probe module");

    let shim = fake_cargo(&fixture);
    let output = run_make_gate(fixture.root(), &shim, false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "gate unexpectedly passed: {output:?}"
    );
    assert!(
        stderr.contains("first-party-unsafe filament-eval"),
        "{stderr}"
    );
    assert!(stderr.contains("probe.rs"), "{stderr}");
}

#[trace("TC-1130", "NFR-016-AC-8", "NFR-016-M-2")]
#[test]
fn make_gate_fails_with_install_instructions_when_cargo_geiger_is_missing() {
    let fixture = scratch_repository("missing-geiger");
    let shim = fake_cargo(&fixture);
    let output = run_make_gate(fixture.root(), &shim, true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "gate unexpectedly passed: {output:?}"
    );
    assert!(stderr.contains("cargo-geiger is required"), "{stderr}");
    assert!(
        stderr.contains("cargo install --locked cargo-geiger"),
        "{stderr}"
    );
}
