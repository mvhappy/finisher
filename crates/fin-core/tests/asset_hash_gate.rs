//! The gate before an asset leaves the machine (plan arch-schema9 Task 11 point 3, test 11.2):
//! `assets_without_hash` lists exactly the named assets that have no `contentHash`, and
//! `asset_hash_missing` is the `ASSET_HASH_MISSING {assets}` refusal a bundle export or a cloud
//! upload answers with.

use crate::common;

use common::*;
use fin_core::{AssetHash, asset_hash_missing, assets_without_hash};
use serde_json::json;

/// `a1`, `a2` and `a3`, with only `a2` hashed.
fn three_assets() -> fin_core::Project {
    let p = apply(
        &project(),
        vec![
            av_asset("$a1", secs(4)),
            av_asset("$a2", secs(4)),
            audio_asset("$a3", secs(4)),
        ],
    )
    .project;
    apply(
        &p,
        vec![
            AssetHash {
                id: "a2".into(),
                fingerprint: fp('0'),
                content_hash: Some(blake3('2')),
            }
            .into(),
        ],
    )
    .project
}

#[test]
fn the_gate_lists_exactly_the_assets_without_a_hash() {
    let p = three_assets();
    let all: Vec<String> = ["a1", "a2", "a3"].map(String::from).to_vec();
    assert_eq!(assets_without_hash(&p, &all), vec!["a1", "a3"]);
    // Only the assets asked about, each once, in the order asked.
    let some: Vec<String> = ["a3", "a2", "a3"].map(String::from).to_vec();
    assert_eq!(assets_without_hash(&p, &some), vec!["a3"]);
    assert!(assets_without_hash(&p, &["a2".to_string()]).is_empty());
    // An id that is no asset is not the gate's to report.
    assert!(assets_without_hash(&p, &["a9".to_string()]).is_empty());
}

#[test]
fn the_refusal_names_the_assets_and_the_fix() {
    let e = asset_hash_missing(vec!["a1".into(), "a3".into()]);
    assert_eq!(e.code, "ASSET_HASH_MISSING");
    assert_eq!(e.details, json!({ "assets": ["a1", "a3"] }));
    assert!(e.fix.as_deref().unwrap_or("").contains("fin asset hash"));
}
