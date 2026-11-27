//! `media_out`'s unit tests: the output check takes what the server answers (#796).

use serde_json::{Value, json};

use crate::registry::find;
use crate::registry_output::Output;

/// The output check of the command `id`.
fn check(id: &str, doc: &Value) -> Result<(), String> {
    match find(id).unwrap_or_else(|| panic!("{id}")).output {
        Output::Document(s) => (s.check)(doc),
        _ => panic!("{id} is not a typed document"),
    }
}

#[test]
fn a_pcm_cache_hit_carries_frames_and_chunks() {
    // `media.pcm` answers the entry's extent on every ready answer, a cache hit's too (0bc7c8e05).
    let hit = json!({
        "asset": "a1", "recipe": "pcm16m", "key": "k", "state": "ready", "cached": true,
        "job": null, "frames": 16000, "chunks": 1,
    });
    assert_eq!(check("media.pcm", &hit), Ok(()));
}

#[test]
fn a_made_pcm_answer_carries_its_result_and_extent() {
    let made = json!({
        "asset": "a1", "recipe": "pcm48", "key": "k", "state": "ready", "cached": false,
        "job": "j1", "frames": 48000, "chunks": 1,
        "result": {
            "key": "k", "recipe": "pcm48", "layout": "stereo", "frames": 48000, "chunks": 1,
            "decoder": { "backend": "x", "class": "y" }, "sourceRate": 48000,
            "sourceChannels": 2, "bytes": 384000,
        },
    });
    assert_eq!(check("media.pcm", &made), Ok(()));
}

#[test]
fn a_pcm_extent_is_a_count() {
    let bad = json!({
        "asset": "a1", "recipe": "pcm16m", "key": "k", "state": "ready", "cached": true,
        "job": null, "frames": -1, "chunks": 1,
    });
    assert!(check("media.pcm", &bad).is_err());
}
