//! What a keyed retry echoes (review #48): the commit its key made, never a second, speculative
//! application of the command planned against the state that commit produced. Also the echo
//! of a commit the server rebased over a concurrent one. Against a real `finisherd`; tests
//! that need it print `SKIPPED <test>: <reason>` and pass when Node or fin-node is missing.

use crate::minted;
use crate::support;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use minted::Tag;
use serde_json::{Value, json};
use support::{Server, assert_error, fin, fin_cmd, finish, media, media_av, ok};

/// A server and a project `film` holding `av.mp4` (10 s, video and audio) as a1 and `v.mp4`
/// (10 s, video only) as a2, with c1 (a2, 0–4 s) and c2 (a2, 4–8 s) on t1; and the project's
/// device tag, which every one of those ids carries (`a1_<tag>`).
fn project(test: &str) -> Option<(Server, PathBuf, Tag)> {
    let server = Server::start(test)?;
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media_av(&dir.join("av.mp4"), 10);
    media(&dir.join("v.mp4"), 10);
    let added = ok(fin(&server.sd, &dir, &["asset", "add", "av.mp4"]));
    let tag = Tag::find(&added, "a");
    ok(fin(&server.sd, &dir, &["asset", "add", "v.mp4"]));
    for at in ["0", "end"] {
        ok(fin(
            &server.sd,
            &dir,
            &[
                "clip",
                "insert",
                "--track",
                "t1",
                "--at",
                at,
                "--asset",
                &tag.id("a2"),
                "--dur",
                "4s",
            ],
        ));
    }
    Some((server, dir, tag))
}

macro_rules! setup {
    ($name:literal) => {{
        let Some((server, dir, tag)) = project($name) else {
            return;
        };
        (server, dir, tag)
    }};
}

struct T<'a>(&'a Server, &'a PathBuf, &'a Tag);

impl T<'_> {
    /// `base` in the project's namespace (`c1` → `c1_<tag>`).
    fn id(&self, base: &str) -> String {
        self.2.id(base)
    }
    fn run(&self, args: &[&str]) -> Value {
        ok(fin(&self.0.sd, self.1, args))
    }
    fn rev(&self) -> Value {
        self.run(&["status"])["rev"].clone()
    }
    fn batch(&self, key: &str, lines: &str) -> Value {
        use std::io::Write as _;
        let args = ["--idem-key", key, "batch"];
        let mut cmd = fin_cmd(&self.0.sd, self.1, &args);
        cmd.stdin(std::process::Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(lines.as_bytes())
            .unwrap();
        ok(finish(&args, child.wait_with_output().unwrap()))
    }
    /// Runs `args` twice (and once more as a `--dry-run`): each retry answers the first commit,
    /// echo included, and changes nothing.
    fn retried(&self, args: &[&str]) -> Value {
        let first = self.run(args);
        let rev = self.rev();
        assert_eq!(rev, first["rev"]);
        let again = self.run(args);
        assert_eq!(again, first, "a retry echoes the commit");
        let mut dry = vec!["--dry-run"];
        dry.extend_from_slice(args);
        assert_eq!(self.run(&dry), first, "a dry-run retry echoes the commit");
        assert_eq!(self.rev(), rev, "a retry commits nothing");
        first
    }
}

#[test]
fn keyed_slip_retry_echoes_the_committed_source_in() {
    let (server, dir, tag) = setup!("keyed_slip_retry_echoes_the_committed_source_in");
    let t = T(&server, &dir, &tag);
    let first = t.retried(&["--idem-key", "slip-key", "item", "slip", &t.id("c1"), "+1s"]);
    assert_eq!(first["resolved"]["sourceIn"], "1", "{first}");
}

#[test]
fn keyed_trim_retry_echoes_the_committed_edge() {
    let (server, dir, tag) = setup!("keyed_trim_retry_echoes_the_committed_edge");
    let t = T(&server, &dir, &tag);
    let first = t.retried(&[
        "--idem-key",
        "trim-key",
        "item",
        "trim",
        &t.id("c1"),
        "--end",
        "+1s",
    ]);
    assert_eq!(first["resolved"]["edgePosition"], "5", "{first}");
    let clip = t.retried(&[
        "--idem-key",
        "clip-trim",
        "clip",
        "trim",
        &t.id("c2"),
        "--end",
        "-1s",
    ]);
    assert_eq!(clip["resolved"]["edgePosition"], "8", "{clip}");
}

#[test]
fn keyed_slide_and_linked_delete_retries_echo_the_commit() {
    let (server, dir, tag) = setup!("keyed_slide_and_linked_delete_retries_echo_the_commit");
    let t = T(&server, &dir, &tag);
    // c1 0–4, c2 4–8, c3 8–12: sliding c2 trims both neighbours.
    t.run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        &t.id("a2"),
        "--dur",
        "4s",
    ]);
    let slide = t.retried(&[
        "--idem-key",
        "slide-key",
        "item",
        "slide",
        &t.id("c2"),
        "+1s",
    ]);
    assert_eq!(slide["resolved"]["start"], "5", "{slide}");
    // A linked pair: the retry's echo still names both members the delete took.
    t.run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        &t.id("a1"),
        "--dur",
        "2s",
    ]);
    let delete = t.retried(&["--idem-key", "del-key", "item", "delete", &t.id("c4")]);
    assert_eq!(
        delete["resolved"]["items"],
        json!([t.id("c4"), t.id("c5")]),
        "{delete}"
    );
}

#[test]
fn keyed_batch_retry_echoes_the_commit() {
    let (server, dir, tag) = setup!("keyed_batch_retry_echoes_the_commit");
    let t = T(&server, &dir, &tag);
    let lines = format!(
        "{}\n{}\n{}\n",
        json!({"cmd": "clip.trim", "args": {"clip": t.id("c1"), "end": "+1s"}}),
        json!({"cmd": "clip.insert",
               "args": {"track": "t1", "at": "end", "asset": t.id("a2"), "dur": "1s"}}),
        json!({"cmd": "clip.trim", "args": {"clip": t.id("c2"), "end": "+1s"}}),
    );
    let lines = lines.as_str();
    let first = t.batch("batch-key", lines);
    assert_eq!(
        first["steps"][0]["resolved"]["edgePosition"], "5",
        "{first}"
    );
    assert_eq!(first["steps"][1]["resolved"]["at"], "9", "{first}");
    assert_eq!(
        first["steps"][2]["resolved"]["edgePosition"], "10",
        "{first}"
    );
    let again = t.batch("batch-key", lines);
    assert_eq!(again["rev"], first["rev"]);
    assert_eq!(again["diff"], first["diff"]);
    assert_eq!(again["bindings"], first["bindings"]);
    // Line 1's edge is not the commit's last state (line 3 rippled after it), so the commit
    // cannot tell it: null. Everything else is exactly what the first answer said.
    let mut want = first["steps"].clone();
    want[0]["resolved"]["edgePosition"] = Value::Null;
    assert_eq!(again["steps"], want);
    assert_eq!(t.rev(), first["rev"]);
}

#[test]
fn rebased_trim_echoes_the_edge_it_committed() {
    let (server, dir, tag) = setup!("rebased_trim_echoes_the_edge_it_committed");
    let gate = server.root.join("gate");
    let c1 = tag.id("c1");
    let args = ["--idem-key", "trim-1", "item", "trim", &c1, "--end", "+1s"];
    let writer = fin_cmd(&server.sd, &dir, &args)
        .env("FIN_TEST_COMMIT_GATE", &gate)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let ready = || {
        std::fs::read_dir(&server.root)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("gate.ready."))
    };
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "writer never reached the commit gate"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // Planned against c1 at 0–4 (edge 5), but a ripple insert at 0 moves c1 to 2–6 first.
    ok(fin(
        &server.sd,
        &dir,
        &[
            "clip",
            "insert",
            "--track",
            "t1",
            "--at",
            "0",
            "--asset",
            &tag.id("a2"),
            "--dur",
            "2s",
        ],
    ));
    std::fs::write(&gate, b"").unwrap();
    let first = ok(finish(&args, writer.wait_with_output().unwrap()));
    assert_eq!(first["resolved"]["edgePosition"], "7", "{first}");
    let again = ok(fin(&server.sd, &dir, &args));
    assert_eq!(again, first);
}

#[test]
fn keyed_track_add_retry_echoes_the_track_it_made() {
    let (server, dir, tag) = setup!("keyed_track_add_retry_echoes_the_track_it_made");
    let t = T(&server, &dir, &tag);
    let first = t.retried(&["--idem-key", "track-key", "track", "add", "--kind", "video"]);
    assert_eq!(first["bindings"]["$track"], t.id("t3"), "{first}");
    assert_eq!(first["resolved"]["name"], "V2", "{first}");
}

#[test]
fn keyed_image_insert_at_end_retry_echoes_where_it_landed() {
    let (server, dir, tag) = setup!("keyed_image_insert_at_end_retry_echoes_where_it_landed");
    let t = T(&server, &dir, &tag);
    fin_probe::fixtures::write_png(&dir.join("logo.png"), 64, 36);
    t.run(&["asset", "add", "logo.png"]);
    let first = t.retried(&[
        "--idem-key",
        "img-key",
        "image",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        &t.id("a3"),
        "--dur",
        "1s",
    ]);
    assert_eq!(first["resolved"]["at"], "8", "{first}");
}

#[test]
fn keyed_overwrite_insert_retry_echoes_its_split() {
    let (server, dir, tag) = setup!("keyed_overwrite_insert_retry_echoes_its_split");
    let t = T(&server, &dir, &tag);
    let first = t.retried(&[
        "--idem-key",
        "ow-key",
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "1s",
        "--asset",
        &t.id("a2"),
        "--dur",
        "1s",
        "--mode",
        "overwrite",
        "--no-audio",
    ]);
    assert_eq!(first["resolved"]["split"]["item"], t.id("c1"), "{first}");
    // With the linked-audio path the splits are a list.
    let av = t.retried(&[
        "--idem-key",
        "ow-av",
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "5s",
        "--asset",
        &t.id("a1"),
        "--dur",
        "1s",
        "--mode",
        "overwrite",
    ]);
    assert_eq!(av["resolved"]["splits"][0]["item"], t.id("c2"), "{av}");
}

#[test]
fn keyed_move_split_and_clip_delete_retries_echo_the_commit() {
    let (server, dir, tag) = setup!("keyed_move_split_and_clip_delete_retries_echo_the_commit");
    let t = T(&server, &dir, &tag);
    let split = t.retried(&[
        "--idem-key",
        "split-key",
        "item",
        "split",
        &t.id("c2"),
        "--at",
        "6s",
    ]);
    assert_eq!(split["resolved"]["at"], "6", "{split}");
    assert_eq!(
        split["resolved"]["splits"][0]["item"],
        t.id("c2"),
        "{split}"
    );
    let moved = t.retried(&[
        "--idem-key",
        "move-key",
        "item",
        "move",
        &t.id("c1"),
        "--to",
        "end",
    ]);
    assert_eq!(moved["resolved"]["at"], "8", "{moved}");
    let deleted = t.retried(&["--idem-key", "del-key", "clip", "delete", &t.id("c2")]);
    assert_eq!(deleted["resolved"]["mode"], "ripple", "{deleted}");
}

/// Revs are per branch: a retry whose default branch moved (`fin branch default`, `fin try
/// drop`) reads another branch, which may be at the commit's rev number without holding it.
/// Since D3 the key is bound to its branch: that retry is `IDEM_KEY_REUSED` (it once echoed the
/// other branch's commit), and back on the key's branch it echoes the commit.
#[test]
fn keyed_retry_after_the_default_branch_moved_is_refused_then_echoes_on_its_branch() {
    let (server, dir, tag) =
        setup!("keyed_retry_after_the_default_branch_moved_is_refused_then_echoes_on_its_branch");
    let t = T(&server, &dir, &tag);
    t.run(&["branch", "new", "side"]);
    t.run(&["branch", "default", "side"]);
    let trim = [
        "--idem-key",
        "side-trim",
        "item",
        "trim",
        &t.id("c1"),
        "--end",
        "+1s",
    ];
    let first = t.run(&trim);
    assert_eq!(first["resolved"]["edgePosition"], "5", "{first}");
    t.run(&["branch", "default", "--clear"]);
    // main reaches the commit's rev number with c1 untouched (ending at 4).
    while t.rev() != first["rev"] {
        assert!(t.rev().as_u64() < first["rev"].as_u64(), "{first}");
        t.run(&["marker", "add", "--at", "0", "--label", "x"]);
    }
    let refused = fin(&t.0.sd, t.1, &trim);
    assert_error(&refused, 3, "IDEM_KEY_REUSED");
    assert_eq!(
        refused.json["error"]["details"]["branch"],
        t.id("br1"),
        "{}",
        refused.stdout
    );
    assert_eq!(refused.json["error"]["details"]["requestedBranch"], "main");
    t.run(&["branch", "default", "side"]);
    let again = t.run(&trim);
    assert_eq!(again, first);
}

/// A keyed retry whose re-plan now fails with a state-dependent `USAGE` (an A/V insert's
/// automatic audio, once the audio track is gone) answers the commit its key made, the echo
/// built from the committed ops.
#[test]
fn keyed_single_retry_answers_commit_despite_usage() {
    let (server, dir, tag) = setup!("keyed_single_retry_answers_commit_despite_usage");
    let t = T(&server, &dir, &tag);
    let a1 = t.id("a1");
    let insert = [
        "--idem-key",
        "usage-key",
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        &a1,
        "--dur",
        "1s",
    ];
    let first = t.run(&insert);
    assert_eq!(first["resolved"]["audio"]["track"], "t2", "{first}");
    t.run(&["track", "remove", "t2", "--with-items"]);
    let head = t.rev();
    let again = t.run(&insert);
    assert_eq!(again["rev"], first["rev"], "{again}");
    assert_eq!(again["bindings"], first["bindings"], "{again}");
    assert_eq!(again["resolved"], first["resolved"], "{again}");
    assert_eq!(t.rev(), head, "a retry commits nothing");
}

/// #316 review: a keyed retry of `style set … safeZone` echoes the area the commit left (read
/// from the state after it, as the font key is), and the retry changes nothing.
#[test]
fn keyed_style_zone_retry_echoes_the_committed_area() {
    let (server, dir, tag) = setup!("keyed_style_zone_retry_echoes_the_committed_area");
    let t = T(&server, &dir, &tag);
    let added = t.run(&["style", "add", "--name", "Mine"]);
    let st = added["bindings"]["$style"].as_str().unwrap().to_string();
    let args = [
        "--idem-key",
        "zone-key",
        "style",
        "set",
        &st,
        "safeZone",
        "tiktok",
    ];
    let first = t.run(&args);
    let rev = t.rev();
    let again = t.run(&args);
    assert_eq!(t.rev(), rev, "a retry commits nothing");
    assert_eq!(again["resolved"]["safeArea"]["zone"], "tiktok", "{again}");
    assert_eq!(again["resolved"]["safeArea"]["width"], 720, "{again}");
    // `resolved.fonts` too: the commit's pins and the notes, as the first answer said (#682).
    assert!(first["resolved"]["fonts"].is_object(), "{first}");
    assert_eq!(again, first, "a retry echoes the commit");
}

/// A keyed retry of `project set contentLanguage` echoes the commit and commits nothing, a
/// `--reset` too; the record holds the one op, with the tag as given, or none to unset.
#[test]
fn keyed_project_set_retry_echoes_the_commit() {
    let (server, dir, tag) = setup!("keyed_project_set_retry_echoes_the_commit");
    let t = T(&server, &dir, &tag);
    let set = [
        "--idem-key",
        "lang-key",
        "project",
        "set",
        "contentLanguage",
        "uk",
    ];
    let first = t.retried(&set);
    assert_eq!(
        first["resolved"],
        json!({ "path": "contentLanguage", "value": "uk" }),
        "{first}"
    );
    let ops = |doc: &Value| {
        let tx_id = doc["txId"].as_str().unwrap();
        t.run(&["log", tx_id])["tx"]["ops"].clone()
    };
    assert_eq!(
        ops(&first),
        json!([{ "op": "project.setContentLanguage", "language": "uk" }])
    );
    let reset = [
        "--idem-key",
        "unset-key",
        "project",
        "set",
        "contentLanguage",
        "--reset",
    ];
    let first = t.retried(&reset);
    assert_eq!(
        first["resolved"],
        json!({ "path": "contentLanguage", "value": null }),
        "{first}"
    );
    assert_eq!(ops(&first), json!([{ "op": "project.setContentLanguage" }]));
}
