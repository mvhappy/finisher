//! The scrubbed 4A fixture opens read-only `OLD_LAYOUT` (spec §4.9.5) and holds the state it
//! was generated with.

use crate::integration_support;

use fin_store::{MAIN, OpenOptions, ReadOnlyReason, Store};
use integration_support::fixture_4a;

#[test]
fn fixture_4a_opens_with_relocate() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, folder) = fixture_4a(tmp.path());
    let opts = OpenOptions {
        relocate: true,
        ..OpenOptions::default()
    };
    let file = std::fs::read(folder.join("finisher.project.json")).unwrap();
    let store = Store::open_with(&data, &folder, opts).unwrap();
    assert_eq!(store.read_only(), Some(ReadOnlyReason::OldLayout));
    assert_eq!(
        std::fs::read(folder.join("finisher.project.json")).unwrap(),
        file,
        "never rewritten"
    );
    let expected: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/4a/expected_v2.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let (rev, project) = store.snapshot(MAIN).unwrap();
    assert_eq!(rev, expected["rev"].as_u64().unwrap());
    assert_eq!(
        serde_json::to_value(&project).unwrap(),
        current(&expected["project"])
    );
}

/// A v2 golden project as this Finisher reads it: upcast to the current model (the fixtures
/// stay as written; spec §5.12.2).
fn current(v: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(fin_core::upcast_snapshot(v.clone()).unwrap()).unwrap()
}
