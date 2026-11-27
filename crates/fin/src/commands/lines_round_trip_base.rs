//! The round trip's base project (`lines_round_trip_tests.rs`): `cli_edit.rs`'s project, as
//! JSON, which every example is planned against.

use serde_json::{Value, json};

/// `cli_edit.rs`'s project (rate 30; tl1 with t1 video c1 [0,5) c2 [5,10) linked to c3/c4 on
/// t2 audio with crossfade tr1, t3 locked c5, t4 empty audio, t6 img1 and g1; marker m1; tl2
/// with t5 (c6 [0,5) a2); bins b1 ⊃ b2; assets a1–a5) with an empty caption track t7.
pub(super) fn base() -> Value {
    let clip = |id: &str, start: &str, asset: &str, link: Option<&str>| {
        let mut c = json!({ "id": id, "kind": "clip", "asset": asset, "start": start,
                            "sourceIn": start, "duration": "5" });
        if let Some(l) = link {
            c["link"] = json!(l);
        }
        c
    };
    let mut c5 = clip("c5", "0", "a2", None);
    c5["duration"] = json!("2");
    let media = |id: &str, audio: bool| {
        let mut a = json!({ "id": id, "kind": "media", "location": { "root": { "kind": "legacy" }, "path": format!("/m/{id}.mp4") }, "duration": "60",
                            "video": { "width": 1920, "height": 1080, "rate": "30" }, "fingerprint": id });
        if audio {
            a["audio"] = json!({ "sampleRate": 48000, "channels": 2 });
        }
        a
    };
    json!({
        "id": "p1", "name": "Demo", "schemaVersion": 2, "rate": "30",
        "timelines": [
            { "id": "tl1", "name": "Timeline 1", "rate": "30", "resolution": { "width": 1080, "height": 1920 },
              "markers": [{ "id": "m1", "at": "2", "label": "drop" }],
              "tracks": [
                { "id": "t1", "kind": "video", "name": "V1", "items": [
                    clip("c1", "0", "a1", Some("lk1")), clip("c2", "5", "a1", Some("lk2")) ] },
                { "id": "t2", "kind": "audio", "name": "A1", "items": [
                    clip("c3", "0", "a1", Some("lk1")), clip("c4", "5", "a1", Some("lk2")) ],
                  "transitions": [{ "id": "tr1", "between": ["c3", "c4"], "kind": "crossfade", "duration": "1" }] },
                { "id": "t3", "kind": "video", "name": "V2", "lock": true, "items": [c5] },
                { "id": "t4", "kind": "audio", "name": "A2", "items": [] },
                { "id": "t6", "kind": "video", "name": "V3", "items": [
                    { "id": "img1", "kind": "image", "asset": "a3", "start": "0", "duration": "3" },
                    { "id": "g1", "kind": "graphic", "asset": "a4", "start": "3", "duration": "3" } ] },
                { "id": "t7", "kind": "caption", "name": "C1", "items": [] },
              ] },
            { "id": "tl2", "name": "Alt", "rate": "25", "resolution": { "width": 1920, "height": 1080 },
              "tracks": [{ "id": "t5", "kind": "video", "name": "V1", "items": [clip("c6", "0", "a2", None)] }] },
        ],
        "bins": { "b1": { "id": "b1", "name": "Footage" }, "b2": { "id": "b2", "name": "Sub", "parent": "b1" } },
        "assets": {
            "a1": media("a1", true), "a2": media("a2", false),
            "a3": { "id": "a3", "kind": "image", "location": { "root": { "kind": "legacy" }, "path": "/m/a3.png" }, "fingerprint": "a3",
                    "image": { "width": 640, "height": 480 } },
            "a4": { "id": "a4", "kind": "lottieTemplate", "location": { "root": { "kind": "legacy" }, "path": "/m/a4.json" }, "fingerprint": "a4", "duration": "3",
                    "lottie": { "width": 1080, "height": 1920, "rate": "30", "duration": "3",
                                "slots": [{ "id": "title", "kind": "text" }, { "id": "tint", "kind": "color" }] } },
            "a5": media("a5", false),
        },
    })
}
