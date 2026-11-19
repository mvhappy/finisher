//! The SDK's public surface is a curated, named re-export of `fin-core` types (arch D45,
//! plugins §7.1, plugins-first-class §3.14; #311), recorded in `public-api.json`:
//! - `src/model.rs` names every `fin_core` item it re-exports (no glob);
//! - `src/lib.rs` and `src/prelude.rs` re-export nothing from `fin_core` but through `model`;
//! - the set (the `model` names and the re-exported crates) equals the last recorded entry;
//! - the entries' host APIs strictly increase and the last is at most `fin_plugin_api::HOST_API`,
//!   so a changed set needs a new entry at a host API above the previous one's (a host-API
//!   change since then; D39's feature ids replace the version once they exist, #300);
//! - an entry that drops a name has a higher major or, while 1.x is pre-release (arch D5), a
//!   `changelog` line.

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

#[test]
fn no_fin_core_outside_model() {
    for rel in ["src/lib.rs", "src/prelude.rs"] {
        for (path, _) in pub_uses(&parse(rel)) {
            assert!(
                path != "fin_core" && !path.starts_with("fin_core::"),
                "{rel} re-exports {path}: fin_core items go through `model` (arch D45)"
            );
        }
    }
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
        if !dropped.is_empty() && b.0 == a.0 && !noted {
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
