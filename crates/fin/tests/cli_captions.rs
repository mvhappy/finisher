//! `fin caption import|set-text|split|merge|style` (plan 4C Task 24): offline dry runs against
//! the shared snapshot (`support::settings`), and online imports through a test-hooks
//! finisherd whose catalog is served by a loopback font server: pins planned once per tx, and
//! a block that does not fit refused (`CAPTION_OVERFLOW`) once its font is cached.

use crate::support;
use crate::tagged;

use std::path::Path;

use serde_json::{Value, json};
use support::fontserver::{self, CatalogFile, FontServer};
use support::settings::snapshot;
use support::{Run, fin, offline, ok};
use tagged::Tag;

fn run_in(dir: &Path, args: &[&str]) -> Run {
    let file = dir.join("snapshot.json");
    std::fs::write(&file, snapshot().to_string()).unwrap();
    let mut cmd = support::fin_cmd(&dir.join("no-server"), dir, args);
    cmd.env("FIN_OFFLINE_SNAPSHOT", &file);
    support::finish(args, cmd.output().unwrap())
}

fn dry(args: &[&str]) -> Value {
    let r = offline(&snapshot(), args);
    assert_eq!(r.code, 0, "{args:?}: {}", r.stdout);
    r.json
}

fn refused_in(dir: &Path, args: &[&str], exit: i32, code: &str) -> Value {
    let r = run_in(dir, args);
    assert_eq!(r.code, exit, "{args:?}: {}", r.stdout);
    assert_eq!(r.json["error"]["code"], code, "{args:?}: {}", r.stdout);
    assert!(
        r.json["error"]["fix"]
            .as_str()
            .is_some_and(|f| !f.is_empty()),
        "{}",
        r.stdout
    );
    r.json["error"].clone()
}

/// Two groups of words 3 s apart: two blocks in every preset.
fn words_file(dir: &Path) {
    let words = json!([
        { "text": "Hello", "start": 0, "end": 0.5 },
        { "text": "there", "start": "1/2", "end": "1.25" },
        { "text": "again", "start": 4.25, "end": "5" },
    ]);
    std::fs::write(dir.join("w.json"), words.to_string()).unwrap();
}

#[test]
fn caption_import_words_and_srt_make_blocks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    words_file(dir);
    let r = run_in(
        dir,
        &[
            "caption",
            "import",
            "--track",
            "t2",
            "--words",
            "w.json",
            "--style",
            "preset:bold",
            "--at",
            "10s",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    // The preset is copied into the project first (#316): `$copy`, which the captions name.
    assert_eq!(
        r.json["bindings"],
        json!({ "$cap1": "cap3", "$cap2": "cap4", "$copy": "st2" })
    );
    let resolved = &r.json["resolved"];
    assert_eq!(resolved["style"], "$copy");
    assert_eq!(resolved["items"], json!(["$cap1", "$cap2"]));
    assert_eq!(resolved["at"], "10");
    assert_eq!(resolved["words"], 3);
    assert_eq!(resolved["blocks"], 2);
    assert_eq!(resolved["mode"], "overwrite");
    assert_eq!(
        resolved["fonts"],
        json!({ "planned": [], "measured": false })
    );
    assert!(resolved.get("warnings").is_none());

    // SubRip: an overlap trimmed, a tag-only cue and a sub-frame cue dropped, all echoed.
    let srt = "1\n00:00:01,000 --> 00:00:03,000\n<i>First</i> cue\n\n\
               2\n00:00:02,500 --> 00:00:04,000\nSecond cue\n\n\
               3\n00:00:06,000 --> 00:00:07,000\n<b></b>\n\n\
               4\n00:00:08,000 --> 00:00:08,010\nblink\n";
    std::fs::write(dir.join("s.srt"), srt).unwrap();
    let r = run_in(
        dir,
        &[
            "caption", "import", "--track", "t2", "--srt", "s.srt", "--style", "st1", "--at", "10s",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    let codes: Vec<&str> = r.json["resolved"]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        ["SRT_EMPTY_CUE", "SRT_OVERLAP_TRIMMED", "SRT_SHORT_CUE"]
    );
    let first = &r.json["resolved"]["warnings"][0];
    assert!(first["details"]["line"].as_u64().is_some(), "{first}");
    assert!(first["message"].as_str().is_some(), "{first}");
    assert_eq!(r.json["resolved"]["words"], 4);
    assert!(r.json["resolved"]["blocks"].as_u64().unwrap() >= 1);

    // Refusals.
    std::fs::write(dir.join("bad.srt"), "1\n00:00:01 --> soon\nx\n").unwrap();
    let e = refused_in(
        dir,
        &[
            "caption", "import", "--track", "t2", "--srt", "bad.srt", "--style", "st1",
        ],
        3,
        "SRT_INVALID",
    );
    assert_eq!(e["details"]["line"], 2);
    std::fs::write(
        dir.join("latin1.srt"),
        b"1\n00:00:01,000 --> 00:00:02,000\ncaf\xe9\n",
    )
    .unwrap();
    refused_in(
        dir,
        &[
            "caption",
            "import",
            "--track",
            "t2",
            "--srt",
            "latin1.srt",
            "--style",
            "st1",
        ],
        3,
        "SRT_INVALID",
    );
    std::fs::write(dir.join("none.json"), "[]").unwrap();
    refused_in(
        dir,
        &[
            "caption",
            "import",
            "--track",
            "t2",
            "--words",
            "none.json",
            "--style",
            "st1",
        ],
        2,
        "USAGE",
    );
    std::fs::write(
        dir.join("odd.json"),
        r#"[{"text":"x","start":"soon","end":1}]"#,
    )
    .unwrap();
    refused_in(
        dir,
        &[
            "caption", "import", "--track", "t2", "--words", "odd.json", "--style", "st1",
        ],
        2,
        "USAGE",
    );
    refused_in(
        dir,
        &[
            "caption", "import", "--track", "t1", "--words", "w.json", "--style", "st1",
        ],
        3,
        "TRACK_KIND_MISMATCH",
    );
    refused_in(
        dir,
        &[
            "caption", "import", "--track", "t2", "--words", "w.json", "--style", "st9",
        ],
        3,
        "NOT_FOUND",
    );
}

#[test]
fn caption_edits_dry_run() {
    let doc = dry(&["caption", "set-text", "cap1", "Hi there you"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "cap1", "text": "Hi there you", "words": 3,
                "fonts": { "planned": [], "measured": false } })
    );
    let doc = dry(&["caption", "split", "cap1", "--word", "1"]);
    assert_eq!(doc["bindings"], json!({ "$cap": "cap3" }));
    let doc = dry(&["caption", "merge", "cap1", "cap2"]);
    assert_eq!(doc["resolved"]["words"], 4);
    let doc = dry(&["caption", "style", "cap2", "st1", "--set", "text.size=80px"]);
    assert_eq!(doc["resolved"]["overrides"], json!({ "text.size": 80.0 }));
    let doc = dry(&["caption", "style", "cap2", "preset:clean", "--clear"]);
    assert_eq!(doc["resolved"]["overrides"], json!({}));

    let tmp = tempfile::tempdir().unwrap();
    refused_in(
        tmp.path(),
        &["caption", "split", "cap1", "--word", "0"],
        3,
        "INVALID_RANGE",
    );
    refused_in(
        tmp.path(),
        &["caption", "style", "cap1", "st9"],
        3,
        "NOT_FOUND",
    );
    refused_in(
        tmp.path(),
        &[
            "caption",
            "style",
            "cap1",
            "st1",
            "--set",
            "text.size=2000px",
        ],
        3,
        "INVALID_RANGE",
    );
}

/// A test-hooks server whose catalog has `Test Sans` (TestSans bytes) as entry `sans`, a
/// project `film` with a caption track t3, and style st1 in Test Sans 400 (`extra` sets), and
/// the project's device tag (`t3_<tag>`, `st1_<tag>`).
fn caption_project(
    test: &str,
    fonts: &FontServer,
) -> Option<(fontserver::Fonts, std::path::PathBuf, Tag)> {
    let bytes = fin_testfonts::test_sans();
    let url = fonts.serve("sans.ttf", &bytes);
    let catalog = fontserver::catalog_json(
        "2026.11.1",
        &[CatalogFile {
            id: "sans",
            family: "Test Sans",
            weight: 400,
            bytes: &bytes,
            url,
        }],
        &["sans"],
    );
    let f = fontserver::start(test, &catalog)?;
    let (sd, root) = (&f.server.sd, &f.server.root);
    ok(fin(
        sd,
        root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let dir = root.join("film");
    let track = ok(fin(sd, &dir, &["track", "add", "--kind", "caption"]));
    let t = Tag::of(&track["bindings"]["$track"]);
    ok(fin(
        sd,
        &dir,
        &[
            "style",
            "add",
            "--name",
            "S",
            "--set",
            "text.family=Test Sans",
            "--set",
            "text.weight=400",
        ],
    ));
    Some((f, dir, t))
}

#[test]
fn caption_import_pins_fonts_once() {
    let fonts = FontServer::start();
    let Some((f, dir, t)) = caption_project("caption_import_pins_fonts_once", &fonts) else {
        return;
    };
    let sd = &f.server.sd;
    let (t3, st1) = (t.id("t3"), t.id("st1"));
    words_file(&dir);
    let first = ok(fin(
        sd,
        &dir,
        &[
            "caption", "import", "--track", &t3, "--words", "w.json", "--style", &st1,
        ],
    ));
    assert_eq!(first["bindings"]["$cap1"], t.id("cap1"));
    assert_eq!(first["bindings"]["$cap2"], t.id("cap2"));
    let planned = first["resolved"]["fonts"]["planned"].as_array().unwrap();
    assert_eq!(planned.len(), 1, "{planned:?}");
    assert_eq!(planned[0]["op"], "font.pin");
    assert_eq!(planned[0]["key"], "Test Sans|400|normal");
    assert_eq!(planned[0]["fontSource"]["entry"], "sans");
    let pin_changes = first["diff"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "font")
        .count();
    assert_eq!(pin_changes, 1, "{}", first["diff"]);
    // Pinned now: the next import plans nothing.
    let second = ok(fin(
        sd,
        &dir,
        &[
            "caption", "import", "--track", &t3, "--words", "w.json", "--style", &st1, "--at",
            "20s",
        ],
    ));
    assert_eq!(second["resolved"]["fonts"]["planned"], json!([]));
    let pins = ok(fin(sd, &dir, &["fonts", "ls", "--pinned"]));
    assert_eq!(pins["pins"][0]["key"], "Test Sans|400|normal");
    assert_eq!(
        pins["pins"][0]["captions"],
        t.json(
            json!(["cap1", "cap2", "cap3", "cap4"]),
            &["cap1", "cap2", "cap3", "cap4"]
        )
    );
}

#[test]
fn caption_import_overflow_refused_online() {
    let fonts = FontServer::start();
    let Some((f, dir, t)) = caption_project("caption_import_overflow_refused_online", &fonts)
    else {
        return;
    };
    let sd = &f.server.sd;
    let (t3, st1) = (t.id("t3"), t.id("st1"));
    // Cached first, so the commit measures.
    ok(fin(sd, &dir, &["fonts", "fetch", "sans"]));
    ok(fin(sd, &dir, &["style", "set", &st1, "text.size", "600px"]));
    ok(fin(sd, &dir, &["style", "set", &st1, "maxLines", "1"]));
    let words = json!([{ "text": "Unbreakablewordthatcannotfit", "start": 0, "end": 2 }]);
    std::fs::write(dir.join("long.json"), words.to_string()).unwrap();
    let r = fin(
        sd,
        &dir,
        &[
            "caption",
            "import",
            "--track",
            &t3,
            "--words",
            "long.json",
            "--style",
            &st1,
        ],
    );
    support::assert_error(&r, 3, "CAPTION_OVERFLOW");
    // The same words fit at the default size.
    ok(fin(
        sd,
        &dir,
        &["style", "set", &st1, "text.size", "--reset"],
    ));
    ok(fin(sd, &dir, &["style", "set", &st1, "maxChars", "40"]));
    let words = json!([{ "text": "Short", "start": 0, "end": 2 }]);
    std::fs::write(dir.join("short.json"), words.to_string()).unwrap();
    ok(fin(
        sd,
        &dir,
        &[
            "caption",
            "import",
            "--track",
            &t3,
            "--words",
            "short.json",
            "--style",
            &st1,
        ],
    ));
}

/// A batch line the server refuses at commit (`CAPTION_OVERFLOW`, after the font pin planned
/// ahead of the batch's ops) names its line.
#[test]
fn batch_caption_overflow_names_line() {
    use std::io::Write as _;
    let fonts = FontServer::start();
    let Some((f, dir, t)) = caption_project("batch_caption_overflow_names_line", &fonts) else {
        return;
    };
    let sd = &f.server.sd;
    let (t3, st1) = (t.id("t3"), t.id("st1"));
    ok(fin(sd, &dir, &["fonts", "fetch", "sans"]));
    ok(fin(sd, &dir, &["style", "set", &st1, "text.size", "600px"]));
    ok(fin(sd, &dir, &["style", "set", &st1, "maxLines", "1"]));
    let words = json!([{ "text": "Unbreakablewordthatcannotfit", "start": 0, "end": 2 }]);
    std::fs::write(dir.join("long.json"), words.to_string()).unwrap();
    let lines = [
        json!({ "cmd": "marker.add", "args": { "at": "1s", "label": "m" } }),
        json!({ "cmd": "caption.import",
                "args": { "track": t3, "words": "long.json", "style": st1 } }),
    ];
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let mut cmd = support::fin_cmd(sd, &dir, &["batch"]);
    cmd.stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let r = support::finish(&["batch"], child.wait_with_output().unwrap());
    support::assert_error(&r, 3, "CAPTION_OVERFLOW");
    assert_eq!(r.json["error"]["details"]["line"], 2, "{}", r.stdout);
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

/// #316 (arch D48): applying a built-in copies it into the project. `caption style` with a
/// preset adds its copy and names it; `style add --from preset:` copies every value with the
/// zone's area and the origin; `style set safeZone` sets the name then the area; `style set
/// safeArea` sets a custom one, whose bounds the op judges.
#[test]
fn presets_and_zones_are_copied_when_applied() {
    let doc = dry(&["caption", "style", "cap2", "preset:clean", "--clear"]);
    assert_eq!(doc["resolved"]["style"], "$copy", "{doc}");
    assert!(doc["bindings"]["$copy"].is_string(), "{doc}");
    let doc = dry(&["style", "add", "--name", "Mine", "--from", "preset:bold"]);
    let r = &doc["resolved"];
    assert_eq!(
        (&r["from"], &r["origin"]),
        (&json!("preset:bold"), &json!("preset:bold"))
    );
    assert_eq!(r["safeArea"]["zone"], "tiktok", "{doc}");
    assert_eq!(r["set"]["text.size"], 72.0, "{doc}");
    let doc = dry(&["style", "set", "st1", "safeZone", "tiktok"]);
    assert_eq!(doc["resolved"]["value"], "tiktok", "{doc}");
    assert_eq!(doc["resolved"]["safeArea"]["zone"], "tiktok", "{doc}");
    let doc = dry(&[
        "style",
        "set",
        "st1",
        "safeArea",
        "1080x1920:200,100,400,100",
    ]);
    assert_eq!(
        doc["resolved"]["safeArea"],
        json!({ "width": 1080, "height": 1920, "top": 200, "bottom": 400, "left": 100,
                "right": 100 }),
        "{doc}"
    );
    let doc = dry(&["style", "set", "st1", "safeArea", "--reset"]);
    assert_eq!(doc["resolved"]["safeArea"], Value::Null, "{doc}");

    let tmp = tempfile::tempdir().unwrap();
    refused_in(
        tmp.path(),
        &["style", "set", "st1", "safeArea", "1080x1920"],
        2,
        "USAGE",
    );
    let e = refused_in(
        tmp.path(),
        &["style", "set", "st1", "safeArea", "1080x1920:0,540,0,540"],
        3,
        "INVALID_RANGE",
    );
    assert_eq!(e["details"]["path"], "safeArea.left");
}
