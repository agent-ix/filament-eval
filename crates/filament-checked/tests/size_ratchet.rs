//! Workspace-wide function and file size ratchet acceptance gate.

use std::path::Path;

use ix_trace_rs::trace;

#[test]
#[ignore = "run by make size-ratchet"]
#[trace("QSL-4424")]
fn workspace_size_ratchets_hold() {
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = crate_root.join("../..");
    let report = arch_lint::size_ratchet::run_with_baseline(
        &workspace_root,
        include_str!("../../../spec/architecture/size-ratchet.baseline"),
        14872292151586494069,
        15007246566335977800,
    );
    assert!(report.is_ok(), "{}", report.unwrap_err());
}
