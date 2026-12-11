//! Local Rust AST structural gate, adapted from Briareus V1's `rust_structure.rs`.
//! Clippy computes actual cognitive complexity; this gate also limits nesting,
//! function length and arguments. Distinguishes production and test budgets.
use std::{
    collections::BTreeMap,
    env, fs, io,
    io::Write,
    path::{Path, PathBuf},
};
use syn::{
    BinOp, Block, ExprBinary, ExprForLoop, ExprIf, ExprLoop, ExprMatch, ExprWhile, ImplItemFn,
    ItemFn, ItemImpl, ItemMod, Signature, TraitItemFn,
    visit::{self, Visit},
};

#[derive(Clone, Copy, Default)]
struct Metrics {
    lines: usize,
    branches: usize,
    depth: usize,
    arguments: usize,
}

impl Metrics {
    const fn excess(self, testing: bool) -> bool {
        let (lines, branches, depth, arguments) = if testing {
            (160, 35, 5, 7)
        } else {
            (80, 20, 4, 7)
        };
        self.lines > lines
            || self.branches > branches
            || self.depth > depth
            || self.arguments > arguments
    }
}

#[derive(Default)]
struct BranchMeter {
    branches: usize,
    current_depth: usize,
    max_depth: usize,
}

impl BranchMeter {
    fn enter(&mut self) {
        self.branches += 1 + self.current_depth;
        self.current_depth += 1;
        self.max_depth = self.max_depth.max(self.current_depth);
    }
    const fn leave(&mut self) {
        self.current_depth -= 1;
    }
}

impl<'ast> Visit<'ast> for BranchMeter {
    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        self.enter();
        visit::visit_expr_if(self, node);
        self.leave();
    }
    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        self.enter();
        self.branches += node.arms.iter().filter(|arm| arm.guard.is_some()).count();
        visit::visit_expr_match(self, node);
        self.leave();
    }
    fn visit_expr_for_loop(&mut self, node: &'ast ExprForLoop) {
        self.enter();
        visit::visit_expr_for_loop(self, node);
        self.leave();
    }
    fn visit_expr_while(&mut self, node: &'ast ExprWhile) {
        self.enter();
        visit::visit_expr_while(self, node);
        self.leave();
    }
    fn visit_expr_loop(&mut self, node: &'ast ExprLoop) {
        self.enter();
        visit::visit_expr_loop(self, node);
        self.leave();
    }
    fn visit_expr_binary(&mut self, node: &'ast ExprBinary) {
        if matches!(node.op, BinOp::And(_) | BinOp::Or(_)) {
            self.branches += 1;
        }
        visit::visit_expr_binary(self, node);
    }
}

struct Collector<'a> {
    file: &'a str,
    scope: Vec<String>,
    test_scope: bool,
    occurrences: BTreeMap<String, usize>,
    findings: Vec<String>,
    total: usize,
}

impl Collector<'_> {
    fn record(&mut self, ident: &str, signature: &Signature, block: &Block) {
        self.total += 1;
        let mut branches = BranchMeter::default();
        branches.visit_block(block);
        let start = block.brace_token.span.open().start().line;
        let end = block.brace_token.span.close().end().line;
        let metrics = Metrics {
            lines: end.saturating_sub(start) + 1,
            branches: branches.branches,
            depth: branches.max_depth,
            arguments: signature.inputs.len(),
        };
        let test = self.test_scope || self.file.contains("/tests/");
        if metrics.excess(test) {
            let qualified = self
                .scope
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(ident))
                .collect::<Vec<_>>()
                .join("::");
            let seen = self.occurrences.entry(qualified.clone()).or_default();
            *seen += 1;
            self.findings.push(format!(
                "{}:{start} {qualified}#{seen}: lines={} branch-score={} depth={} args={} test={test}",
                self.file, metrics.lines, metrics.branches, metrics.depth, metrics.arguments
            ));
        }
    }
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.record(&node.sig.ident.to_string(), &node.sig, &node.block);
        visit::visit_item_fn(self, node);
    }
    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.record(&node.sig.ident.to_string(), &node.sig, &node.block);
        visit::visit_impl_item_fn(self, node);
    }
    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if let Some(body) = &node.default {
            self.record(&node.sig.ident.to_string(), &node.sig, body);
        }
        visit::visit_trait_item_fn(self, node);
    }
    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let name = match node.self_ty.as_ref() {
            syn::Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        };
        self.scope.push(name.unwrap_or_else(|| "impl".into()));
        visit::visit_item_impl(self, node);
        self.scope.pop();
    }
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let previous = self.test_scope;
        self.test_scope |= node.ident == "tests"
            || node.attrs.iter().any(|a| {
                a.path().is_ident("cfg")
                    && matches!(&a.meta, syn::Meta::List(list) if list.tokens.to_string() == "test")
            });
        self.scope.push(node.ident.to_string());
        visit::visit_item_mod(self, node);
        self.scope.pop();
        self.test_scope = previous;
    }
}

fn inspect<'a>(source: &str, name: &'a str) -> Result<Collector<'a>, String> {
    let file = syn::parse_file(source).map_err(|error| format!("{name}: {error}"))?;
    let mut collector = Collector {
        file: name,
        scope: Vec::new(),
        test_scope: false,
        occurrences: BTreeMap::new(),
        findings: Vec::new(),
        total: 0,
    };
    collector.visit_file(&file);
    Ok(collector)
}

fn rust_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut result = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let type_of = fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())?
            .file_type();
        if type_of.is_symlink() {
            return Err(format!(
                "Symlinks not allowed in Rust sources: {}",
                path.display()
            ));
        }
        if type_of.is_dir() {
            result.extend(rust_files(&path)?);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            result.push(path);
        }
    }
    result.sort();
    Ok(result)
}

/// Enforce the inward dependency boundary for the first Rust domain crate.
/// The syntactic path audit catches fully-qualified bypasses as well as `use`.
fn audit_domain(root: &Path) -> Result<(), String> {
    let manifest = fs::read_to_string(root.join("src/domain/Cargo.toml"))
        .map_err(|error| error.to_string())?;
    if manifest
        .lines()
        .any(|line| line.trim() == "[dependencies]" || line.trim().starts_with("[target."))
    {
        return Err("The domain must not declare external or platform dependencies".into());
    }
    let mut violations = Vec::new();
    for file in rust_files(&root.join("src/domain/src"))? {
        let source = fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let parsed = syn::parse_file(&source).map_err(|error| error.to_string())?;
        let mut audit = DomainPathAudit::default();
        audit.visit_file(&parsed);
        violations.extend(
            audit
                .forbidden
                .into_iter()
                .map(|name| format!("{}: prohibited domain dependency {name}", file.display())),
        );
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

fn prohibited_domain_path(names: &[String]) -> bool {
    let root = names.first().map(String::as_str).unwrap_or_default();
    let second = names.get(1).map(String::as_str).unwrap_or_default();
    matches!(
        root,
        "jni" | "android" | "egui" | "eframe" | "reqwest" | "tokio" | "serde_json"
    ) || (root == "std" && matches!(second, "fs" | "net" | "process" | "thread" | "env"))
}

fn audit_import(tree: &syn::UseTree, prefix: &mut Vec<String>, results: &mut Vec<String>) {
    match tree {
        syn::UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            audit_import(&path.tree, prefix, results);
            prefix.pop();
        }
        syn::UseTree::Group(group) => {
            for item in &group.items {
                audit_import(item, prefix, results);
            }
        }
        syn::UseTree::Name(name) => {
            prefix.push(name.ident.to_string());
            if prohibited_domain_path(prefix) {
                results.push(prefix.join("::"));
            }
            prefix.pop();
        }
        syn::UseTree::Rename(rename) => {
            prefix.push(rename.ident.to_string());
            if prohibited_domain_path(prefix) {
                results.push(prefix.join("::"));
            }
            prefix.pop();
        }
        syn::UseTree::Glob(_) => {
            if prohibited_domain_path(prefix) {
                results.push(prefix.join("::"));
            }
        }
    }
}

#[derive(Default)]
struct DomainPathAudit {
    forbidden: Vec<String>,
}

impl<'ast> Visit<'ast> for DomainPathAudit {
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        audit_import(&node.tree, &mut Vec::new(), &mut self.forbidden);
        visit::visit_item_use(self, node);
    }

    fn visit_path(&mut self, node: &'ast syn::Path) {
        let names: Vec<_> = node
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        if prohibited_domain_path(&names) {
            self.forbidden.push(names.join("::"));
        }
        visit::visit_path(self, node);
    }
}

/// Enforces the same inward-only dependency direction as AGENTS.md.
/// Each Cargo crate has a focused owner; platform adapters compose the layers.
fn audit_crates(root: &Path) -> Result<(), String> {
    let rules: &[(&str, &[&str])] = &[
        ("src/domain", &[]),
        ("src/application", &["iris-live-stt-domain"]),
        (
            "src/infrastructure",
            &["iris-live-stt-domain", "iris-live-stt-application"],
        ),
        (
            "src/client-core",
            &["iris-live-stt-domain", "iris-live-stt-application"],
        ),
        (
            "src/presentation/shared",
            &["iris-live-stt-domain", "iris-live-stt-application"],
        ),
        (
            "src/presentation/client-ui",
            &[
                "iris-live-stt-domain",
                "iris-live-stt-application",
                "iris-live-stt-presentation",
            ],
        ),
        (
            "src/platform/windows",
            &[
                "iris-live-stt-domain",
                "iris-live-stt-application",
                "iris-live-stt-presentation",
                "iris-live-stt-client-ui",
                "iris-live-stt-client-core",
                "iris-live-stt-infrastructure",
                "iris-live-stt-windows-installer",
            ],
        ),
        (
            "src/platform/android",
            &[
                "iris-live-stt-domain",
                "iris-live-stt-application",
                "iris-live-stt-presentation",
                "iris-live-stt-client-ui",
                "iris-live-stt-client-core",
                "iris-live-stt-infrastructure",
            ],
        ),
        ("tools/quality", &[]),
        ("tools/release", &["iris-live-stt-domain"]),
        ("tools/windows-installer", &["iris-live-stt-domain"]),
    ];
    for (name, allowed) in rules {
        audit_crate(&root.join(name).join("Cargo.toml"), name, allowed)?;
    }
    Ok(())
}

fn audit_crate(manifest: &Path, owner: &str, allowed: &[&str]) -> Result<(), String> {
    let content = fs::read_to_string(manifest).map_err(|error| error.to_string())?;
    let parsed: toml::Value = toml::from_str(&content).map_err(|error| error.to_string())?;
    let Some(deps) = parsed.get("dependencies").and_then(toml::Value::as_table) else {
        return Ok(());
    };
    audit_dependency_names(manifest, owner, allowed, deps)
}

fn audit_dependency_names(
    manifest: &Path,
    owner: &str,
    allowed: &[&str],
    deps: &toml::value::Table,
) -> Result<(), String> {
    for name in deps.keys() {
        if name.starts_with("iris-") && !allowed.contains(&name.as_str()) {
            return Err(format!(
                "Forbidden Clean Architecture dependency: {} -> {name}",
                manifest.display()
            ));
        }
        if (owner.starts_with("src/presentation") || owner == "src/domain")
            && ["jni", "cpal", "tinyasr", "redb", "eframe"].contains(&name.as_str())
        {
            return Err(format!(
                "Forbidden platform/backend dependency: {} -> {name}",
                manifest.display()
            ));
        }
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or("Missing Rust workspace root")?
        .to_path_buf();
    audit_domain(&root)?;
    audit_crates(&root)?;
    let mut violations = Vec::new();
    let mut count = 0;
    for path in [root.join("src"), root.join("tools")] {
        for file in rust_files(&path)? {
            let content = fs::read_to_string(&file).map_err(|e| e.to_string())?;
            let filename = file.strip_prefix(&root).map_err(|e| e.to_string())?;
            let name = filename.to_string_lossy();
            let report = inspect(&content, &name)?;
            count += report.total;
            violations.extend(report.findings);
        }
    }
    if !violations.is_empty() {
        return Err(format!(
            "{} Rust structural violations (production: lines<=80 branches<=20 depth<=4 args<=7; tests: lines<=160 branches<=35 depth<=5 args<=7):\n{}",
            violations.len(),
            violations.join("\n")
        ));
    }
    writeln!(
        io::stdout(),
        "Rust structural gate: {count} functions checked; no exceptions"
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        if writeln!(io::stderr(), "{message}").is_err() {
            std::process::exit(2);
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{DomainPathAudit, Metrics, inspect};
    use syn::visit::Visit;

    #[test]
    fn v1_structural_budgets_are_exact() {
        let production = Metrics {
            lines: 80,
            branches: 20,
            depth: 4,
            arguments: 7,
        };
        assert!(!production.excess(false));
        assert!(
            Metrics {
                branches: 21,
                ..production
            }
            .excess(false)
        );
        assert!(
            Metrics {
                arguments: 8,
                ..production
            }
            .excess(false)
        );
        let test = Metrics {
            lines: 160,
            branches: 35,
            depth: 5,
            arguments: 7,
        };
        assert!(!test.excess(true));
        assert!(
            Metrics {
                branches: 36,
                ..test
            }
            .excess(true)
        );
        assert!(Metrics { depth: 6, ..test }.excess(true));
    }

    #[test]
    fn branch_budget_is_enforced() -> Result<(), String> {
        let source = "fn huge() { if a() { if b() { if c() { if d() { if e() { f() } } } } } }";
        let report = inspect(source, "src/domain/huge.rs")?;
        assert_eq!(report.findings.len(), 1);
        Ok(())
    }

    #[test]
    fn domain_rejects_platform_paths() -> Result<(), String> {
        let file = syn::parse_file(r#"fn invalid() { std::fs::read("x"); }"#)
            .map_err(|e| e.to_string())?;
        let mut audit = DomainPathAudit::default();
        audit.visit_file(&file);
        assert_eq!(audit.forbidden, ["std::fs::read"]);
        Ok(())
    }

    #[test]
    fn nested_use_group_cannot_bypass_domain_layer() -> Result<(), String> {
        let file = syn::parse_file("use std::{fs, net}; use egui::Context;")
            .map_err(|error| error.to_string())?;
        let mut audit = DomainPathAudit::default();
        audit.visit_file(&file);
        assert!(audit.forbidden.contains(&"std::fs".to_owned()));
        assert!(audit.forbidden.contains(&"std::net".to_owned()));
        assert!(audit.forbidden.contains(&"egui::Context".to_owned()));
        Ok(())
    }

    #[test]
    fn zero_complexity_function_is_accepted() -> Result<(), String> {
        let report = inspect("fn f() { let x = 1; }", "src/domain/f.rs")?;
        assert!(report.findings.is_empty());
        Ok(())
    }
}
