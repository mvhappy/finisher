//! The location type and its path grammar (plan arch-schema9 Task 6.1).

use serde_json::{Value, json};

use super::{AssetLocation, AssetRoot, MAX_LOCATION_PATH_BYTES, check_location_path};

const ID: &str = "01jd8x3k5q7r9t1v3w5y7z9a2b";

fn at(root: AssetRoot, path: &str) -> AssetLocation {
    AssetLocation {
        root,
        path: path.into(),
    }
}

/// The refusal's `(code, details)`.
fn refusal(path: &str) -> (String, Value) {
    let e = check_location_path(path).expect_err(path);
    (e.code.to_string(), e.details)
}

#[test]
fn the_grammar_accepts_plain_relative_paths() {
    let longest = format!("{}/{}", "a".repeat(2047), "b".repeat(2048));
    assert_eq!(longest.len(), MAX_LOCATION_PATH_BYTES);
    for p in [
        "a",
        "clip.mp4",
        "shoot/day 1/A001.mov",
        ".hidden/..x/x..",
        "...",
        // Not normalised: either form names its own bytes.
        "Café/e\u{301}té.wav",
        "Cafe\u{301}/été.wav",
        "日本語/写真.png",
        "emoji 🎬.mp4",
        // A colon past the first component, or not after one letter, is a name.
        "a/C:b",
        "ab:c",
        longest.as_str(),
    ] {
        check_location_path(p).unwrap_or_else(|e| panic!("{p:?}: {e:?}"));
    }
}

#[test]
fn the_grammar_refuses_each_violation() {
    let too_long = "a".repeat(MAX_LOCATION_PATH_BYTES + 1);
    // Multi-byte: 4097 bytes in 2049 characters.
    let too_long_utf8 = format!("{}é", "a".repeat(MAX_LOCATION_PATH_BYTES - 1));
    let table: &[(&str, &str)] = &[
        ("", "empty"),
        (&too_long, "tooLong"),
        (&too_long_utf8, "tooLong"),
        ("/abs/clip.mp4", "absolute"),
        ("/", "absolute"),
        ("a//b", "emptyComponent"),
        ("a/", "emptyComponent"),
        (".", "dotComponent"),
        ("./a", "dotComponent"),
        ("a/./b", "dotComponent"),
        ("..", "dotComponent"),
        ("../a", "dotComponent"),
        ("a/../b", "dotComponent"),
        ("a/..", "dotComponent"),
        ("a\\b", "backslash"),
        ("a\0b", "control"),
        ("a\nb", "control"),
        ("a\tb", "control"),
        ("a\u{7f}b", "control"),
        ("a\u{85}b", "control"),
        // Windows forms.
        ("C:/media/a.mp4", "drivePrefix"),
        ("c:a.mp4", "drivePrefix"),
        ("C:", "drivePrefix"),
        ("x:/y", "drivePrefix"),
        ("C:\\media\\a.mp4", "backslash"),
        ("\\\\server\\share\\a.mp4", "backslash"),
        ("//server/share/a.mp4", "absolute"),
        ("\\\\?\\C:\\a.mp4", "backslash"),
    ];
    for &(path, reason) in table {
        let (code, details) = refusal(path);
        assert_eq!(code, "INVALID_OP", "{path:?}");
        assert_eq!(
            details,
            json!({ "field": "location.path", "reason": reason }),
            "{path:?}"
        );
    }
}

#[test]
fn every_root_round_trips_through_its_tagged_form() {
    let cases = [
        (AssetRoot::Project, json!({ "kind": "project" })),
        (
            AssetRoot::Library { id: ID.into() },
            json!({ "kind": "library", "id": ID }),
        ),
        (
            AssetRoot::Folder { id: ID.into() },
            json!({ "kind": "folder", "id": ID }),
        ),
        (AssetRoot::Legacy, json!({ "kind": "legacy" })),
    ];
    for (root, wire) in cases {
        let loc = at(root, "media/a.mp4");
        let v = serde_json::to_value(&loc).unwrap();
        assert_eq!(v, json!({ "root": wire, "path": "media/a.mp4" }));
        assert_eq!(serde_json::from_value::<AssetLocation>(v).unwrap(), loc);
    }
    for bad in [
        json!({ "root": { "kind": "remote" }, "path": "a" }),
        json!({ "root": { "kind": "library" }, "path": "a" }),
        json!({ "root": "project", "path": "a" }),
        json!({ "root": { "kind": "project" } }),
    ] {
        assert!(
            serde_json::from_value::<AssetLocation>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_location_checks_its_path_and_its_id() {
    for root in [
        AssetRoot::Project,
        AssetRoot::Library { id: ID.into() },
        AssetRoot::Folder { id: ID.into() },
    ] {
        at(root.clone(), "a/b.mp4").check().unwrap();
        at(root.clone(), "a/b.mp4").check_from_client().unwrap();
        let e = at(root.clone(), "../b.mp4").check().unwrap_err();
        assert_eq!(e.details["field"], "location.path", "{root:?}");
    }
    for id in [
        "",
        "01JD8X3K5Q7R9T1V3W5Y7Z9A2B",
        "01jd8x3k5q7r9t1v3w5y7z9a2",
        "01jd8x3k5q7r9t1v3w5y7z9a2bc",
        "81jd8x3k5q7r9t1v3w5y7z9a2b",
        "01jd8x3k5q7r9t1v3w5y7z9a2u",
        "../../etc",
    ] {
        for root in [
            AssetRoot::Library { id: id.into() },
            AssetRoot::Folder { id: id.into() },
        ] {
            let e = at(root, "a.mp4").check().expect_err(id);
            assert_eq!(e.code, "INVALID_OP");
            assert_eq!(
                e.details,
                json!({ "field": "location.root.id", "reason": "notUlid" }),
                "{id:?}"
            );
        }
    }
}

#[test]
fn legacy_is_kept_verbatim_and_refused_from_clients() {
    // Schema 8 stored any string: absolute, relative, Windows, even with `..`.
    for p in [
        "/Users/me/clip.mp4",
        "media/a.mp4",
        "C:\\media\\a.mp4",
        "../a.mp4",
        "",
    ] {
        at(AssetRoot::Legacy, p).check().unwrap();
        let e = at(AssetRoot::Legacy, p).check_from_client().unwrap_err();
        assert_eq!(e.code, "INVALID_OP");
        assert_eq!(
            e.details,
            json!({ "field": "location.root", "reason": "legacyRoot" })
        );
    }
}

#[test]
fn the_contract_schema_names_both_types() {
    let schema = crate::json_schema_with(|g| {
        g.subschema_for::<AssetLocation>();
    });
    let defs = &schema["$defs"];
    assert_eq!(
        defs["AssetLocation"]["properties"]["root"],
        json!({ "$ref": "#/$defs/AssetRoot" })
    );
    assert_eq!(defs["AssetLocation"]["required"], json!(["root", "path"]));
    let kinds: Vec<&Value> = defs["AssetRoot"]["oneOf"]
        .as_array()
        .expect("AssetRoot is a oneOf")
        .iter()
        .map(|v| &v["properties"]["kind"]["const"])
        .collect();
    assert_eq!(
        kinds,
        [
            &json!("project"),
            &json!("library"),
            &json!("folder"),
            &json!("legacy")
        ]
    );
}
