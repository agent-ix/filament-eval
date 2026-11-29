//! NFR-016 unsafe audit executable.

#![forbid(unsafe_code)]

use ix_trace_rs::implements;

#[implements("NFR-016-AC-1", "NFR-016-AC-8")]
fn main() {
    let root = std::env::current_dir().unwrap_or_else(|error| {
        eprintln!("unscanned unsafe-audit: cannot read current directory: {error}");
        std::process::exit(1);
    });
    if let Err(error) = unsafe_audit::run(&root) {
        if error != "audit findings" {
            eprintln!("unscanned unsafe-audit: {error}");
        }
        std::process::exit(1);
    }
}
