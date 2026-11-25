//! #511 (owner decision 2026-11-23, option (a)): a plugin-bound hook payload has every string
//! value outside the project (absolute, a URL, or escaping through `..`) replaced by its file
//! name, at any depth, whatever its key; keys, numbers, booleans and null are unchanged.

use fin_core::plugin_paths::{
    FOLDER, Roots, redact_text, redact_value, redact_value_in, redacted_path,
};
use serde_json::json;

#[test]
fn every_string_outside_the_project_reads_as_its_file_name() {
    let mut v = json!({
        "rpc": "project.open",
        "payload": { "dir": "/Users/someone/Secret/p", "nested": [{ "path": "C:\\x\\a.mov" }, "../up/b.mov", "media/in.mov"] },
        "/looks/absolute": "kept key",
        "url": "https://example.com/x/y.png?q=1",
        "n": 1.5, "big": 9007199254740992u64, "yes": true, "none": null,
    });
    redact_value(&mut v);
    assert_eq!(
        v,
        json!({
            "rpc": "project.open",
            "payload": { "dir": "p", "nested": [{ "path": "a.mov" }, "b.mov", "media/in.mov"] },
            "/looks/absolute": "kept key",
            "url": "y.png",
            "n": 1.5, "big": 9007199254740992u64, "yes": true, "none": null,
        })
    );
}

#[test]
fn host_identifiers_are_not_paths() {
    let ids = [
        "plugin:acme/cut",
        "@acme/vision:faces",
        "ar:x",
        "kind:commands",
        "status.waitingApproval",
        "agent/s1/draft",
        "history list",
        "0:01:02.5",
        "#ff0000",
        "01JD8X7Y2Q3R4S5T6V7W8X9Y0Z",
        "data:image/png;base64,AA/B",
    ];
    let mut v = json!(ids);
    redact_value(&mut v);
    assert_eq!(v, json!(ids));
    let mut plain = json!({ "a": ["b", { "c": "d" }], "e": 0 });
    let before = plain.clone();
    redact_value(&mut plain);
    assert_eq!(plain, before);
}

/// #545 Q2 (owner decision 2026-11-24): a string that is exactly a known root, in any spelling
/// and with a trailing separator, reads `<folder>`, never the root's last folder (a user name).
#[test]
fn a_bare_known_root_reads_folder() {
    let roots = Roots::with_case_folding(["/Users/some one", "C:\\Users\\x"], true);
    let bare = [
        "/Users/some one",
        "/Users/some one/",
        "/users/SOME ONE",
        "file:///Users/some%20one",
        "file:///Users/some one/",
        "C:\\Users\\x",
        "C:\\Users\\x\\",
        "c:/users/x/",
        "\\\\?\\C:\\Users\\x",
    ];
    for b in bare {
        let mut v = json!({ "dir": b });
        redact_value_in(&mut v, &roots);
        assert_eq!(v, json!({ "dir": FOLDER }), "{b:?}");
    }
    // Trailing sentence punctuation stays outside, as in text.
    for (b, want) in [
        ("/Users/x.", "<folder>."),
        ("/Users/x/!", "<folder>!"),
        ("/Users/x:", "<folder>:"),
        ("/Users/x?", "<folder>?"),
        ("/Users/x/a.mov.", "a.mov."),
    ] {
        let home = Roots::with_case_folding(["/Users/x"], false);
        let mut v = json!(b);
        redact_value_in(&mut v, &home);
        let mut t = json!(format!("see {b}"));
        redact_value_in(&mut t, &home);
        assert_eq!(v, json!(want), "{b:?}");
        assert_eq!(t, json!(format!("see {want}")), "in text: {b:?}");
    }
    // Nothing naming a file below the root (`.`, `..`, a `file:` URL's query or fragment): the
    // root itself, as the in-text rule reads it.
    let home = Roots::with_case_folding(["/Users/x"], false);
    for b in [
        "/Users/x/.",
        "/Users/x/./",
        "/Users/x/..",
        "file:///Users/x?a=1",
        "file:///Users/x#f",
        "file:///Users/x/?a=1",
    ] {
        let mut v = json!(b);
        redact_value_in(&mut v, &home);
        assert_eq!(v, json!(FOLDER), "{b:?}");
        // In text, a trailing `.` is the sentence's (`<folder>.`): the folder's name never shows.
        for t in [b.to_owned(), format!("see {b} now")] {
            let out = redact_text(&t, &home);
            assert!(
                out.contains(FOLDER) && !out.contains('x'),
                "in text: {t:?} -> {out:?}"
            );
        }
    }
    // A query after a plain path spelling is part of a longer name.
    let mut v = json!(["/Users/x?a=1", "file:///Users/x/a.mov?t=1"]);
    redact_value_in(&mut v, &home);
    assert_eq!(v, json!(["x?a=1", "a.mov"]));
    // Below a root, or a longer name: the file name rule, as before.
    let mut v = json!(["/Users/some one/a.mov", "/Users/some oneself", "/Users"]);
    redact_value_in(&mut v, &roots);
    assert_eq!(v, json!(["a.mov", "some oneself", "Users"]));
    // Case-sensitive roots compare exactly.
    let exact = Roots::with_case_folding(["/home/al"], false);
    let mut v = json!(["/home/al/", "/HOME/al"]);
    redact_value_in(&mut v, &exact);
    assert_eq!(v, json!([FOLDER, "al"]));
    // Without roots nothing is a known root: `redacted_path` is unchanged.
    assert_eq!(redacted_path("/Users/some one"), "some one");
    let mut v = json!("/Users/some one/");
    redact_value(&mut v);
    assert_eq!(v, json!("some one"));
    // `<folder>` is a fixed point.
    let mut v = json!(FOLDER);
    redact_value_in(&mut v, &roots);
    assert_eq!(v, json!(FOLDER));
}

/// #545: caption words in a hook payload (an `item.insert`'s `words`) are read on their joined
/// text, as the model's are, so a root whose space the words split does not leak.
#[test]
fn caption_words_in_a_payload_are_read_joined() {
    let roots = Roots::with_case_folding(["/Users/Jo Ann"], false);
    let word = |t: &str| json!({ "text": t, "start": "0", "end": "1" });
    let mut v = json!({ "ops": [{ "op": "item.insert", "words": [
        word("see"), word("/Users/Jo"), word("Ann/a.mov"), word("/cut"),
    ] }] });
    redact_value_in(&mut v, &roots);
    let texts: Vec<&str> = v["ops"][0]["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["text"].as_str().unwrap())
        .collect();
    // `/cut` alone is a whole string starting with `/`: the hook rule shortens it (#511).
    assert_eq!(texts, ["see", FOLDER, "a.mov", "cut"]);
    // Strings that are no words are each their own.
    let mut v = json!(["/Users/Jo", "Ann/a.mov"]);
    redact_value_in(&mut v, &roots);
    assert_eq!(v, json!(["Jo", "Ann/a.mov"]));
}
