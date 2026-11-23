//! #511 (owner decision 2026-11-23, option (a)): a plugin-bound hook payload has every string
//! value outside the project (absolute, a URL, or escaping through `..`) replaced by its file
//! name, at any depth, whatever its key; keys, numbers, booleans and null are unchanged.

use fin_core::plugin_paths::redact_value;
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
