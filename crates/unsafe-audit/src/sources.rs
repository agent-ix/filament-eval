//! First-party lint and shipped-source checks.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Item, Lit, Meta, Token};

use crate::Finding;

/// A Cargo target root included in the shipped-source audit.
#[derive(Clone, Debug)]
pub(crate) struct SourceTarget {
    pub(crate) path: PathBuf,
    pub(crate) requires_forbid: bool,
}

/// A first-party package's manifest and shipped targets.
#[derive(Clone, Debug)]
pub(crate) struct FirstPartyCrate {
    pub(crate) name: String,
    pub(crate) manifest_path: PathBuf,
    pub(crate) workspace_manifest: PathBuf,
    pub(crate) targets: Vec<SourceTarget>,
}

/// Check first-party forbid declarations and parse every shipped source tree.
#[implements("NFR-016-AC-2", "NFR-016-AC-3", "NFR-016-M-2")]
pub(crate) fn audit_first_party(packages: &[FirstPartyCrate]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for package in packages {
        let manifest = match read_toml(&package.manifest_path) {
            Ok(value) => value,
            Err(detail) => {
                findings.push(Finding::new(
                    "unscanned",
                    &package.name,
                    format!(
                        "cannot read manifest {}: {detail}",
                        package.manifest_path.display()
                    ),
                ));
                continue;
            }
        };
        let workspace_manifest = if package.manifest_path == package.workspace_manifest {
            None
        } else {
            match read_toml(&package.workspace_manifest) {
                Ok(value) => Some(value),
                Err(detail) => {
                    findings.push(Finding::new(
                        "unscanned",
                        &package.name,
                        format!("cannot read workspace manifest: {detail}"),
                    ));
                    None
                }
            }
        };
        let package_forbids =
            package_forbids(&manifest, workspace_manifest.as_ref().or(Some(&manifest)));
        let mut missing_forbid = false;
        let mut scanner = SourceScanner::default();
        for target in &package.targets {
            let root_forbids = match scanner.scan_file(&target.path) {
                Ok(value) => value,
                Err(detail) => {
                    findings.push(Finding::new(
                        "unscanned",
                        &package.name,
                        format!("{}: {detail}", target.path.display()),
                    ));
                    false
                }
            };
            if target.requires_forbid && !package_forbids && !root_forbids {
                missing_forbid = true;
            }
        }
        if missing_forbid {
            findings.push(Finding::new(
                "first-party-not-forbidden",
                &package.name,
                "no library or binary target declares unsafe_code at level forbid",
            ));
        }
        for path in scanner.unsafe_files {
            findings.push(Finding::new(
                "first-party-unsafe",
                &package.name,
                path.display().to_string(),
            ));
        }
        for (path, detail) in scanner.errors {
            findings.push(Finding::new(
                "unscanned",
                &package.name,
                format!("{}: {detail}", path.display()),
            ));
        }
    }
    findings.sort_by(|left, right| {
        (left.kind, &left.package, &left.detail).cmp(&(right.kind, &right.package, &right.detail))
    });
    findings
}

#[implements("NFR-016-AC-2", "NFR-016-AC-3")]
fn read_toml(path: &Path) -> Result<toml::Value, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    toml::from_str(&text).map_err(|error| error.to_string())
}

#[implements("NFR-016-AC-2")]
fn package_forbids(manifest: &toml::Value, workspace: Option<&toml::Value>) -> bool {
    let package_lint = manifest
        .get("lints")
        .and_then(|lints| lints.get("rust"))
        .and_then(|rust| rust.get("unsafe_code"));
    if let Some(package_lint) = package_lint {
        return level_is_forbid(package_lint);
    }
    workspace_lints_enabled(manifest) && workspace.is_some_and(workspace_manifest_forbids)
}

#[implements("NFR-016-AC-2")]
fn workspace_lints_enabled(manifest: &toml::Value) -> bool {
    manifest
        .get("lints")
        .and_then(|lints| lints.get("workspace"))
        .and_then(toml::Value::as_bool)
        == Some(true)
}

#[implements("NFR-016-AC-2")]
fn workspace_manifest_forbids(manifest: &toml::Value) -> bool {
    manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("lints"))
        .and_then(|lints| lints.get("rust"))
        .and_then(|rust| rust.get("unsafe_code"))
        .is_some_and(level_is_forbid)
}

#[implements("NFR-016-AC-2")]
fn level_is_forbid(value: &toml::Value) -> bool {
    value.as_str() == Some("forbid")
        || value.get("level").and_then(toml::Value::as_str) == Some("forbid")
}

#[derive(Default)]
struct SourceScanner {
    visited: BTreeSet<PathBuf>,
    unsafe_files: BTreeSet<PathBuf>,
    errors: Vec<(PathBuf, String)>,
}

impl SourceScanner {
    #[implements("NFR-016-AC-3")]
    fn scan_file(&mut self, path: &Path) -> Result<bool, String> {
        let path = fs::canonicalize(path).map_err(|error| error.to_string())?;
        if !self.visited.insert(path.clone()) {
            return Ok(false);
        }
        let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let file = syn::parse_file(&text).map_err(|error| error.to_string())?;
        let root_forbids = file.attrs.iter().any(attribute_forbids);
        let module_dir = module_directory(&path);
        self.scan_items(&file.items, &path, &module_dir);
        Ok(root_forbids)
    }

    #[implements("NFR-016-AC-3")]
    fn scan_items(&mut self, items: &[Item], file_path: &Path, module_dir: &Path) {
        for item in items {
            if let Item::Mod(module) = item {
                if let Some((_, children)) = &module.content {
                    self.scan_items(
                        children,
                        file_path,
                        &module_dir.join(module.ident.to_string()),
                    );
                } else {
                    match resolve_module(module, module_dir) {
                        Ok(path) => {
                            if let Err(detail) = self.scan_file(&path) {
                                self.errors.push((path, detail));
                            }
                        }
                        Err(detail) => self.errors.push((file_path.to_path_buf(), detail)),
                    }
                }
                continue;
            }
            let mut visitor = UnsafeVisitor::default();
            visitor.visit_item(item);
            if visitor.unsafe_item {
                if let Ok(path) = fs::canonicalize(file_path) {
                    self.unsafe_files.insert(path);
                } else {
                    self.unsafe_files.insert(file_path.to_path_buf());
                }
            }
            for include in visitor.includes {
                if include.out_dir {
                    continue;
                }
                let path = if include.path.is_absolute() {
                    include.path
                } else {
                    file_path
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(include.path)
                };
                if let Err(detail) = self.scan_file(&path) {
                    self.errors.push((path, detail));
                }
            }
        }
    }
}

#[implements("NFR-016-AC-3")]
fn module_directory(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or_else(|| Path::new("."));
    let root_name = file
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| matches!(name, "lib.rs" | "main.rs" | "build.rs" | "mod.rs"));
    if root_name {
        parent.to_path_buf()
    } else {
        parent.join(file.file_stem().unwrap_or_default())
    }
}

#[implements("NFR-016-AC-3")]
fn resolve_module(module: &syn::ItemMod, base: &Path) -> Result<PathBuf, String> {
    if let Some(path) = module.attrs.iter().find_map(path_attribute) {
        return Ok(base.join(path));
    }
    let name = module.ident.to_string();
    let flat = base.join(format!("{name}.rs"));
    let nested = base.join(&name).join("mod.rs");
    match (flat.is_file(), nested.is_file()) {
        (true, false) | (true, true) => Ok(flat),
        (false, true) => Ok(nested),
        (false, false) => Err(format!(
            "module `{name}` has no resolved source file at {} or {}",
            flat.display(),
            nested.display()
        )),
    }
}

#[implements("NFR-016-AC-3")]
fn path_attribute(attribute: &Attribute) -> Option<PathBuf> {
    let Meta::NameValue(value) = &attribute.meta else {
        return None;
    };
    if !value.path.is_ident("path") {
        return None;
    }
    let syn::Expr::Lit(expression) = &value.value else {
        return None;
    };
    let Lit::Str(path) = &expression.lit else {
        return None;
    };
    Some(PathBuf::from(path.value()))
}

#[implements("NFR-016-AC-2")]
fn attribute_forbids(attribute: &Attribute) -> bool {
    if !attribute.path().is_ident("forbid") {
        return false;
    }
    let Meta::List(list) = &attribute.meta else {
        return false;
    };
    Punctuated::<syn::Path, Token![,]>::parse_terminated
        .parse2(list.tokens.clone())
        .is_ok_and(|paths| paths.iter().any(|path| path.is_ident("unsafe_code")))
}

#[derive(Default)]
struct UnsafeVisitor {
    unsafe_item: bool,
    includes: Vec<IncludedFile>,
}

struct IncludedFile {
    path: PathBuf,
    out_dir: bool,
}

impl<'ast> Visit<'ast> for UnsafeVisitor {
    #[implements("NFR-016-AC-3")]
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.unsafe_item |= item.sig.unsafety.is_some();
        visit::visit_item_fn(self, item);
    }

    #[implements("NFR-016-AC-3")]
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        self.unsafe_item |= item.unsafety.is_some();
        visit::visit_item_impl(self, item);
    }

    #[implements("NFR-016-AC-3")]
    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.unsafe_item |= item.unsafety.is_some();
        visit::visit_item_trait(self, item);
    }

    #[implements("NFR-016-AC-3")]
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.unsafe_item |= item.sig.unsafety.is_some();
        visit::visit_impl_item_fn(self, item);
    }

    #[implements("NFR-016-AC-3")]
    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        self.unsafe_item |= item.sig.unsafety.is_some();
        visit::visit_trait_item_fn(self, item);
    }

    #[implements("NFR-016-AC-3")]
    fn visit_expr_unsafe(&mut self, expression: &'ast syn::ExprUnsafe) {
        self.unsafe_item = true;
        visit::visit_expr_unsafe(self, expression);
    }

    #[implements("NFR-016-AC-3")]
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("include") {
            if include_uses_out_dir(mac) {
                self.includes.push(IncludedFile {
                    path: PathBuf::new(),
                    out_dir: true,
                });
            } else if let Ok(path) = syn::parse2::<syn::LitStr>(mac.tokens.clone()) {
                self.includes.push(IncludedFile {
                    path: PathBuf::from(path.value()),
                    out_dir: false,
                });
            } else {
                self.includes.push(IncludedFile {
                    path: PathBuf::new(),
                    out_dir: false,
                });
            }
        }
        visit::visit_macro(self, mac);
    }
}

#[implements("NFR-016-AC-3")]
fn include_uses_out_dir(mac: &syn::Macro) -> bool {
    let Ok(expression) = syn::parse2::<syn::Expr>(mac.tokens.clone()) else {
        return false;
    };
    let mut visitor = OutDirVisitor::default();
    visitor.visit_expr(&expression);
    visitor.found
}

#[derive(Default)]
struct OutDirVisitor {
    found: bool,
}

impl<'ast> Visit<'ast> for OutDirVisitor {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("env")
            && syn::parse2::<syn::LitStr>(mac.tokens.clone())
                .is_ok_and(|name| name.value() == "OUT_DIR")
        {
            self.found = true;
        }
        let parser = Punctuated::<syn::Expr, Token![,]>::parse_terminated;
        if let Ok(expressions) = parser.parse2(mac.tokens.clone()) {
            for expression in &expressions {
                self.visit_expr(expression);
            }
        }
    }
}
