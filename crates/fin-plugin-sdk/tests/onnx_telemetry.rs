//! ONNX Runtime's telemetry is off in every plugin process that may load it (#157, owner ruling
//! 2026-11-25): the SDK's switches ([`fin_plugin_sdk::onnx_telemetry`]) and a tripwire that holds
//! every ONNX Runtime environment built in this repository to them (8C plan Task 11).
//!
//! **The tripwire** parses every Rust file git knows here (tracked, or untracked and not ignored:
//! every workspace member's `src/`, `tests/`, `benches/`, `examples/`, `build.rs`, the plugin
//! examples) with `syn` and resolves each file's `use` paths (renames, groups, `self`, globs,
//! `extern crate … as`). An environment build is a call of `ort::init` or `ort::init_from` (or
//! their `ort::environment::` spellings), however imported; each must sit in a chain
//! `….with_telemetry(onnx_telemetry::TELEMETRY_EVENTS)` (the constant however imported) and come
//! after an `onnx_telemetry::check()` call in the same function. A raw `CreateEnv*` (`ort-sys`)
//! anywhere is refused. Comments and strings never count. Who may link `ort` at all is
//! `scripts/check-crate-deps.mjs`'s (from cargo metadata, so renamed dependencies are seen
//! there): `fin-analyze` may, for session types, but builds no environment; the SDK's `onnx`
//! feature is the one place one is built, so once that feature exists the SDK must hold a
//! conforming build (Design 2026-11-25 in the 8C plan's Task 11).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use fin_plugin_sdk::onnx_telemetry::{self, TelemetryNotDisabled};
use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};

#[test]
fn switches_are_the_ones_onnx_runtime_reads() {
    // The variable the 1DS builds read before initialising, and the value
    // `ort::EnvironmentBuilder::with_telemetry` takes (`false` calls `DisableTelemetryEvents`).
    assert_eq!(onnx_telemetry::DISABLE_ENV, "ORT_DISABLE_TELEMETRY");
    assert_eq!(onnx_telemetry::DISABLE_VALUE, "1");
    const { assert!(!onnx_telemetry::TELEMETRY_EVENTS) };
    // The refusal is read through its accessor.
    let _: fn(&TelemetryNotDisabled) -> Option<&str> = TelemetryNotDisabled::found;
}

/// A file's `use` map: local name to full path, plus glob prefixes.
#[derive(Default)]
struct Uses {
    names: HashMap<String, Vec<String>>,
    globs: Vec<Vec<String>>,
}

impl Uses {
    fn add(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(p) => {
                prefix.push(p.ident.to_string());
                self.add(&p.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Name(n) if n.ident == "self" => {
                if let Some(last) = prefix.last() {
                    self.names.insert(last.clone(), prefix.clone());
                }
            }
            syn::UseTree::Name(n) => {
                let mut full = prefix.clone();
                full.push(n.ident.to_string());
                self.names.insert(n.ident.to_string(), full);
            }
            syn::UseTree::Rename(r) => {
                let mut full = prefix.clone();
                if r.ident != "self" {
                    full.push(r.ident.to_string());
                }
                self.names.insert(r.rename.to_string(), full);
            }
            syn::UseTree::Glob(_) => self.globs.push(prefix.clone()),
            syn::UseTree::Group(g) => g.items.iter().for_each(|t| self.add(t, prefix)),
        }
    }

    /// The full paths `segs` may name (a bare name under a glob may name several).
    fn resolve(&self, segs: &[String]) -> Vec<Vec<String>> {
        let Some((first, rest)) = segs.split_first() else {
            return vec![];
        };
        if let Some(full) = self.names.get(first) {
            return vec![full.iter().chain(rest).cloned().collect()];
        }
        let mut out = vec![segs.to_vec()];
        for g in &self.globs {
            out.push(g.iter().chain(segs).cloned().collect());
        }
        out
    }
}

/// Every `use` and `extern crate … as` of a file, at any depth.
struct CollectUses(Uses);

impl<'a> Visit<'a> for CollectUses {
    fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
        self.0.add(&u.tree, &mut Vec::new());
    }
    fn visit_item_extern_crate(&mut self, e: &'a syn::ItemExternCrate) {
        if let Some((_, rename)) = &e.rename {
            let name = vec![e.ident.to_string()];
            self.0.names.insert(rename.to_string(), name);
        }
    }
}

fn segs(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}

fn is_ort_init(p: &[String]) -> bool {
    matches!(
        p.iter().map(String::as_str).collect::<Vec<_>>().as_slice(),
        ["ort", "init" | "init_from"] | ["ort", "environment", "init" | "init_from"]
    )
}

fn ends_with(p: &[String], tail: [&str; 2]) -> bool {
    p.len() >= 2 && p[p.len() - 2] == tail[0] && p[p.len() - 1] == tail[1]
}

/// What a file does with ONNX Runtime environments.
struct Scan<'u> {
    uses: &'u Uses,
    /// Per function being walked: whether `onnx_telemetry::check()` was called yet.
    checked: Vec<bool>,
    /// Builds whose chain passes `TELEMETRY_EVENTS` to `with_telemetry` (by address).
    telemetry_off: HashSet<usize>,
    offenders: Vec<String>,
    conforming: usize,
}

impl Scan<'_> {
    fn names(&self, path: &syn::Path, f: impl Fn(&[String]) -> bool) -> bool {
        self.uses.resolve(&segs(path)).iter().any(|p| f(p))
    }

    fn in_fn(&mut self, walk: impl FnOnce(&mut Self)) {
        self.checked.push(false);
        walk(self);
        self.checked.pop();
    }

    /// The call a method chain starts from (through `?`, parentheses and `.await`).
    fn root_call(mut e: &syn::Expr) -> Option<&syn::ExprCall> {
        loop {
            e = match e {
                syn::Expr::MethodCall(m) => &m.receiver,
                syn::Expr::Try(t) => &t.expr,
                syn::Expr::Paren(p) => &p.expr,
                syn::Expr::Await(a) => &a.base,
                syn::Expr::Call(c) => return Some(c),
                _ => return None,
            };
        }
    }

    fn raw_create_env(&mut self, name: &str, place: &str) {
        if name.starts_with("CreateEnv") {
            self.offenders.push(format!("raw {name} ({place})"));
        }
    }

    fn scan_tokens(&mut self, tokens: TokenStream) {
        for t in tokens {
            match t {
                TokenTree::Ident(i) => self.raw_create_env(&i.to_string(), "macro"),
                TokenTree::Group(g) => self.scan_tokens(g.stream()),
                _ => {}
            }
        }
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        self.in_fn(|s| visit::visit_item_fn(s, f));
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        self.in_fn(|s| visit::visit_impl_item_fn(s, f));
    }
    fn visit_trait_item_fn(&mut self, f: &'a syn::TraitItemFn) {
        self.in_fn(|s| visit::visit_trait_item_fn(s, f));
    }

    fn visit_expr_method_call(&mut self, m: &'a syn::ExprMethodCall) {
        if m.method == "with_telemetry"
            && m.args.len() == 1
            && let Some(syn::Expr::Path(arg)) = m.args.first()
            && self.names(&arg.path, |p| {
                ends_with(p, ["onnx_telemetry", "TELEMETRY_EVENTS"])
            })
            && let Some(root) = Self::root_call(&m.receiver)
        {
            self.telemetry_off.insert(std::ptr::from_ref(root) as usize);
        }
        visit::visit_expr_method_call(self, m);
    }

    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        if let syn::Expr::Path(f) = &*c.func {
            if self.names(&f.path, |p| ends_with(p, ["onnx_telemetry", "check"])) {
                if let Some(top) = self.checked.last_mut() {
                    *top = true;
                }
            } else if self.names(&f.path, is_ort_init) {
                let checked = self.checked.last().copied().unwrap_or(false);
                let off = self
                    .telemetry_off
                    .contains(&(std::ptr::from_ref(c) as usize));
                if checked && off {
                    self.conforming += 1;
                } else {
                    let call = segs(&f.path).join("::");
                    self.offenders.push(format!(
                        "{call}(…): check() first: {checked}; TELEMETRY_EVENTS chained: {off}"
                    ));
                }
            }
        }
        visit::visit_expr_call(self, c);
    }

    fn visit_ident(&mut self, i: &'a syn::Ident) {
        self.raw_create_env(&i.to_string(), "code");
    }

    fn visit_macro(&mut self, m: &'a syn::Macro) {
        self.scan_tokens(m.tokens.clone());
        type Args = syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>;
        if let Ok(args) = m.parse_body_with(Args::parse_terminated) {
            for e in &args {
                self.visit_expr(e);
            }
        }
        visit::visit_macro(self, m);
    }
}

/// A source's offenders and its number of conforming builds; `Err` when it does not parse.
fn scan(src: &str) -> Result<(Vec<String>, usize), syn::Error> {
    let file = syn::parse_file(src)?;
    let mut uses = CollectUses(Uses::default());
    uses.visit_file(&file);
    let mut s = Scan {
        uses: &uses.0,
        checked: Vec::new(),
        telemetry_off: HashSet::new(),
        offenders: Vec::new(),
        conforming: 0,
    };
    s.visit_file(&file);
    Ok((s.offenders, s.conforming))
}

fn offends(src: &str) -> bool {
    !scan(src).unwrap().0.is_empty()
}

#[test]
fn the_tripwire_bites() {
    let good = "fn f(lib: &str) -> R { onnx_telemetry::check()?; \
                ort::init_from(lib)?.with_telemetry(onnx_telemetry::TELEMETRY_EVENTS).build() }";
    assert_eq!(scan(good).unwrap(), (vec![], 1));
    // However the switches and the builder are imported.
    let imported = "use fin_plugin_sdk::onnx_telemetry::{check, TELEMETRY_EVENTS as OFF}; \
                    use ort::init_from as load; \
                    fn f(l: &str) -> R { check()?; load(l)?.with_telemetry(OFF).build() }";
    assert_eq!(scan(imported).unwrap(), (vec![], 1));
    let refused = [
        // No switch at all, through every spelling of the builder.
        "fn f() { let _ = ort::init_from(lib)?.build(); }",
        "use ort::init_from; fn f() { init_from(lib); }",
        "fn f() { ort::environment::init_from(lib); }",
        "use ort::*; fn f() { init(); }",
        "use ort as o; fn f() { o::init(); }",
        "extern crate ort as o; fn f() { o::init(); }",
        "use ort::environment::{self as e}; fn f() { e::init(); }",
        // `check` after the build, in another function, or missing.
        "fn f() { ort::init().with_telemetry(onnx_telemetry::TELEMETRY_EVENTS).build(); \
         onnx_telemetry::check(); }",
        "fn g() { onnx_telemetry::check(); } \
         fn f() { ort::init().with_telemetry(onnx_telemetry::TELEMETRY_EVENTS).build(); }",
        "fn f() { ort::init().with_telemetry(onnx_telemetry::TELEMETRY_EVENTS).build(); }",
        // Telemetry left on, or the constant on another chain.
        "fn f() { onnx_telemetry::check(); ort::init().with_telemetry(true).build(); }",
        "fn f() { onnx_telemetry::check(); let b = ort::init(); \
         b.with_telemetry(onnx_telemetry::TELEMETRY_EVENTS); }",
        // A second, bare build beside a conforming one.
        "fn f() { onnx_telemetry::check(); \
         ort::init().with_telemetry(onnx_telemetry::TELEMETRY_EVENTS).build(); \
         ort::init().build(); }",
        // Outside any function, inside a macro, or raw through ort-sys.
        "static E: L = L::new(|| ort::init().build());",
        "fn f() { let v = vec![ort::init().build()]; }",
        "fn f() { ortsys![unsafe CreateEnv(level, name, &mut env)]; }",
        "fn f() { unsafe { (api.CreateEnvWithGlobalThreadPools)(a, b, c, d) }; }",
    ];
    for src in refused {
        assert!(offends(src), "not refused: {src}");
    }
    let ignored = [
        "// ort::init_from(lib)\nfn f() {}",
        "/* ort::init_from(lib) */ fn f() {}",
        "fn f() { let s = \"ort::init_from(lib) CreateEnv\"; } // ort::init()",
        "fn f() { sort::init(); }",
        "struct EnvironmentBuilder; fn f() { EnvironmentBuilder::new(); }",
        "use other::init; fn f() { init(); }",
    ];
    for src in ignored {
        assert!(!offends(src), "refused: {src}");
    }
}

/// Every Rust file git knows in the repository (tracked, or untracked and not ignored).
fn rust_files(root: &Path) -> Vec<PathBuf> {
    let out = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .args(["--", "*.rs"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git ls-files failed");
    out.stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| root.join(String::from_utf8_lossy(p).as_ref()))
        .filter(|p| p.is_file())
        .collect()
}

#[test]
fn every_ort_environment_in_the_repository_turns_telemetry_off() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .unwrap();
    let root = sdk.join("../..").canonicalize().unwrap();
    let mut offenders = Vec::new();
    let mut sdk_conforming = 0;
    let files = rust_files(&root);
    assert!(files.len() > 100, "found only {} Rust files", files.len());
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        match scan(&text) {
            Ok((bad, good)) => {
                offenders.extend(bad.into_iter().map(|b| format!("{}: {b}", f.display())));
                if f.starts_with(sdk.join("src")) {
                    sdk_conforming += good;
                }
            }
            // A fixture that is not Rust passes only if it names nothing of ONNX Runtime.
            Err(e)
                if ["ort::", "init_from", "CreateEnv"]
                    .iter()
                    .any(|m| text.contains(m)) =>
            {
                offenders.push(format!("{}: unparsable ({e})", f.display()));
            }
            Err(_) => {}
        }
    }
    // Once the SDK has its `onnx` feature, it holds the conforming build (`Onnx::init_from`).
    let manifest = std::fs::read_to_string(sdk.join("Cargo.toml")).unwrap();
    let has_onnx = manifest.lines().map(str::trim_start).any(|l| {
        l.strip_prefix("onnx")
            .is_some_and(|r| r.trim_start().starts_with('='))
    });
    if has_onnx && sdk_conforming == 0 {
        offenders.push("fin-plugin-sdk has `onnx` and builds no conforming environment".into());
    }
    assert!(
        offenders.is_empty(),
        "an ONNX Runtime environment must follow onnx_telemetry::check() in its function and \
         pass onnx_telemetry::TELEMETRY_EVENTS to with_telemetry in its chain: {offenders:#?}"
    );
}
