//! Declared output schemas (arch D54, #325 Task 3): `fin schema <cmd> --output` and
//! `fin schema --outputs` export them, and with `FIN_TEST_CHECK_OUTPUT` (set by `fin_cmd` for
//! every CLI test) `fin` checks each success document, and each line of a streamed answer,
//! against the running command's declaration: a mismatch is `INTERNAL {command, at, reason}`
//! (exit 6) instead of the answer. The fixtures (`FIN_TEST_OUTPUT_FIXTURE`) exist only under
//! `test-hooks`.

use crate::support;

use std::collections::BTreeSet;
use std::process::Stdio;

use serde_json::{Value, json};
use support::agent_host::AgentHost;
use support::{assert_error, fin, fin_cmd, finish, ok, server_tests_ran_or_explicitly_skipped};

#[test]
fn server_tests_ran() {
    server_tests_ran_or_explicitly_skipped();
}

fn here() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn the_output_of_status_is_a_schema() {
    let dir = here();
    let s = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "status", "--output"],
    ));
    assert_eq!(s["type"], "object", "{s}");
    assert_eq!(s["title"], "status", "{s}");
    for k in [
        "project",
        "branch",
        "head",
        "rev",
        "timelines",
        "assets",
        "fonts",
    ] {
        assert!(s["properties"].get(k).is_some(), "{k}: {s}");
    }
    assert!(s["properties"]["deprecated"].is_object(), "{s}");
    // Word form, as the input schema takes it.
    let words = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "budget", "--output"],
    ));
    assert_eq!(words["title"], "budget", "{words}");
}

#[test]
fn the_output_of_an_untyped_command_says_so() {
    let dir = here();
    let s = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "schema.param", "--output"],
    ));
    assert_eq!(s["x-untyped"], true, "{s}");
    // `fin schema <cmd>` answers the named command's JSON Schema (#571 item 1).
    let s = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "schema", "--output"],
    ));
    assert_eq!(s["x-dynamic"], true, "{s}");
}

#[test]
fn outputs_export_lists_typed_ids() {
    let dir = here();
    let all = ok(fin(dir.path(), dir.path(), &["schema", "--outputs"]));
    assert_eq!(all["version"], 1);
    for k in ["status", "context", "budget"] {
        assert_eq!(all["outputs"][k]["type"], "object", "{k}");
    }
    assert!(all["outputs"].get("schema").is_none());
}

#[test]
fn output_flags_are_refused_where_they_mean_nothing() {
    let dir = here();
    for args in [
        &["schema", "--outputs", "status"][..],
        &["schema", "--outputs", "--registry"],
        &["schema", "--output"],
        &["schema", "param", "--output"],
    ] {
        let run = fin(dir.path(), dir.path(), args);
        assert_error(&run, 2, "USAGE");
    }
}

fn fixture(which: &str) -> std::process::Output {
    let dir = here();
    let mut cmd = fin_cmd(&dir.path().join("sd"), dir.path(), &["whoami"]);
    cmd.env("FIN_TEST_OUTPUT_FIXTURE", which)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.output().unwrap()
}

#[test]
fn a_document_matching_its_type_passes() {
    let out = finish(&["whoami"], fixture("document-ok"));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.json, json!({ "n": 1 }));
}

#[test]
fn a_key_the_type_lacks_is_internal_naming_it() {
    let run = finish(&["whoami"], fixture("document"));
    assert_error(&run, 6, "INTERNAL");
    let d = &run.json["error"]["details"];
    assert_eq!(d["command"], "fixture.document", "{d}");
    assert_eq!(d["at"], "document", "{d}");
    assert!(d["reason"].as_str().unwrap().contains("bogus"), "{d}");
}

#[test]
fn without_the_switch_nothing_is_checked() {
    let dir = here();
    let mut cmd = fin_cmd(&dir.path().join("sd"), dir.path(), &["whoami"]);
    cmd.env("FIN_TEST_OUTPUT_FIXTURE", "document")
        .env_remove("FIN_TEST_CHECK_OUTPUT");
    let run = finish(&["whoami"], cmd.output().unwrap());
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["bogus"], true);
}

#[test]
fn a_late_line_that_mismatches_ends_the_stream_with_internal() {
    let out = fixture("lines");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(out.status.code(), Some(6), "{stdout}");
    assert_eq!(lines.len(), 3, "two lines, then the error: {stdout}");
    assert_eq!(lines[0], json!({ "n": 1 }));
    assert_eq!(lines[1], json!({ "n": 2 }));
    let e = &lines[2]["error"];
    assert_eq!(e["code"], "INTERNAL", "{stdout}");
    assert_eq!(e["details"]["at"], "line 3", "{stdout}");
    assert!(
        e["details"]["reason"].as_str().unwrap().contains("bogus"),
        "{stdout}"
    );
}

/// Who runs an exercising invocation.
#[derive(Clone, Copy)]
enum By {
    /// A person, against the test server and a fixture project.
    Person,
    /// An agent session of that project.
    Session,
    /// A person's step a later row needs (an edit, say), of any command: not counted as
    /// exercising its id.
    Setup,
    /// A person's run with these lines on stdin (`fin batch`).
    Stdin(&'static str),
    /// A person's run answering JSONL (`lines_of`): each line is checked, none is bound.
    Lines,
}

/// An insert of 1 s of the project's asset (`$a1`) at the end of `t1` (a [`By::Setup`] step;
/// `--idem-key` names it).
macro_rules! insert {
    ($($pre:literal),*) => {
        &[$($pre,)* "clip", "insert", "--track", "t1", "--at", "end", "--asset", "$a1", "--dur", "1s"]
    };
}

/// Every typed output and the invocations that exercise it, switch on, run in order against
/// one project. An argument `@/…` (`@` and a JSON pointer) is that string of the previous
/// row's answer (a server-made id); `%<name>` is the id the latest answer binding `$<name>`
/// minted (or a setup step bound: `$approval`); `$a1` is the project's asset (its id carries the device tag). Each command's own tests exercise the rest of its shapes (`cli_context.rs`,
/// `cli_view.rs`, …), since the switch is on for every CLI test.
const EXERCISED: &[(&str, By, &[&str])] = &[
    ("status", By::Person, &["status"]),
    ("context", By::Person, &["context"]),
    ("context", By::Session, &["context"]),
    ("budget", By::Person, &["budget"]),
    ("budget", By::Session, &["budget"]),
    ("workspace.ls", By::Session, &["workspace", "ls"]),
    ("workspace.ls", By::Person, &["workspace", "ls", "--all"]),
    (
        "workspace.gc",
        By::Person,
        &["workspace", "gc", "--dry-run"],
    ),
    ("workspace.gc", By::Person, &["workspace", "gc"]),
    // meta
    ("whoami", By::Person, &["whoami"]),
    ("help", By::Person, &["help"]),
    ("help", By::Person, &["help", "review"]),
    // project
    ("project.list", By::Person, &["project", "list"]),
    ("project.status", By::Person, &["project", "status"]),
    ("project.verify", By::Person, &["project", "verify"]),
    ("project.compact", By::Person, &["project", "compact"]),
    ("project.recover", By::Person, &["project", "recover"]),
    ("project.takeover", By::Person, &["project", "takeover"]),
    (
        "project.acknowledge",
        By::Person,
        &["project", "acknowledge", "--rewind", "1"],
    ),
    ("project.rebuild", By::Person, &["project", "rebuild"]),
    ("project.open", By::Person, &["project", "open", "."]),
    (
        "project.create",
        By::Person,
        &["project", "create", "../film2", "--name", "Film2"],
    ),
    // read (`render --check` needs a source this machine decodes: `cli_render.rs` has one)
    ("render", By::Person, &["render", "--list-templates"]),
    // A write after `project rebuild` is judged from a read since (arch D41: the cursor read
    // before it names a history the rebuilt database may not hold, `HISTORY_REWOUND`).
    ("status", By::Person, &["status"]),
    ("clip.insert", By::Setup, insert!("--idem-key", "e1")),
    ("view", By::Person, &["view"]),
    ("look", By::Person, &["look", "--at", "0s"]),
    ("listen", By::Person, &["listen"]),
    // history
    ("checkpoint", By::Person, &["checkpoint", "c1"]),
    ("undo", By::Person, &["undo"]),
    ("redo", By::Person, &["redo"]),
    ("branch.new", By::Person, &["branch", "new", "b2"]),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "b2", "--idem-key", "e2"),
    ),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "b2", "--idem-key", "e3"),
    ),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "b2", "--idem-key", "e4"),
    ),
    ("cherry-pick", By::Person, &["cherry-pick", "e2"]),
    ("drop", By::Person, &["drop", "e3", "--from", "b2"]),
    ("merge", By::Person, &["merge", "b2"]),
    ("revert", By::Person, &["revert", "@/merge/mergeId"]),
    ("log", By::Person, &["log"]),
    ("log", By::Person, &["log", "e2"]),
    // branch
    ("branch.ls", By::Person, &["branch", "ls", "--all"]),
    (
        "branch.rename",
        By::Person,
        &["branch", "rename", "b2", "b3"],
    ),
    ("branch.default", By::Person, &["branch", "default", "b3"]),
    (
        "branch.default",
        By::Person,
        &["branch", "default", "--clear"],
    ),
    ("branch.archive", By::Person, &["branch", "archive", "b3"]),
    // review
    ("branch.new", By::Person, &["branch", "new", "r1"]),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "r1", "--idem-key", "r1e"),
    ),
    (
        "review.request",
        By::Person,
        &["--branch", "r1", "review", "request", "--title", "R1"],
    ),
    (
        "review.show",
        By::Person,
        &["review", "show", "@/review/id"],
    ),
    (
        "review.refresh",
        By::Person,
        &["review", "refresh", "@/review/id"],
    ),
    (
        "review.comment",
        By::Person,
        &["review", "comment", "@/review/id", "looks good"],
    ),
    (
        "review.decide",
        By::Person,
        &["review", "decide", "@/comment/itemId", "--accept", "r1e"],
    ),
    (
        "review.merge",
        By::Person,
        &["review", "merge", "@/review/id"],
    ),
    ("review.ls", By::Person, &["review", "ls"]),
    ("branch.new", By::Person, &["branch", "new", "r2"]),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "r2", "--idem-key", "r2e"),
    ),
    (
        "review.request",
        By::Person,
        &["--branch", "r2", "review", "request", "--title", "R2"],
    ),
    (
        "review.close",
        By::Person,
        &["review", "close", "@/review/id", "--dismissed"],
    ),
    // edits (`asset` … `style`): a write answers its delta, the command's part in `resolved`
    ("asset.add", By::Person, &["asset", "add", "logo.png"]),
    (
        "track.add",
        By::Person,
        &["track", "add", "--kind", "video"],
    ),
    (
        "image.insert",
        By::Person,
        &[
            "image", "insert", "--track", "%track", "--at", "0", "--asset", "%asset", "--dur", "1s",
        ],
    ),
    ("asset.add", By::Person, &["asset", "add", "title.lottie"]),
    (
        "graphic.insert",
        By::Person,
        &[
            "graphic",
            "insert",
            "--track",
            "%track",
            "--at",
            "end",
            "--template",
            "%asset",
        ],
    ),
    ("bin.add", By::Person, &["bin", "add", "--name", "Stills"]),
    (
        "asset.move",
        By::Person,
        &["asset", "move", "%asset", "--bin", "%bin"],
    ),
    (
        "bin.add",
        By::Person,
        &["bin", "add", "--name", "Sub", "--parent", "%bin"],
    ),
    ("bin.ls", By::Person, &["bin", "ls"]),
    ("bin.move", By::Person, &["bin", "move", "%bin"]),
    ("bin.remove", By::Person, &["bin", "remove", "%bin"]),
    ("asset.add", By::Person, &["asset", "add", "logo2.png"]),
    ("asset.remove", By::Person, &["asset", "remove", "%asset"]),
    ("asset.ls", By::Person, &["asset", "ls"]),
    (
        "asset.update",
        By::Person,
        &["asset", "update", "$a1", "clip2.mp4"],
    ),
    ("asset.reprobe", By::Person, &["asset", "reprobe", "$a1"]),
    // Arch D40: the server hashes and relinks as its system author.
    (
        "asset.hash",
        By::Person,
        &["asset", "hash", "$a1", "--wait"],
    ),
    ("asset.relink", By::Person, &["asset", "relink", "$a1"]),
    // 6E Task 28: the dry run of an unchanged file lists it, asks nothing.
    (
        "asset.refresh",
        By::Person,
        &["asset", "refresh", "$a1", "--dry-run"],
    ),
    (
        "track.add",
        By::Person,
        &["track", "add", "--kind", "video"],
    ),
    (
        "clip.insert",
        By::Person,
        &[
            "clip", "insert", "--track", "%track", "--at", "0", "--asset", "$a1", "--dur", "2s",
        ],
    ),
    (
        "clip.trim",
        By::Person,
        &["clip", "trim", "%clip", "--end", "+1s"],
    ),
    (
        "item.split",
        By::Person,
        &["item", "split", "%clip", "--at", "1s"],
    ),
    (
        "transition.set",
        By::Person,
        &[
            "transition",
            "set",
            "--between",
            "%clip",
            "%split",
            "--dur",
            "0.5s",
        ],
    ),
    (
        "transition.remove",
        By::Person,
        &["transition", "remove", "%transition"],
    ),
    (
        "item.link",
        By::Person,
        &["item", "link", "%clip", "%split"],
    ),
    ("item.unlink", By::Person, &["item", "unlink", "%link"]),
    (
        "item.trim",
        By::Person,
        &["item", "trim", "%split", "--end", "-0.5s"],
    ),
    (
        "item.slip",
        By::Person,
        &["item", "slip", "%split", "+0.25s"],
    ),
    (
        "item.slide",
        By::Person,
        &["item", "slide", "%split", "+0.25s"],
    ),
    (
        "item.move",
        By::Person,
        &["item", "move", "%split", "--to", "end"],
    ),
    ("item.delete", By::Person, &["item", "delete", "%split"]),
    (
        "effect.add",
        By::Person,
        &["effect", "add", "%clip", "blur"],
    ),
    (
        "effect.move",
        By::Person,
        &["effect", "move", "%clip", "%fx", "--index", "0"],
    ),
    ("effect.ls", By::Person, &["effect", "ls"]),
    (
        "effect.remove",
        By::Person,
        &["effect", "remove", "%clip", "%fx"],
    ),
    (
        "param.set",
        By::Person,
        &["param", "set", "%clip", "opacity", "0.5"],
    ),
    (
        "keyframe.set",
        By::Person,
        &["keyframe", "set", "%clip", "opacity", "--at", "0", "0.25"],
    ),
    (
        "keyframe.remove",
        By::Person,
        &["keyframe", "remove", "%clip", "opacity", "--at", "0"],
    ),
    (
        "asset.add",
        By::Setup,
        &["asset", "add", "matte.mp4", "--matte"],
    ),
    (
        "mask.set",
        By::Person,
        &["mask", "set", "%clip", "--matte", "%asset"],
    ),
    ("mask.remove", By::Person, &["mask", "remove", "%clip"]),
    (
        "mask.add",
        By::Person,
        &[
            "mask",
            "add",
            "%clip",
            "--shape",
            "ellipse",
            "--feather",
            "2",
        ],
    ),
    (
        "mask.update",
        By::Person,
        &["mask", "update", "%clip", "%mk", "--matte", "%asset"],
    ),
    (
        "mask.move",
        By::Person,
        &["mask", "move", "%clip", "%mk", "--index", "0"],
    ),
    ("mask.ls", By::Person, &["mask", "ls"]),
    ("mask.drop", By::Person, &["mask", "drop", "%clip", "%mk"]),
    ("clip.delete", By::Person, &["clip", "delete", "%clip"]),
    (
        "track.set",
        By::Person,
        &["track", "set", "%track", "name", "V9"],
    ),
    (
        "track.move",
        By::Person,
        &["track", "move", "%track", "--index", "0"],
    ),
    ("track.ls", By::Person, &["track", "ls"]),
    (
        "track.remove",
        By::Person,
        &["track", "remove", "%track", "--with-items"],
    ),
    (
        "timeline.add",
        By::Person,
        &["timeline", "add", "--name", "Nest"],
    ),
    (
        "timeline.set",
        By::Person,
        &["timeline", "set", "%timeline", "name", "Nest2"],
    ),
    (
        "track.add",
        By::Setup,
        &["--timeline", "%timeline", "track", "add", "--kind", "video"],
    ),
    (
        "item.insert",
        By::Person,
        &[
            "item", "insert", "--track", "%track", "--at", "0", "--nested", "tl1", "--dur", "1s",
        ],
    ),
    (
        "timeline.remove",
        By::Person,
        &["timeline", "remove", "%timeline"],
    ),
    (
        "project.set",
        By::Person,
        &["project", "set", "contentLanguage", "pt-BR"],
    ),
    (
        "project.set",
        By::Person,
        &["project", "set", "contentLanguage", "--reset"],
    ),
    (
        "marker.add",
        By::Person,
        &["--dry-run", "marker", "add", "--at", "1s", "--label", "M"],
    ),
    (
        "marker.add",
        By::Person,
        &["marker", "add", "--at", "1s", "--label", "M"],
    ),
    (
        "marker.set",
        By::Person,
        &["marker", "set", "%marker", "label", "N"],
    ),
    (
        "marker.remove",
        By::Person,
        &["marker", "remove", "%marker"],
    ),
    (
        "track.add",
        By::Setup,
        &["track", "add", "--kind", "caption"],
    ),
    ("style.add", By::Person, &["style", "add", "--name", "S1"]),
    (
        "style.set",
        By::Person,
        &["style", "set", "%style", "maxLines", "3"],
    ),
    ("style.ls", By::Person, &["style", "ls"]),
    (
        "caption.import",
        By::Person,
        &[
            "caption", "import", "--track", "%track", "--words", "w.json", "--style", "%style",
        ],
    ),
    (
        "caption.set-text",
        By::Person,
        &["caption", "set-text", "%cap1", "Hi there"],
    ),
    (
        "caption.split",
        By::Person,
        &["caption", "split", "%cap1", "--word", "1"],
    ),
    (
        "caption.merge",
        By::Person,
        &["caption", "merge", "%cap1", "%cap"],
    ),
    (
        "caption.style",
        By::Person,
        &["caption", "style", "%cap1", "%style"],
    ),
    ("style.add", By::Setup, &["style", "add", "--name", "S2"]),
    ("style.remove", By::Person, &["style", "remove", "%style"]),
    (
        "batch",
        By::Stdin(
            r#"{"cmd":"marker.add","args":{"at":"2s","label":"B"}}
{"cmd":"clip.insert","args":{"track":"t1","at":"end","asset":"$a1","dur":"1s"}}
{"cmd":"fonts.pin","args":{"family":"Inter","weight":400}}"#,
        ),
        &["batch"],
    ),
    ("apply", By::Person, &["apply", "spec.json"]),
    // media, cache and jobs (#325 Task 4c). `$a1` is H.264, which this host may not decode
    // (#557): the proxy, status and thumbs rows name a VP9 asset, the pcm and wave rows a WAV.
    ("media.caps", By::Person, &["media", "caps"]),
    ("media.probe", By::Person, &["media", "probe", "$a1"]),
    ("cache.status", By::Person, &["cache", "status"]),
    ("analysis.status", By::Person, &["analysis", "status"]),
    ("models.ls", By::Person, &["models", "ls"]),
    ("asset.add", By::Setup, &["asset", "add", "v.webm"]),
    (
        "media.proxy",
        By::Person,
        &["media", "proxy", "%asset", "--codec", "av1", "--no-wait"],
    ),
    ("media.status", By::Person, &["media", "status", "%asset"]),
    (
        "media.thumbs",
        By::Person,
        &["media", "thumbs", "%asset", "--at", "0", "--no-wait"],
    ),
    (
        "media.thumbs",
        By::Person,
        &["media", "thumbs", "%asset", "--strip", "--no-wait"],
    ),
    ("asset.add", By::Setup, &["asset", "add", "tone.wav"]),
    ("job.pause", By::Person, &["job", "pause", "--all"]),
    (
        "media.pcm",
        By::Person,
        &["media", "pcm", "%asset", "--no-wait"],
    ),
    ("job.show", By::Person, &["job", "show", "@/job"]),
    ("job.pause", By::Person, &["job", "pause", "@/id"]),
    ("job.ls", By::Person, &["job", "ls", "--state", "paused"]),
    ("job.resume", By::Person, &["job", "resume", "@/jobs/0/id"]),
    ("job.cancel", By::Person, &["job", "cancel", "@/jobs/0/id"]),
    ("job.resume", By::Person, &["job", "resume", "--all"]),
    (
        "media.wave",
        By::Person,
        &["media", "wave", "%asset", "--no-wait"],
    ),
    ("wait", By::Person, &["wait", "@/job", "--timeout", "120"]),
    ("media.pcm", By::Person, &["media", "pcm", "%asset"]),
    ("media.pcm", By::Person, &["media", "pcm", "%asset"]),
    ("media.wave", By::Person, &["media", "wave", "%asset"]),
    // eval
    ("eval.frame", By::Person, &["eval", "frame", "--at", "1s"]),
    (
        "eval.audio",
        By::Person,
        &["eval", "audio", "--range", "0..2s"],
    ),
    // fonts (`fonts fetch`: see UNRUN)
    ("fonts.ls", By::Person, &["fonts", "ls"]),
    ("fonts.ls", By::Person, &["fonts", "ls", "--detail"]),
    ("fonts.status", By::Person, &["fonts", "status"]),
    (
        "fonts.pin",
        By::Person,
        &[
            "--dry-run",
            "fonts",
            "pin",
            "Noto Sans",
            "--weight",
            "700",
            "--fallback",
            "0",
        ],
    ),
    (
        "fonts.pin",
        By::Person,
        &["fonts", "pin", "Noto Sans", "--weight", "700"],
    ),
    ("fonts.ls", By::Person, &["fonts", "ls", "--pinned"]),
    (
        "fonts.repin",
        By::Person,
        &["fonts", "repin", "Noto Sans|700|normal"],
    ),
    (
        "fonts.unpin",
        By::Person,
        &["fonts", "unpin", "Noto Sans|700|normal"],
    ),
    // library: `Raw` is added before the rows (a person's console step, `library.add`)
    ("library.ls", By::Person, &["library", "ls"]),
    ("library.status", By::Person, &["library", "status", "Raw"]),
    ("library.files", By::Person, &["library", "files", "Raw"]),
    (
        "library.files",
        By::Person,
        &["library", "files", "Raw", "clips", "--limit", "1"],
    ),
    (
        "library.show",
        By::Person,
        &["library", "show", "Raw", "clips/b.mov"],
    ),
    (
        "library.search",
        By::Person,
        &["library", "search", "b", "--lib", "Raw"],
    ),
    ("search", By::Person, &["search", "--limit", "1"]),
    (
        "library.scan",
        By::Person,
        &["library", "scan", "Raw", "--dir", "clips"],
    ),
    (
        "library.set",
        By::Person,
        &["library", "set", "Raw", "--poll", "300"],
    ),
    (
        "library.set",
        By::Person,
        &["library", "set", "Raw", "--kinds", "all"],
    ),
    // diagnostics (`purge` and `consent`: see UNRUN)
    ("diagnostics.show", By::Person, &["diagnostics", "show"]),
    (
        "diagnostics.export",
        By::Lines,
        &[
            "diagnostics",
            "export",
            "--kind",
            "cli.command",
            "--limit",
            "5",
        ],
    ),
    (
        "diagnostics.project",
        By::Person,
        &["diagnostics", "project", "never"],
    ),
    // plugins and registries: `team` (an `@acme/pack`, stale) is added and `@acme/pack@1.0.0`
    // installed before the rows (the console's steps). The human-only ones: see UNRUN.
    ("plugin.ls", By::Person, &["plugin", "ls"]),
    ("plugin.search", By::Person, &["plugin", "search"]),
    ("plugin.info", By::Person, &["plugin", "info", "@acme/pack"]),
    // The plan of the update the registry offers (1.1.0), read only: nothing is approved.
    (
        "plugin.plan",
        By::Person,
        &["plugin", "plan", "@acme/pack", "--update"],
    ),
    (
        "plugin.suggest",
        By::Person,
        &["plugin", "suggest", "@acme/fonts", "--reason", "their font"],
    ),
    ("plugin.commands", By::Person, &["plugin", "commands"]),
    ("plugin.files", By::Person, &["plugin", "files"]),
    ("registry.ls", By::Person, &["registry", "ls"]),
    (
        "registry.status",
        By::Person,
        &["registry", "status", "team"],
    ),
    ("registry.refresh", By::Person, &["registry", "refresh"]),
    // the session's own: an approval allowed before the rows (`$approval`), its guide, a note
    ("approval.ls", By::Session, &["approval", "ls"]),
    (
        "approval.wait",
        By::Session,
        &["approval", "wait", "%approval"],
    ),
    ("guide", By::Person, &["guide"]),
    ("guide", By::Session, &["guide"]),
    ("guide", By::Session, &["guide", "@/topics/0/slug"]),
    ("note", By::Session, &["note", "the cut runs long"]),
    // children, on the `fake` harness's scripts in spawn order ([`children`])
    (
        "agent.spawn",
        By::Session,
        &["agent", "spawn", "--role", "fixer", "--brief", "keep at it"],
    ),
    (
        "agent.interrupt",
        By::Session,
        &["agent", "interrupt", "@/session"],
    ),
    (
        "agent.resume",
        By::Session,
        &["agent", "resume", "@/session"],
    ),
    (
        "agent.rollback",
        By::Session,
        &["agent", "rollback", "@/session", "--to-run", "0"],
    ),
    ("agent.stop", By::Session, &["agent", "stop", "@/session"]),
    (
        "agent.spawn",
        By::Session,
        &["agent", "spawn", "--role", "fixer", "--brief", "and more"],
    ),
    (
        "agent.send",
        By::Session,
        &["agent", "send", "@/session", "the outro"],
    ),
    (
        "agent.spawn",
        By::Session,
        &["agent", "spawn", "--role", "fixer", "--brief", "quick one"],
    ),
    (
        "agent.wait",
        By::Session,
        &["agent", "wait", "@/session", "--timeout", "30"],
    ),
    ("agent.ls", By::Session, &["agent", "ls"]),
    ("agent.ls", By::Person, &["agent", "ls"]),
    // try (last: it moves the default branch)
    ("try", By::Person, &["try", "t1"]),
    ("clip.insert", By::Setup, insert!("--idem-key", "t1e")),
    ("try.keep", By::Person, &["try", "keep"]),
    ("try", By::Person, &["try", "t2"]),
    ("try.drop", By::Person, &["try", "drop"]),
];

/// Typed outputs no `fin` invocation can produce in a test, and why. Their types mirror the
/// server's answers to a person (the console).
const UNRUN: &[(&str, &str)] = &[
    // 8L Task 7: a file command needs an installed plugin: plugin_file.rs installs one and runs it.
    (
        "plugin.file",
        "needs an installed plugin with a file command: plugin_file.rs installs one and runs it",
    ),
    // 8C Task 20a: nothing on integration produces a transcript, so these need one seeded
    // into the analysis cache: `cli_transcript.rs` runs each (switch on) on its seeded project.
    (
        "analysis.get",
        "needs a cached transcript: cli_transcript.rs seeds one and runs it",
    ),
    (
        "analysis.marks",
        "needs a cached transcript: cli_transcript.rs seeds one and runs it",
    ),
    (
        "transcript.show",
        "needs a cached transcript: cli_transcript.rs seeds one and runs it",
    ),
    (
        "transcript.cut",
        "needs a cached transcript: cli_transcript.rs seeds one and runs it",
    ),
    (
        "transcript.keep",
        "needs a cached transcript: cli_transcript.rs seeds one and runs it",
    ),
    (
        "caption.resync",
        "needs captions from a cached transcript: cli_transcript.rs runs it",
    ),
    // 8C Task 20b: no analyzer is enabled on integration (until 8C Task 21), so a run is
    // `ANALYZER_NOT_FOUND`; `cli_transcript_run.rs` runs it (switch on) against a scripted
    // server, each answer: `ready`, `making` with its job, `making` with models.
    (
        "analysis.run",
        "no analyzer is enabled on integration until 8C Task 21: cli_transcript_run.rs runs it against a scripted server",
    ),
    (
        "models.fetch",
        "no enabled plugin names a model on integration until 8C Task 21 (the bundled speech package)",
    ),
    (
        "server.reset-id",
        "offline only: SERVER_RUNNING while a finisherd holds the server data; cli_server.rs runs it, switch on",
    ),
    (
        "cache.gc",
        "human-only (settings.admin): the server refuses fin with HUMAN_ONLY; the owner runs finisherd cache gc",
    ),
    (
        "diagnostics.purge",
        "human-only (diagnostics.admin): the server refuses fin with HUMAN_ONLY",
    ),
    (
        "diagnostics.consent",
        "human-only: every change is a person's; fin answers HUMAN_ONLY or USAGE",
    ),
    (
        "fonts.fetch",
        "needs the loopback font server's catalog: cli_fonts.rs fetches against it, switch on",
    ),
    (
        "plugin.install",
        "human-only (plugin.install): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "plugin.update",
        "human-only (plugin.install): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "plugin.rm",
        "human-only (plugin.install): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "plugin.enable",
        "human-only (plugin.admin): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "plugin.disable",
        "human-only (plugin.admin): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "plugin.agents",
        "human-only (plugin.admin): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "registry.add",
        "human-only (plugin.admin): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "registry.rm",
        "human-only (plugin.admin): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
    (
        "registry.forget",
        "human-only (plugin.admin): the server refuses fin with HUMAN_ONLY (plugin_cmd.rs)",
    ),
];

#[test]
fn every_typed_output_is_exercised() {
    let dir = here();
    let all = ok(fin(dir.path(), dir.path(), &["schema", "--outputs"]));
    let typed: BTreeSet<&str> = all["outputs"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, s)| s.get("x-dynamic").is_none())
        .map(|(k, _)| k.as_str())
        .collect();
    let run: BTreeSet<&str> = (EXERCISED.iter())
        .filter(|(_, by, _)| !matches!(by, By::Setup))
        .map(|(id, _, _)| *id)
        .collect();
    let unrun: BTreeSet<&str> = UNRUN.iter().map(|(id, _)| *id).collect();
    let both: Vec<&&str> = run.intersection(&unrun).collect();
    assert!(both.is_empty(), "run, yet listed in UNRUN: {both:?}");
    let stale: Vec<&&str> = unrun.difference(&typed).collect();
    assert!(
        stale.is_empty(),
        "listed in UNRUN but not a typed output: {stale:?}"
    );
    let listed: BTreeSet<&str> = run.union(&unrun).copied().collect();
    let missing: Vec<&&str> = typed.difference(&listed).collect();
    assert!(
        missing.is_empty(),
        "typed outputs no invocation exercises (add them to EXERCISED): {missing:?}"
    );
    let stale: Vec<&&str> = listed.difference(&typed).collect();
    assert!(stale.is_empty(), "EXERCISED lists untyped ids: {stale:?}");
}

#[test]
fn exercised_invocations_pass_their_check() {
    let Some(host) = AgentHost::start_fake("exercised_invocations_pass_their_check", &children())
    else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_fake(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let a1 = ok(host.fin(&dir, &["status"]))["assets"][0]
        .as_str()
        .unwrap()
        .to_string();
    edit_files(&dir, &a1);
    media_files(&dir);
    add_library(&host);
    add_registry(&host);
    let mut last = Value::Null;
    let mut bound = serde_json::Map::new();
    bound.insert("$approval".into(), json!(allowed_approval(&host, &s, &ws)));
    for (id, by, args) in EXERCISED {
        let args: Vec<String> = (args.iter())
            .map(|a| {
                let at = a.strip_prefix('@').filter(|at| at.starts_with('/'));
                let name = (a.strip_prefix('%'))
                    .filter(|n| n.starts_with(|c: char| c.is_ascii_lowercase()));
                match (at, name) {
                    _ if *a == "$a1" => a1.clone(),
                    (Some(at), _) => last.pointer(at).and_then(Value::as_str).map_or_else(
                        || panic!("{id} {args:?}: no string at {at} in {last}"),
                        str::to_string,
                    ),
                    (_, Some(name)) => bound
                        .get(&format!("${name}"))
                        .and_then(Value::as_str)
                        .map_or_else(
                            || panic!("{id} {args:?}: nothing bound ${name} yet: {bound:?}"),
                            str::to_string,
                        ),
                    _ => a.to_string(),
                }
            })
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let run = match by {
            By::Person | By::Setup => host.fin(&dir, &args),
            By::Session => host.agent(&s, &ws, &args),
            By::Stdin(lines) => {
                let mut cmd = support::fin_cmd(&host.server.sd, &dir, &args);
                cmd.stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let mut child = cmd.spawn().unwrap();
                let lines = lines.replace("$a1", &a1);
                std::io::Write::write_all(&mut child.stdin.take().unwrap(), lines.as_bytes())
                    .unwrap();
                finish(&args, child.wait_with_output().unwrap())
            }
            By::Lines => {
                let out = support::fin_cmd(&host.server.sd, &dir, &args)
                    .output()
                    .unwrap();
                let stdout = String::from_utf8(out.stdout).unwrap();
                assert_eq!(out.status.code(), Some(0), "{id} {args:?}: {stdout}");
                assert!(!stdout.trim().is_empty(), "{id} {args:?}: printed no lines");
                for l in stdout.lines() {
                    serde_json::from_str::<Value>(l).unwrap();
                }
                continue;
            }
        };
        if *id == "look"
            && run.code != 0
            && run.json["error"]["code"] == "GPU_UNAVAILABLE"
            && !gpu_required()
        {
            eprintln!("SKIPPED look: no GPU adapter here (set FIN_REQUIRE_GPU=1 to fail)");
            continue;
        }
        // VP9 decodes with the platform's decoder off Linux (VideoToolbox on macOS), which a VM
        // runner may lack: `fin media caps` says so, and the row is the host's, not fin's.
        if run.code != 0
            && run.json["error"]["code"] == "CODEC_UNAVAILABLE"
            && !cfg!(target_os = "linux")
            && std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1")
        {
            eprintln!(
                "SKIPPED {id}: no platform decoder here (set FIN_REQUIRE_PLATFORM_CODECS=1 to fail)"
            );
            continue;
        }
        assert_eq!(run.code, 0, "{id} {args:?}: {}", run.stdout);
        if let Some(b) = run.json.get("bindings").and_then(Value::as_object) {
            bound.extend(b.clone());
        }
        last = run.json;
    }
}

/// Whether a host without a GPU fails the `look` row instead of skipping it (as `cli_render`).
fn gpu_required() -> bool {
    std::env::var("FIN_REQUIRE_GPU").is_ok_and(|v| v == "1")
}

/// The files the media rows add: a VP9 clip (a conformance vector) and 1 s of 48 kHz stereo
/// silence.
fn media_files(dir: &std::path::Path) {
    let vp9 = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fin-codecs/tests/data/vp9/vp90-2-02-size-130x132.webm"
    );
    std::fs::copy(vp9, dir.join("v.webm")).unwrap();
    let data = vec![0u8; 48_000 * 4];
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    for n in [16u32, 1 | 2 << 16, 48_000, 48_000 * 4, 4 | 16 << 16] {
        wav.extend_from_slice(&n.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(dir.join("tone.wav"), wav).unwrap();
}

/// The library `Raw` the library rows read, added as a person does (the console's
/// `library.add`), its first scan finished.
fn add_library(host: &AgentHost) {
    let root = host.server.root.join("raw");
    for f in ["a.mov", "clips/b.mov", "clips/c.mov"] {
        let path = root.join(f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"not really media").unwrap();
    }
    let mut console = support::console::Console::open(&host.server);
    let added = console.confirmed_ok(
        "library.add",
        json!({ "root": root.to_str().unwrap(), "name": "Raw" }),
    );
    let job = added["jobView"]["id"].as_str().unwrap();
    let waited = ok(host.fin(&host.server.root, &["wait", job, "--timeout", "120"]));
    assert_eq!(waited["jobs"][0]["state"], "succeeded", "{waited}");
}

/// The `fake` harness's scripts of the children the agent rows spawn, in order: two that keep
/// working, then one whose brief runs to its end.
fn children() -> Value {
    let msg = |text: &str| json!({ "type": "message", "role": "assistant", "blocks": [{ "type": "text", "text": text }] });
    let working = json!({ "name": "working", "turns": [[{ "emit": [msg("working")] }, { "awaitAnswer": "never" }]] });
    let done = json!({ "name": "brief", "turns": [[{ "emit": [msg("done"), { "type": "turnCompleted", "stopReason": "endTurn" }] }]] });
    json!([working, working, done])
}

/// Registry `team` (`@acme/pack` 1.0.0 and 1.1.0, its metadata 40 days old) added and
/// refreshed, and `@acme/pack@1.0.0` installed, as a person does (the console).
fn add_registry(host: &AgentHost) {
    let spec = json!({ "packages": ["@acme/pack@1.0.0", "@acme/pack@1.1.0"], "ageDays": 40, "maxStaleDays": 60 });
    let (dir, sha) = support::registry::build(&host.server.root, "team", &spec);
    let mut console = support::console::Console::open(&host.server);
    console.confirmed_ok(
        "registry.add",
        json!({ "cfg": { "id": "team", "path": dir }, "root": { "kind": "sha256", "sha256": sha } }),
    );
    let refreshed = console.call("registry.refresh", json!({ "id": "team" }));
    assert_eq!(refreshed["_tag"], "Success", "{refreshed}");
    let plan = console.call(
        "plugin.plan",
        json!({ "id": "@acme/pack", "version": "1.0.0" }),
    );
    assert_eq!(plan["_tag"], "Success", "{plan}");
    let plan = &plan["value"];
    console.confirmed_ok(
        "plugin.install",
        json!({ "planId": plan["planId"], "digest": plan["digest"] }),
    );
}

/// An approval of session `s`'s, allowed by a person: a rule asks about `checkpoint`, the
/// session runs it (`APPROVAL_PENDING`), a person allows it. Its id.
fn allowed_approval(
    host: &AgentHost,
    s: &support::agent_host::Session,
    ws: &std::path::Path,
) -> String {
    host.request(json!({ "op": "ask", "sessionId": s.id, "command": "checkpoint" }));
    let asked = host.agent(s, ws, &["checkpoint", "c1"]);
    assert_error(&asked, 8, "APPROVAL_PENDING");
    let id = asked.json["error"]["details"]["approval"]
        .as_str()
        .unwrap()
        .to_string();
    host.request(json!({ "op": "answer", "id": id, "decision": "allow" }));
    id
}

/// The files the edit rows add or read, in the project folder.
fn edit_files(dir: &std::path::Path, a1: &str) {
    fin_probe::fixtures::write_png(&dir.join("logo.png"), 64, 36);
    fin_probe::fixtures::write_png(&dir.join("logo2.png"), 32, 18);
    let lottie = fin_probe::fixtures::sample_lottie();
    fin_probe::fixtures::write_dotlottie(&dir.join("title.lottie"), &lottie, true);
    // Other bytes than `$a1`'s: fp2 reads no mtime (arch D40), so a copy is `sameContent`.
    support::media(&dir.join("clip2.mp4"), 12);
    support::media(&dir.join("matte.mp4"), 10);
    let words = json!([
        { "text": "Hello", "start": 0, "end": 0.5 },
        { "text": "there", "start": "1/2", "end": "1.25" },
        { "text": "again", "start": 4.25, "end": "5" },
    ]);
    std::fs::write(dir.join("w.json"), words.to_string()).unwrap();
    let spec = json!({ "version": 1, "edits": [
        { "cmd": "marker.add", "args": { "at": "3s", "label": "A" } },
        { "cmd": "clip.insert", "args": { "track": "t1", "at": "end", "asset": a1, "dur": "1s" } },
    ] });
    std::fs::write(dir.join("spec.json"), spec.to_string()).unwrap();
}

#[test]
fn an_offline_status_passes_its_check() {
    let snap = json!({
        "rev": 3,
        "project": {
            "id": "p1", "name": "Film", "schemaVersion": 2, "rate": "30",
            "timelines": [{
                "id": "tl1", "name": "Main", "rate": "30",
                "resolution": { "width": 1920, "height": 1080 },
                "tracks": [{ "id": "t1", "kind": "video", "name": "V1", "items": [] }]
            }],
            "assets": {}
        }
    });
    let run = support::offline(&snap, &["status"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["server"], false, "{}", run.stdout);
}
