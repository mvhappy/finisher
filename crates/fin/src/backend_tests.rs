//! `backend`'s unit tests: the test-hook switch and probe answers.

use super::*;

#[test]
fn test_hooks_ignored_without_feature() {
    // SAFETY: a variable only this test reads.
    unsafe { std::env::set_var("FIN_TEST_HOOK_PROBE", "x") };
    assert_eq!(read_hook(false, "FIN_TEST_HOOK_PROBE"), None);
    assert_eq!(read_hook(true, "FIN_TEST_HOOK_PROBE"), Some("x".into()));
    // fin's own tests build with the feature (the self dev-dependency).
    const { assert!(cfg!(feature = "test-hooks")) };
}

/// `asset.probe` answers `media` (sub-project 6A Task 8); the `asset.add` built from the
/// answer carries the model's fields only.
#[test]
fn an_asset_add_from_a_probe_never_carries_media() {
    let answer = json!({
        "kind": "media",
        "duration": "2",
        "video": { "width": 320, "height": 180, "rate": "25" },
        "media": { "container": "mp4", "duration": "2", "video": { "rotation": 90 } },
        "fingerprint": format!("fp2:{}", "b".repeat(64)),
        "location": { "root": { "kind": "project" }, "path": "media/a.mp4" },
        "size": 10,
    });
    let probed: Probed = serde_json::from_value(answer).unwrap();
    let add = probed.into_asset_add("$a".into()).unwrap();
    let op = serde_json::to_value(Op::AssetAdd(Box::new(add))).unwrap();
    assert_eq!(op["op"], "asset.add");
    assert!(op.get("media").is_none(), "{op}");
    assert_eq!(op["video"]["width"], 320);
}

/// Schema 9 (arch D40): the `asset.add` names the file by the location and fingerprint the
/// server answered, with its `contentHash` when it hashed the file; an answer with no location
/// (a server older than schema 9) builds nothing.
#[test]
fn an_asset_add_names_the_probed_location_and_hash() {
    let fp2 = format!("fp2:{}", "c".repeat(64));
    let hash = format!("blake3:{}", "d".repeat(64));
    let lib = "01jd0000000000000000000001";
    let answer = json!({
        "kind": "image", "image": { "width": 4, "height": 4 }, "fingerprint": fp2,
        "location": { "root": { "kind": "library", "id": lib }, "path": "day1/a.png" },
        "contentHash": hash, "size": 10,
    });
    let probed: Probed = serde_json::from_value(answer).unwrap();
    let probed = probed.for_sent("/lib/day1/a.png");
    let echo = crate::commands::asset::resolved_of(&probed);
    assert_eq!(
        echo,
        json!({ "path": "/lib/day1/a.png", "kind": "image",
                "location": { "root": { "kind": "library", "id": lib }, "path": "day1/a.png" } })
    );
    let op = serde_json::to_value(Op::AssetAdd(Box::new(
        probed.clone().into_asset_add("$a".into()).unwrap(),
    )))
    .unwrap();
    assert_eq!(
        op["location"]["root"],
        json!({ "kind": "library", "id": lib })
    );
    assert_eq!(op["location"]["path"], "day1/a.png");
    assert_eq!(op["fingerprint"], fp2);
    assert_eq!(op["contentHash"], hash);
    assert!(op.get("path").is_none(), "{op}");
    let update = probed.into_asset_update("a1".into()).unwrap();
    assert_eq!(update.content_hash.as_deref(), Some(hash.as_str()));

    let old = json!({ "kind": "image", "fingerprint": fp2, "size": 10 });
    let old: Probed = serde_json::from_value(old).unwrap();
    let e = old.clone().into_asset_add("$a".into()).unwrap_err();
    assert_eq!(e.code, "SCHEMA_VERSION");
    assert_eq!(
        e.fix.as_deref(),
        Some("update finisherd to this fin's version")
    );
    assert_eq!(
        old.into_asset_update("a1".into()).unwrap_err().code,
        "SCHEMA_VERSION"
    );
}
