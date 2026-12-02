//! Plan arch-schema9 Task 8.6: each old folder fixture (SP2, 4A, 4B, 4C) still opens read-only
//! `OLD_LAYOUT` with its golden state, which at model 9 is its frozen `expected_v9.json`
//! (beside the older expectations): every asset's `path` a `legacy` location, verbatim, its
//! fingerprint as stored. `FIN_FIXTURES_V9_BLESS=1` writes the goldens (review them by hand).

use crate::integration_support;

use std::path::{Path, PathBuf};

use fin_core::{AssetRoot, SCHEMA_VERSION, upcast_snapshot};
use fin_store::{OpenOptions, ReadOnlyReason, Store};
use integration_support::{copy_dir, fixture_4a, fixture_4b, fixture_4c};
use serde_json::{Value, json};

fn fixture_file(name: &str, file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
        .join(file)
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The fixtures laid out in `tmp`, with the expectation each was generated with: `(name,
/// server data, folder, its states)`.
fn fixtures(tmp: &Path) -> Vec<(&'static str, PathBuf, PathBuf, Value)> {
    let sp2 = tmp.join("sp2");
    copy_dir(&fixture_file("sp2", ""), &sp2);
    let (d4a, f4a) = fixture_4a(&tmp.join("4a"));
    let (d4b, f4b) = fixture_4b(&tmp.join("4b"));
    let (d4c, f4c) = fixture_4c(&tmp.join("4c"));
    vec![
        (
            "sp2",
            sp2.join("server-data"),
            sp2.join("folder"),
            read(&fixture_file("sp2", "expected_v2.json")),
        ),
        (
            "4a",
            d4a,
            f4a,
            read(&fixture_file("4a", "expected_v2.json")),
        ),
        (
            "4b",
            d4b,
            f4b,
            read(&fixture_file("4b", "expected_v2.json")),
        ),
        ("4c", d4c, f4c, read(&fixture_file("4c", "expected.json"))),
    ]
}

/// `{branch: {rev, project}}` of an expectation (`main` alone for SP2 and 4A).
fn states(v: &Value) -> serde_json::Map<String, Value> {
    match v.get("branches") {
        Some(b) => b
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, s)| {
                (
                    k.clone(),
                    json!({ "rev": s["rev"], "project": s["project"] }),
                )
            })
            .collect(),
        None => [(
            "main".to_string(),
            json!({ "rev": v["rev"], "project": v["project"] }),
        )]
        .into_iter()
        .collect(),
    }
}

#[test]
fn old_fixtures_open_old_layout_with_their_v9_goldens() {
    let bless = std::env::var_os("FIN_FIXTURES_V9_BLESS").is_some();
    let tmp = tempfile::tempdir().unwrap();
    for (name, data, folder, older) in fixtures(tmp.path()) {
        let opts = OpenOptions {
            relocate: true,
            ..OpenOptions::default()
        };
        let store = Store::open_with(&data, &folder, opts).unwrap();
        assert_eq!(store.read_only(), Some(ReadOnlyReason::OldLayout), "{name}");
        let mut got = serde_json::Map::new();
        for (branch, old) in states(&older) {
            let (rev, project) = store.snapshot(&branch).unwrap();
            assert_eq!(rev, old["rev"].as_u64().unwrap(), "{name} {branch}");
            assert_eq!(project.schema_version, SCHEMA_VERSION);
            // The older expectation, upcast, is the same state.
            assert_eq!(
                project,
                upcast_snapshot(old["project"].clone()).unwrap(),
                "{name} {branch}"
            );
            assert!(!project.assets.is_empty(), "{name} {branch}");
            for (id, asset) in &project.assets {
                assert_eq!(asset.location.root, AssetRoot::Legacy, "{name} {id}");
                assert_eq!(
                    json!(asset.location.path),
                    old["project"]["assets"][id]["path"],
                    "{name} {id}: the path verbatim"
                );
                assert_eq!(
                    json!(asset.fingerprint),
                    old["project"]["assets"][id]["fingerprint"],
                    "{name} {id}"
                );
                assert_eq!(asset.content_hash, None, "{name} {id}");
            }
            // The golden is the frozen v9 state: the additive 9 → 10 (#316) only stamps the
            // version, so it is compared at 9.
            let mut at_9 = serde_json::to_value(&project).unwrap();
            at_9["schemaVersion"] = json!(9);
            got.insert(branch, json!({ "rev": rev, "project": at_9 }));
        }
        let golden = fixture_file(name, "expected_v9.json");
        let got = Value::Object(got);
        if bless {
            let mut text = serde_json::to_string_pretty(&got).unwrap();
            text.push('\n');
            std::fs::write(&golden, text).unwrap();
        }
        assert_eq!(got, read(&golden), "{name}: expected_v9.json");
    }
}
