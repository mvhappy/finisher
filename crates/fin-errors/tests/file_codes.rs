//! File commands' codes (plan 8L Task 1, fc §9): each row exists in the `plugins` feature at the
//! class the plan gives it, and its details are typed (raised from Tasks 4–6).

use fin_errors::{Class, find};
use serde_json::json;

#[test]
fn file_codes_registered() {
    use Class::*;
    for (code, class) in [
        ("FILE_TYPE_REFUSED", Validation),
        ("FILE_INPUT_TOO_LARGE", Validation),
        ("FILE_OUTPUT_INVALID", Conflict),
    ] {
        let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
        assert_eq!(e.feature, "plugins", "{code}");
        assert_eq!(e.class, class, "{code}");
        assert!(!e.retired, "{code}");
        assert!(!e.open, "{code}");
    }
}

#[test]
fn file_details_are_typed() {
    let ok = |code: &str, v: serde_json::Value| {
        (find(code).unwrap().check)(&v).unwrap_or_else(|m| panic!("{code} {v}: {m}"));
    };
    let bad = |code: &str, v: serde_json::Value| {
        assert!(
            (find(code).unwrap().check)(&v).is_err(),
            "{code} accepted {v}"
        );
    };
    ok(
        "FILE_TYPE_REFUSED",
        json!({"accepts": ["application/x-subrip"]}),
    );
    bad("FILE_TYPE_REFUSED", json!({}));
    bad("FILE_TYPE_REFUSED", json!({"accepts": [], "other": 1}));
    ok("FILE_INPUT_TOO_LARGE", json!({"max": 2_147_483_648_u64}));
    bad("FILE_INPUT_TOO_LARGE", json!({"max": "big"}));
    ok(
        "FILE_OUTPUT_INVALID",
        json!({"file": "cut.edl", "reason": "extension"}),
    );
    bad("FILE_OUTPUT_INVALID", json!({"file": "cut.edl"}));
    bad(
        "FILE_OUTPUT_INVALID",
        json!({"file": "cut.edl", "reason": "x", "path": "/tmp"}),
    );
    // The manifest's media-type refusals name the type.
    ok(
        "PLUGIN_MANIFEST_INVALID",
        json!({"path": "/contributes/fileCommands/0/accepts/0", "reason": "mediaType", "mediaType": "text/x-nope"}),
    );
}
