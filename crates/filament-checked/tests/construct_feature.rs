// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-4's default-feature constructor boundary.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use ix_trace_rs::trace;

#[cfg(not(feature = "construct"))]
#[test]
#[trace("FR-400-AC-4")]
#[allow(
    clippy::assertions_on_constants,
    reason = "assert the selected feature configuration"
)]
fn default_features_leave_checked_constructors_disabled() {
    assert!(
        !cfg!(feature = "construct"),
        "default features must not enable checked-term construction"
    );
}

/// The checked crate must not expose the checker-owned derivation vocabulary,
/// derivation methods on its declaration key, or the model refusal cause.
#[trace(
    "FR-400-AC-18",
    "FR-400-AC-19",
    "FR-400-AC-20",
    "FR-400-AC-21",
    "FR-400-AC-22",
    "FR-400-AC-23"
)]
#[test]
fn checker_owned_derivation_api_is_not_public_from_filament_checked() {
    let absent_types = [
        (
            "FR-400-AC-18",
            "EffectiveDeclarationPreimage",
            &["", "key", "node", "integer_division"][..],
        ),
        (
            "FR-400-AC-19",
            "Fact",
            &["", "key", "node", "integer_division"][..],
        ),
        (
            "FR-400-AC-20",
            "RuleRef",
            &["", "key", "node", "integer_division"][..],
        ),
        (
            "FR-400-AC-23",
            "ModelRefusalCause",
            &["", "key", "node", "integer_division"][..],
        ),
    ];

    for (criterion, item, modules) in absent_types {
        for module in modules {
            let path = if module.is_empty() {
                format!("filament_checked::{item}")
            } else {
                format!("filament_checked::{module}::{item}")
            };
            let source = format!("use {path};\nfn probe(_: Option<{item}>) {{}}\n");
            let probe = format!("{criterion}-{module}");
            assert_unavailable_from_external_crate(
                &probe,
                &source,
                item,
                "E0432",
                "unresolved import",
            );
        }
    }

    let absent_methods = [
        (
            "FR-400-AC-21",
            "identity",
            "use filament_checked::key::DeclarationKey;\nfn main() { let key = DeclarationKey { package: String::new(), node: String::new() }; let _ = key.identity(); }\n",
        ),
        (
            "FR-400-AC-22",
            "validate_derivation",
            "use filament_checked::key::DeclarationKey;\nfn main() { let key = DeclarationKey { package: String::new(), node: String::new() }; let _ = key.validate_derivation(); }\n",
        ),
    ];

    for (criterion, method, source) in absent_methods {
        assert_unavailable_from_external_crate(
            criterion,
            source,
            method,
            "E0599",
            "no method named",
        );
    }
    assert_no_model_refusal_cause_item_in_crate_source();
}

/// FR-400-AC-4 keeps checked expression names readable while reserving their
/// construction for the checker.
#[trace("FR-400-AC-4")]
#[test]
fn checked_expression_terms_are_readable_but_not_forgeable() {
    assert_compiles_from_external_crate(
        "FR-400-AC-4-visible-expression-terms",
        "use filament_checked::node::{CheckedBody, Node};\nfn hold(body: CheckedBody, node: Node) -> (CheckedBody, Node) { (body, node) }\nfn main() {}\n",
    );

    assert_unavailable_from_external_crate(
        "FR-400-AC-4-checked-body-private-fields",
        "use filament_checked::node::CheckedBody;\nfn forge() -> CheckedBody { CheckedBody { nodes: vec![], identity: todo!() } }\nfn main() {}\n",
        "CheckedBody",
        "E0451",
        "private",
    );
    assert_unavailable_from_external_crate(
        "FR-400-AC-4-node-private-fields",
        "use filament_checked::node::Node;\nfn forge() -> Node { Node { kind: todo!(), value_type: todo!(), location: todo!() } }\nfn main() {}\n",
        "Node",
        "E0451",
        "private",
    );
}

/// FR-400-AC-4 exposes checked terminal records for reading but reserves their
/// construction for the checker.
#[cfg(feature = "construct")]
#[trace("FR-400-AC-4")]
#[test]
fn checked_terminal_records_are_readable_but_not_forgeable() {
    assert_compiles_from_external_crate(
        "FR-400-AC-4-checked-terminal-visible",
        "use filament_checked::model::terminal::{CheckedTerminal, TerminalDeclaration, CheckedTerminalPredicate};\nfn hold(terminal: &CheckedTerminal, declaration: &TerminalDeclaration, predicate: &CheckedTerminalPredicate) { let _ = (terminal, declaration, predicate); }\nfn main() {}\n",
    );

    assert_unavailable_from_external_crate(
        "FR-400-AC-4-checked-terminal-private-fields",
        "use filament_checked::model::terminal::CheckedTerminal;\nfn forge() -> CheckedTerminal { CheckedTerminal { model: String::new(), package: String::new(), name: None, declaration: todo!(), occurrence: None } }\nfn main() {}\n",
        "CheckedTerminal",
        "E0451",
        "private",
    );
}

/// FR-400-AC-4 exposes state-graph predicate records for reading while keeping
/// checked-record construction behind the checker feature.
#[cfg(feature = "construct")]
#[trace("FR-400-AC-4")]
#[test]
fn state_graph_predicate_records_are_readable_but_not_forgeable() {
    assert_compiles_from_external_crate(
        "FR-400-AC-4-state-graph-records-visible",
        "use filament_checked::model::state_graph::{CheckedPredicateBody, CheckedStatePredicate, OverParameter, PackagePredicate, StateGraphForm};\nfn hold(body: &CheckedPredicateBody, predicate: &CheckedStatePredicate, over: &OverParameter, package: &PackagePredicate, form: &StateGraphForm) { let _ = (body, predicate, over, package, form); }\nfn main() {}\n",
    );

    for (name, source) in [
        (
            "CheckedPredicateBody",
            "use filament_checked::model::state_graph::CheckedPredicateBody;\nfn forge() -> CheckedPredicateBody { CheckedPredicateBody { parameters: vec![], body: todo!(), slots: 0 } }\nfn main() {}\n",
        ),
        (
            "PackagePredicate",
            "use filament_checked::model::state_graph::PackagePredicate;\nfn forge() -> PackagePredicate { PackagePredicate { node: todo!(), slots: 0, binders: vec![], state_clause_owner: None, type_declaration_owner: None } }\nfn main() {}\n",
        ),
        (
            "CheckedStatePredicate",
            "use filament_checked::model::state_graph::CheckedStatePredicate;\nfn forge() -> CheckedStatePredicate { CheckedStatePredicate { kind: todo!() } }\nfn main() {}\n",
        ),
        (
            "StateGraphForm",
            "use filament_checked::model::state_graph::StateGraphForm;\nfn forge() -> StateGraphForm { StateGraphForm { kind: todo!() } }\nfn main() {}\n",
        ),
        (
            "OverParameter",
            "use filament_checked::model::state_graph::OverParameter;\nfn forge() -> OverParameter { OverParameter { name: String::new(), object: todo!() } }\nfn main() {}\n",
        ),
    ] {
        assert_unavailable_from_external_crate(
            "FR-400-AC-4-state-graph-private-fields",
            source,
            name,
            "E0451",
            "private",
        );
    }
}

#[cfg(feature = "construct")]
#[trace("FR-400-AC-7")]
#[test]
fn checked_body_reader_preserves_local_frame_requirements() {
    use filament_checked::{construct, NodeKind};
    use filament_exact::ValueType;
    use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};

    let location = ExpressionLocation::root(ExpressionOwner::Expression);
    let local = construct::node(NodeKind::Local(2), ValueType::Integer, location.clone());
    let root = construct::node(
        NodeKind::Negate(construct::node_id(0)),
        ValueType::Integer,
        location,
    );
    let body = construct::checked_body(construct::body_identity(), vec![local, root])
        .expect("one node is a root");

    assert_eq!(body.frame_slots(0), 3);
    assert!(body.reads_local(2));
    assert!(!body.reads_local(1));
    let root = body.root();
    assert_eq!(root.id().index(), 1);
    assert_eq!(root.children().len(), 1);
    assert!(matches!(
        root.at(construct::node_id(0)).kind(),
        NodeKind::Local(2)
    ));

    let mut visited = Vec::new();
    root.try_for_each_child(&mut |child| {
        visited.push(child.id().index());
        Ok::<(), core::convert::Infallible>(())
    })
    .expect("infallible visitor");
    assert_eq!(visited, vec![0]);
}

/// The body identity can be read anywhere, and neither minted nor forged
/// outside the checker.
#[cfg(not(feature = "construct"))]
#[trace("FR-400-AC-26")]
#[test]
fn body_identity_is_read_only_without_construct() {
    assert_compiles_from_external_crate(
        "FR-400-AC-26-identity-read",
        "use filament_checked::{BodyIdentity, CheckedBody};\nfn read(body: &CheckedBody) -> &BodyIdentity { body.identity() }\nfn main() {}\n",
    );
    assert_unavailable_from_external_crate(
        "FR-400-AC-26-construct-module",
        "fn main() { let _ = filament_checked::construct::body_identity(); }\n",
        "construct",
        "E0433",
        "construct",
    );
    assert_unavailable_from_external_crate(
        "FR-400-AC-26-private-mint",
        "fn main() { let _ = filament_checked::BodyIdentity::mint(); }\n",
        "mint",
        "E0599",
        "mint",
    );
}

/// The token has no ordering and no hash.
#[trace("FR-400-AC-27")]
#[test]
fn body_identity_has_no_order_or_hash() {
    for (probe, bound) in [
        ("partial-ord", "PartialOrd"),
        ("ord", "Ord"),
        ("hash", "std::hash::Hash"),
    ] {
        assert_unavailable_from_external_crate(
            &format!("FR-400-AC-27-{probe}"),
            &format!("fn require<T: {bound}>() {{}}\nfn main() {{ require::<filament_checked::BodyIdentity>(); }}\n"),
            "BodyIdentity",
            "E0277",
            "BodyIdentity",
        );
    }
}

/// The token's field is out of reach.
#[trace("FR-400-AC-58")]
#[test]
fn the_body_identity_field_is_private() {
    assert_unavailable_from_external_crate(
        "FR-400-AC-58-private-token",
        "fn read(value: &filament_checked::BodyIdentity) { let _ = &value.0; }\nfn main() {}\n",
        "BodyIdentity",
        "E0616",
        "private",
    );
}

/// The lookup key orders a map and gives out nothing else.
#[trace("FR-400-AC-59")]
#[test]
fn the_body_lookup_key_orders_a_map_and_hides_its_field() {
    assert_compiles_from_external_crate(
        "FR-400-AC-59-lookup-key-orders",
        "use filament_checked::{BodyIdentity, BodyLookupKey};\nfn map(token: &BodyIdentity) -> std::collections::BTreeMap<BodyLookupKey, ()> { [(token.lookup_key(), ())].into() }\nfn main() {}\n",
    );
    assert_unavailable_from_external_crate(
        "FR-400-AC-59-private-key",
        "fn read(value: &filament_checked::BodyLookupKey) { let _ = &value.0; }\nfn main() {}\n",
        "BodyLookupKey",
        "E0616",
        "private",
    );
}

/// A constructed body keeps the identity it was constructed with.
#[trace("FR-400-AC-60")]
#[test]
fn a_body_identity_cannot_be_replaced() {
    assert_unavailable_from_external_crate(
        "FR-400-AC-60-write-field",
        "use filament_checked::{BodyIdentity, CheckedBody};\nfn write(body: &mut CheckedBody, token: BodyIdentity) { body.identity = token; }\nfn main() {}\n",
        "identity",
        "E0616",
        "private",
    );
    assert_unavailable_from_external_crate(
        "FR-400-AC-60-assign-through-reference",
        "use filament_checked::{BodyIdentity, CheckedBody};\nfn write(body: &mut CheckedBody, token: BodyIdentity) { *body.identity() = token; }\nfn main() {}\n",
        "identity",
        "E0594",
        "cannot assign",
    );
}

fn assert_unavailable_from_external_crate(
    criterion: &str,
    source: &str,
    absent_item: &str,
    expected_code: &str,
    expected_message: &str,
) {
    let output = compile_from_external_crate(criterion, source);

    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "{criterion}: {absent_item} unexpectedly compiled from an external crate"
    );
    assert!(
        diagnostics.contains(&format!("error[{expected_code}]")),
        "{criterion}: expected {expected_code} for {absent_item}: {diagnostics}"
    );
    assert!(
        diagnostics.contains(expected_message) && diagnostics.contains(absent_item),
        "{criterion}: expected `{expected_message}` naming {absent_item}: {diagnostics}"
    );
}

fn assert_compiles_from_external_crate(criterion: &str, source: &str) {
    let output = compile_from_external_crate(criterion, source);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{criterion}: expected the public checked-term names to compile: {diagnostics}"
    );
}

fn compile_from_external_crate(criterion: &str, source: &str) -> std::process::Output {
    let test_executable = std::env::current_exe().expect("integration test executable path");
    let test_directory = test_executable
        .parent()
        .expect("integration test executable has a parent directory");
    let target_profile = test_directory
        .ancestors()
        .find(|directory| directory.join("build").is_dir())
        .expect("integration test executable is inside a Cargo target profile");
    let mut artifact_directories = vec![target_profile.join("deps")];
    if let Ok(packages) = fs::read_dir(target_profile.join("build")) {
        for package in packages.filter_map(Result::ok) {
            if let Ok(builds) = fs::read_dir(package.path()) {
                artifact_directories.extend(
                    builds
                        .filter_map(Result::ok)
                        .map(|entry| entry.path().join("out"))
                        .filter(|directory| directory.is_dir()),
                );
            }
        }
    }
    let checked_library = artifact_directories
        .iter()
        .cloned()
        .filter_map(|directory| fs::read_dir(directory).ok())
        .flat_map(|entries| entries.filter_map(Result::ok).map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("libfilament_checked-") && name.ends_with(".rlib")
                })
        })
        .filter_map(|path| {
            path.metadata()
                .ok()?
                .modified()
                .ok()
                .map(|modified| (modified, path))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
        .expect("Cargo built filament-checked as an rlib");
    let dependencies = target_profile.join("deps");

    let probe_files = CompileFailProbeFiles::new(criterion);
    fs::write(&probe_files.source, source).expect("write compile-fail source");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(rustc)
        .arg("--edition=2021")
        .arg("--crate-type=bin")
        .arg(&probe_files.source)
        .arg("-L")
        .arg(format!("dependency={}", dependencies.display()))
        .args(artifact_directories.iter().skip(1).flat_map(|directory| {
            [
                "-L".to_owned(),
                format!("dependency={}", directory.display()),
            ]
        }))
        .arg("--extern")
        .arg(format!("filament_checked={}", checked_library.display()))
        .arg("-o")
        .arg(&probe_files.output)
        .output()
        .expect("run rustc for public-surface probe");
    drop(probe_files);
    output
}

struct CompileFailProbeFiles {
    source: PathBuf,
    output: PathBuf,
}

impl CompileFailProbeFiles {
    fn new(criterion: &str) -> Self {
        let safe_criterion = criterion.replace('-', "_");
        let source = std::env::temp_dir().join(format!(
            "filament_checked_{safe_criterion}_{}.rs",
            std::process::id()
        ));
        let output = source.with_extension("output");
        Self { source, output }
    }
}

impl Drop for CompileFailProbeFiles {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.source);
        let _ = fs::remove_file(&self.output);
    }
}

fn assert_no_model_refusal_cause_item_in_crate_source() {
    let source_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![source_root];

    while let Some(path) = pending.pop() {
        for entry in fs::read_dir(path).expect("read filament-checked source directory") {
            let entry = entry.expect("read filament-checked source entry");
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = fs::read_to_string(&path).expect("read Rust source");
                assert!(
                    !source.contains("ModelRefusalCause"),
                    "FR-400-AC-23: public crate source names ModelRefusalCause in {}",
                    path.display()
                );
            }
        }
    }
}
