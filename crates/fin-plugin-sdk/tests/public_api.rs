//! The SDK's public surface is a curated, named re-export of `fin-core` types (arch D45,
//! plugins §7.1, plugins-first-class §3.14; #311), recorded in `public-api.json`:
//! - `src/model.rs` names every `fin_core` item it re-exports (no glob);
//! - `src/lib.rs` and `src/prelude.rs` re-export nothing from `fin_core` but through `model`;
//! - the set (the `model` names and the re-exported crates) equals the last recorded entry;
//! - the entries' host APIs strictly increase and the last is at most `fin_plugin_api::HOST_API`,
//!   so a changed set needs a new entry at a host API above the previous one's (a host-API
//!   change since then; D39's feature ids replace the version once they exist, #300);
//! - an entry that drops a name has a higher major or, while 1.x is pre-release (arch D5), a
//!   `changelog` line;
//! - no file of the crate makes `fin_core` reachable but `model.rs` (no public `use`, `extern
//!   crate`, `type` or nested module naming it).
//!
//! Entries already landed are never rewritten: `scripts/check-sdk-surface.mjs` (a gate).

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

const SRC: &str = env!("CARGO_MANIFEST_DIR");

fn parse(rel: &str) -> syn::File {
    let text = std::fs::read_to_string(Path::new(SRC).join(rel)).unwrap();
    syn::parse_file(&text).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Every leaf of a `use` tree: (its full path, the name it is exported under); `*` for a glob.
fn leaves(tree: &syn::UseTree, prefix: &str, out: &mut Vec<(String, String)>) {
    let join = |p: &str, s: &str| {
        if p.is_empty() {
            s.to_owned()
        } else {
            format!("{p}::{s}")
        }
    };
    match tree {
        syn::UseTree::Path(p) => leaves(&p.tree, &join(prefix, &p.ident.to_string()), out),
        syn::UseTree::Name(n) => {
            out.push((join(prefix, &n.ident.to_string()), n.ident.to_string()))
        }
        syn::UseTree::Rename(r) => {
            out.push((join(prefix, &r.ident.to_string()), r.rename.to_string()))
        }
        syn::UseTree::Glob(_) => out.push((join(prefix, "*"), "*".into())),
        syn::UseTree::Group(g) => g.items.iter().for_each(|t| leaves(t, prefix, out)),
    }
}

/// The `pub use` leaves of a file.
fn pub_uses(file: &syn::File) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in &file.items {
        if let syn::Item::Use(u) = item
            && matches!(u.vis, syn::Visibility::Public(_))
        {
            leaves(&u.tree, "", &mut out);
        }
    }
    out
}

/// The current public set: `model::<name>` for each item `model.rs` re-exports, and the name
/// of each whole crate `lib.rs` re-exports.
fn current_set() -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for (path, name) in pub_uses(&parse("src/model.rs")) {
        assert!(
            path.starts_with("fin_core::"),
            "model.rs re-exports {path}, not a fin_core item"
        );
        assert_ne!(
            name, "*",
            "model.rs re-exports a glob ({path}): name each item (arch D45)"
        );
        // No rename: the recorded name is the item's own (a module renamed to a recorded name
        // would expose it unseen).
        assert!(
            path.ends_with(&format!("::{name}")),
            "model.rs renames {path} to {name}: re-export items under their own names"
        );
        set.insert(format!("model::{name}"));
    }
    for (path, name) in pub_uses(&parse("src/lib.rs")) {
        if !path.contains("::") {
            set.insert(name);
        }
    }
    set
}

fn version(v: &str) -> (u64, u64, u64) {
    let p: Vec<u64> = v.split('.').map(|n| n.parse().unwrap()).collect();
    assert_eq!(p.len(), 3, "{v}");
    (p[0], p[1], p[2])
}

fn entries() -> Vec<Value> {
    let text = std::fs::read_to_string(Path::new(SRC).join("public-api.json")).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    v["entries"].as_array().unwrap().clone()
}

fn names(e: &Value) -> BTreeSet<String> {
    e["names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect()
}

/// Every `.rs` file under `src/`, relative to the crate.
fn sources(dir: &Path, out: &mut Vec<String>) {
    sources_under(dir, Path::new(SRC), out);
}

/// Every `.rs` file under `dir`, relative to `root`.
fn sources_under(dir: &Path, root: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources_under(&p, root, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

/// The public items of `items`, nested inline modules included, that could hand out a path:
/// `use`, `extern crate`, `type` and `mod` (an inline module's own items are visited too).
fn public_items(items: &[syn::Item], out: &mut Vec<String>) {
    use quote::ToTokens;
    for item in items {
        let public = |v: &syn::Visibility| !matches!(v, syn::Visibility::Inherited);
        match item {
            syn::Item::Use(u) if public(&u.vis) => out.push(u.to_token_stream().to_string()),
            syn::Item::ExternCrate(c) if public(&c.vis) => {
                out.push(c.to_token_stream().to_string())
            }
            syn::Item::Type(t) if public(&t.vis) => out.push(t.to_token_stream().to_string()),
            syn::Item::Mod(m) => {
                // A module loaded from outside `src/` would escape the scan.
                if m.attrs.iter().any(|a| a.path().is_ident("path")) {
                    out.push(format!("#[path] mod {} (outside the scan)", m.ident));
                }
                if let Some((_, inner)) = &m.content {
                    public_items(inner, out);
                }
            }
            // A macro (its definition or an invocation at item level) may emit any item.
            syn::Item::Macro(m) => out.push(m.to_token_stream().to_string()),
            _ => {}
        }
    }
}

/// Whether `tokens` name `fin_core` (raw identifiers too).
fn names_fin_core(tokens: &str) -> bool {
    tokens
        .replace("r#", "")
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == "fin_core")
}

/// The crates `lib.rs` re-exports whole must not hand out `fin_core` either: `fin-plugin-api`'s
/// sources are scanned the same way (`serde_json` is a third-party crate).
#[test]
fn reexported_crates_expose_no_fin_core() {
    let api = Path::new(SRC).join("../fin-plugin-api/src");
    let mut files = Vec::new();
    sources_under(&api, &api, &mut files);
    assert!(!files.is_empty());
    for rel in &files {
        let text = std::fs::read_to_string(api.join(rel)).unwrap();
        let file = syn::parse_file(&text).unwrap_or_else(|e| panic!("{rel}: {e}"));
        let mut items = Vec::new();
        public_items(&file.items, &mut items);
        for tokens in items {
            assert!(
                !names_fin_core(&tokens),
                "fin-plugin-api {rel} makes `fin_core` reachable through the SDK ({tokens})"
            );
        }
    }
}

#[test]
fn no_fin_core_outside_model() {
    let mut files = Vec::new();
    sources(&Path::new(SRC).join("src"), &mut files);
    assert!(files.iter().any(|f| f == "src/model.rs"), "{files:?}");
    for rel in &files {
        let file = parse(rel);
        let mut items = Vec::new();
        public_items(&file.items, &mut items);
        if rel == "src/model.rs" {
            // Only top-level `pub use` items there, each a named `fin_core` path (checked above),
            // with no attribute but doc comments (a `cfg` would drop an item the set records).
            for item in &file.items {
                let syn::Item::Use(u) = item else {
                    panic!("src/model.rs holds only `pub use fin_core::…` items")
                };
                assert!(
                    u.attrs.iter().all(|a| a.path().is_ident("doc")),
                    "src/model.rs: an attribute on a re-export ({})",
                    quote::ToTokens::to_token_stream(u)
                );
            }
            continue;
        }
        for tokens in items {
            assert!(
                !names_fin_core(&tokens),
                "{rel} makes `fin_core` reachable ({tokens}): fin_core items go through `model` (arch D45)"
            );
        }
    }
}

#[test]
fn the_scan_catches_the_bypasses() {
    for src in [
        "pub use fin_core;",
        "pub use fin_core::apply_tx;",
        "pub use r#fin_core::apply_tx;",
        "pub use ::fin_core::*;",
        "pub extern crate fin_core;",
        "pub mod engine { pub use fin_core::*; }",
        "mod hidden { pub use fin_core::Tx; }",
        "#[doc(hidden)] pub use fin_core::Tx;",
        "pub type T = fin_core::Tx;",
        "pub(crate) use fin_core::Tx;",
        "macro_rules! leak { () => { pub use fin_core as engine; } }",
        "leak!(fin_core);",
    ] {
        let file = syn::parse_file(src).unwrap();
        let mut items = Vec::new();
        public_items(&file.items, &mut items);
        assert!(items.iter().any(|t| names_fin_core(t)), "{src}");
    }
    // A `#[path]` module escapes the scan: it is reported whatever it names.
    let file = syn::parse_file("#[path = \"../engine.rs\"] pub mod engine;").unwrap();
    let mut items = Vec::new();
    public_items(&file.items, &mut items);
    assert!(!items.is_empty());
    let file =
        syn::parse_file("pub use crate::model::Op; use fin_core::Tx; pub use serde_json;").unwrap();
    let mut items = Vec::new();
    public_items(&file.items, &mut items);
    assert!(!items.iter().any(|t| names_fin_core(t)), "{items:?}");
}

#[test]
fn the_public_set_is_the_last_recorded_entry() {
    let all = entries();
    let last = all
        .last()
        .expect("public-api.json records at least one entry");
    let now = current_set();
    let recorded = names(last);
    let added: Vec<_> = now.difference(&recorded).collect();
    let removed: Vec<_> = recorded.difference(&now).collect();
    assert!(
        added.is_empty() && removed.is_empty(),
        "the SDK's public set changed (added {added:?}, removed {removed:?}): record a new entry in \
         public-api.json at a host API above {} (arch D45)",
        last["hostApi"]
    );
}

/// The history rule over `all` for a host at `host`: an error naming the first breach.
fn check_history(all: &[Value], host: (u64, u64, u64)) -> Result<(), String> {
    for pair in all.windows(2) {
        let (a, b) = (
            version(pair[0]["hostApi"].as_str().unwrap()),
            version(pair[1]["hostApi"].as_str().unwrap()),
        );
        if b <= a {
            return Err(format!(
                "entries must name strictly increasing host APIs ({a:?} then {b:?})"
            ));
        }
        let dropped: Vec<_> = names(&pair[0])
            .difference(&names(&pair[1]))
            .cloned()
            .collect();
        let noted = pair[1]["changelog"]
            .as_str()
            .is_some_and(|c| !c.trim().is_empty());
        // The changelog exception is pre-release 1.x's only (arch D5); a stable major needs a
        // higher major to drop a name.
        if !dropped.is_empty() && b.0 == a.0 && !(b.0 == 1 && noted) {
            return Err(format!(
                "entry {b:?} drops {dropped:?}: a removal needs a higher major or, while 1.x is \
                 pre-release (arch D5), a changelog line"
            ));
        }
    }
    let last = version(all.last().ok_or("no entry")?["hostApi"].as_str().unwrap());
    if last > host {
        return Err(format!(
            "the last entry names host API {last:?}, above this host's {host:?}"
        ));
    }
    Ok(())
}

#[test]
fn entries_follow_the_host_api() {
    check_history(&entries(), fin_plugin_api::HOST_API).unwrap();
}

#[test]
fn the_history_rule() {
    let e = |v: &str, n: &[&str], log: Option<&str>| {
        let mut x = serde_json::json!({ "hostApi": v, "names": n });
        if let Some(l) = log {
            x["changelog"] = l.into();
        }
        x
    };
    let host = (1, 6, 0);
    // A name added at a later host API: fine; at the same one, or above the host: refused.
    assert!(
        check_history(
            &[e("1.4.0", &["a"], None), e("1.5.0", &["a", "b"], None)],
            host
        )
        .is_ok()
    );
    assert!(
        check_history(
            &[e("1.4.0", &["a"], None), e("1.4.0", &["a", "b"], None)],
            host
        )
        .is_err()
    );
    assert!(
        check_history(
            &[e("1.4.0", &["a"], None), e("1.7.0", &["a", "b"], None)],
            host
        )
        .is_err()
    );
    // A name dropped: only with a changelog line in 1.x, or at a higher major.
    assert!(
        check_history(
            &[e("1.4.0", &["a", "b"], None), e("1.5.0", &["a"], None)],
            host
        )
        .is_err()
    );
    assert!(
        check_history(
            &[
                e("1.4.0", &["a", "b"], None),
                e("1.5.0", &["a"], Some("b moved"))
            ],
            host
        )
        .is_ok()
    );
    assert!(
        check_history(
            &[e("1.4.0", &["a", "b"], None), e("2.0.0", &["a"], None)],
            (2, 0, 0)
        )
        .is_ok()
    );
}
