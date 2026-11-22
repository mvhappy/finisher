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
        "fingerprint": "fp1:x",
        "size": 10,
    });
    let probed: Probed = serde_json::from_value(answer).unwrap();
    let op =
        serde_json::to_value(Op::AssetAdd(Box::new(probed.into_asset_add("$a".into())))).unwrap();
    assert_eq!(op["op"], "asset.add");
    assert!(op.get("media").is_none(), "{op}");
    assert_eq!(op["video"]["width"], 320);
}
