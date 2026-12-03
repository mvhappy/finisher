//! `fin` against a real `finisherd` (spawned per test in a temp `FIN_SERVER_DATA`). Tests that
//! need the server print `SKIPPED <test>: <reason>` and pass when Node or fin-node is missing.

use crate::support;
use crate::tagged;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{Server, assert_error, fin, fin_cmd, fin_env, finish, media, ok, real_tempdir};
use tagged::Tag;

/// A server, a project `<root>/film` (rate 30) and a 10 s `clip.mp4` inside it.
fn project(test: &str) -> Option<(Server, PathBuf)> {
    let server = Server::start(test)?;
    let dir = server.root.join("film");
    let created = ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    assert_eq!(created["resolved"]["dir"], dir.display().to_string());
    assert_eq!(created["project"]["rev"], 0);
    media(&dir.join("clip.mp4"), 10);
    Some((server, dir))
}

/// `base` joined with each `/`-separated part: the OS-native form fin echoes (Windows
/// absolutising turns `/` into `\`).
fn native(base: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(base.to_path_buf(), |p, part| p.join(part))
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

#[test]
fn full_editing_flow() {
    let Some((server, dir)) = project("full_editing_flow") else {
        return;
    };
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));

    let added = run(&["asset", "add", "clip.mp4"]);
    assert_eq!(added["rev"], 1);
    let t = Tag::of(&added["bindings"]["$asset"]);
    let (a1, c1) = (t.id("a1"), t.id("c1"));
    assert_eq!(added["bindings"], json!({ "$asset": a1 }));
    assert_eq!(
        added["resolved"],
        json!({ "path": s(&dir.join("clip.mp4")), "kind": "media", "duration": "10",
                "location": { "root": { "kind": "project" }, "path": "clip.mp4" } })
    );

    let first = run(&[
        "clip", "insert", "--track", "t1", "--at", "0", "--asset", &a1, "--dur", "4s",
    ]);
    assert_eq!(
        (first["rev"].clone(), first["bindings"].clone()),
        (json!(2), json!({ "$clip": c1 }))
    );
    let second = run(&[
        "clip", "insert", "--track", "t1", "--at", "end", "--asset", &a1, "--in", "4s", "--dur",
        "3s",
    ]);
    assert_eq!(second["bindings"], json!({ "$clip": t.id("c2") }));
    assert_eq!(second["resolved"]["at"], "4");
    assert_eq!(second["resolved"]["out"], "7");

    let trimmed = run(&["clip", "trim", &c1, "--end", "-1s"]);
    assert_eq!(trimmed["rev"], 4);
    assert_eq!(
        trimmed["diff"]["shifts"],
        json!([{ "track": "t1", "from": "4", "by": "-1", "op": 0 }])
    );

    let deleted = run(&["clip", "delete", &c1]);
    assert_eq!(deleted["rev"], 5);
    assert_eq!(
        deleted["diff"]["changes"],
        json!([{ "kind": "item", "id": c1, "change": "removed", "op": 0, "track": "t1" }])
    );

    let mut view = run(&["view"]);
    // The whole printed response, `ceil(chars / 4)` (its own digits included).
    let response = view
        .as_object_mut()
        .unwrap()
        .remove("responseTokens")
        .unwrap();
    assert!(response.as_u64().unwrap() > 28, "{view}");
    assert_eq!(
        view,
        t.json(
            json!({
                "rev": 5,
                "timeline": null,
                "lines": [
                    "== tl1 \"Timeline 1\" 1080x1920 30fps 00:03.0  V1=t1 A1=t2",
                    "00:00.0–00:03.0  V1  c2 clip a1 [4.0s+3.0s]",
                ],
                "elided": [],
                "lineTokens": 28,
            }),
            &["c2", "a1"]
        )
    );
    // From outside the project folder, --project finds it; status agrees with view.
    let status = ok(fin(
        &server.sd,
        &server.root,
        &["status", "--project", "film"],
    ));
    assert_eq!(status["rev"], 5);
    assert_eq!(status["assets"], json!([a1]));
    // A dry run reads the head but commits nothing.
    let dry = run(&["clip", "delete", &t.id("c2"), "--dry-run"]);
    assert_eq!(dry["dryRun"], true);
    assert_eq!(run(&["status"])["rev"], 5);
}

#[test]
fn asset_paths_resolve_to_absolute_and_are_echoed() {
    let Some((server, dir)) = project("asset_paths_resolve_to_absolute_and_are_echoed") else {
        return;
    };
    let (_home_tmp, home) = real_tempdir();
    let files = [
        ("media/rel.mp4", native(&dir, "media/rel.mp4")),
        ("~/home clip.mp4", home.join("home clip.mp4")),
        (
            "my clip with spaces.mp4",
            dir.join("my clip with spaces.mp4"),
        ),
        ("відео/кліп один.mp4", native(&dir, "відео/кліп один.mp4")),
    ];
    let mut tag: Option<Tag> = None;
    for (n, (input, expected)) in files.iter().enumerate() {
        media(expected, 2);
        let run = fin_env(
            &server.sd,
            &dir,
            &["asset", "add", input],
            &[("HOME", home.as_os_str())],
        );
        let doc = ok(run);
        assert_eq!(doc["resolved"]["path"], s(expected), "{input}");
        let t = tag.get_or_insert_with(|| Tag::of(&doc["bindings"]["$asset"]));
        assert_eq!(
            doc["bindings"]["$asset"],
            t.id(&format!("a{}", n + 1)),
            "{input}"
        );
    }
    // An absolute path passes through unchanged, and `~` in --project expands too.
    let abs = native(&dir, "відео/кліп один.mp4");
    assert_eq!(
        ok(fin(&server.sd, &dir, &["asset", "add", &s(&abs)]))["resolved"]["path"],
        s(&abs)
    );
    let with_home = |args: &[&str]| {
        ok(fin_env(
            &server.sd,
            &server.root,
            args,
            &[("HOME", home.as_os_str())],
        ))
    };
    let created = with_home(&["project", "create", "~/другий проєкт", "--name", "Second"]);
    assert_eq!(created["resolved"]["dir"], s(&home.join("другий проєкт")));
    assert_eq!(
        with_home(&["status", "--project", "~/другий проєкт"])["project"]["name"],
        "Second"
    );
}

#[test]
fn every_asset_kind_is_probed_and_added() {
    let Some((server, dir)) = project("every_asset_kind_is_probed_and_added") else {
        return;
    };
    use fin_probe::fixtures as fx;
    let opts = fx::FixtureOpts {
        seconds: 2,
        ..Default::default()
    };
    let font = |p: &Path| std::fs::write(p, fin_testfonts::test_sans()).unwrap();
    type Writer<'a> = &'a dyn Fn(&Path);
    let files: [(&str, Writer, &str, Option<&str>); 8] = [
        ("still.png", &|p| fx::write_png(p, 64, 48), "image", None),
        ("still.jpg", &|p| fx::write_jpeg(p, 64, 48), "image", None),
        ("logo.svg", &|p| fx::write_svg(p, 640, 360), "svg", None),
        (
            "lower third.lottie",
            &|p| fx::write_dotlottie(p, &fx::sample_lottie(), true),
            "lottieTemplate",
            Some("3"),
        ),
        ("Sans.ttf", &font, "font", None),
        ("grade.cube", &|p| fx::write_cube(p, 4), "lut", None),
        (
            "vo.wav",
            &|p| fx::write_wav(p, 48_000, 1, 24_000),
            "media",
            Some("1/2"),
        ),
        ("music.m4a", &|p| fx::write_m4a(p, opts), "media", Some("2")),
    ];
    let mut tag: Option<Tag> = None;
    for (n, (name, write, kind, duration)) in files.iter().enumerate() {
        let path = dir.join(name);
        write(&path);
        let added = ok(fin(&server.sd, &dir, &["asset", "add", name]));
        assert_eq!(added["rev"], n + 1, "{name}");
        let t = tag.get_or_insert_with(|| Tag::of(&added["bindings"]["$asset"]));
        assert_eq!(
            added["bindings"]["$asset"],
            t.id(&format!("a{}", n + 1)),
            "{name}"
        );
        // Arch D40: the echo names the location the record holds, too.
        let mut resolved = json!({ "path": s(&path), "kind": kind, "location": { "root": { "kind": "project" }, "path": name } });
        if let Some(d) = duration {
            resolved["duration"] = json!(d);
        }
        assert_eq!(added["resolved"], resolved, "{name}");
    }
    // A file of no supported kind is refused before anything commits.
    std::fs::write(dir.join("notes.txt"), "not an asset").unwrap();
    let run = fin(&server.sd, &dir, &["asset", "add", "notes.txt"]);
    assert_error(&run, 3, "UNSUPPORTED_CONTAINER");
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], files.len());
}

/// 6D Decision 22 (Owner question 4 (a)): `fin asset add --matte` adds a matte made elsewhere (a
/// video file with audio, which is ignored) as a `matte` asset, which `fin mask set --matte` takes;
/// the same file added plainly is `media`, which a mask refuses.
#[test]
fn asset_add_matte_then_mask_set() {
    let Some((server, dir)) = project("asset_add_matte_then_mask_set") else {
        return;
    };
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    let t = Tag::of(&run(&["asset", "add", "clip.mp4"])["bindings"]["$asset"]);
    let (a1, a2, a3, c1) = (t.id("a1"), t.id("a2"), t.id("a3"), t.id("c1"));
    support::media_av(&dir.join("matte.mp4"), 10);
    let added = run(&["asset", "add", "--matte", "matte.mp4"]);
    assert_eq!(added["bindings"], json!({ "$asset": a2 }));
    assert_eq!(
        added["resolved"],
        json!({ "path": s(&dir.join("matte.mp4")), "kind": "matte", "duration": "10",
                "location": { "root": { "kind": "project" }, "path": "matte.mp4" } })
    );
    let plain = run(&["asset", "add", "matte.mp4"]);
    assert_eq!(plain["resolved"]["kind"], "media");
    run(&[
        "clip", "insert", "--track", "t1", "--at", "0", "--asset", &a1, "--dur", "4s",
    ]);
    let masked = run(&["mask", "set", &c1, "--matte", &a2, "--feather", "2"]);
    assert_eq!(masked["rev"], 5);
    let refused = fin(&server.sd, &dir, &["mask", "set", &c1, "--matte", &a3]);
    assert_error(&refused, 3, "INVALID_OP");
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 5);
}

/// 6D Decisions 17 and 27: `fin asset add` of a Lottie template thorvg refuses (a composition
/// past the shim's 100,000 px) is refused by `asset.probe`'s `media.templateCheck`, exit 3 with
/// `TEMPLATE_INVALID {reason: loadFailed}`, and nothing commits.
#[test]
fn probe_refuses_invalid_template() {
    let Some((server, dir)) = project("probe_refuses_invalid_template") else {
        return;
    };
    let mut bad = fin_probe::fixtures::sample_lottie();
    bad["w"] = json!(200_000);
    fin_probe::fixtures::write_dotlottie(&dir.join("bad.lottie"), &bad, true);
    let run = fin(&server.sd, &dir, &["asset", "add", "bad.lottie"]);
    assert_error(&run, 3, "TEMPLATE_INVALID");
    assert_eq!(run.json["error"]["details"]["reason"], "loadFailed");
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 0);
}

#[test]
fn missing_media_is_asset_not_found_with_the_resolved_path() {
    let Some((server, dir)) = project("missing_media_is_asset_not_found_with_the_resolved_path")
    else {
        return;
    };
    let run = fin(&server.sd, &dir, &["asset", "add", "nope/кліп.mp4"]);
    assert_error(&run, 3, "ASSET_NOT_FOUND");
    assert_eq!(
        run.json["error"]["details"]["path"],
        s(&native(&dir, "nope/кліп.mp4"))
    );
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 0);
}

#[test]
fn project_create_under_a_file_is_project_dir_unwritable() {
    let Some(server) = Server::start("project_create_under_a_file_is_project_dir_unwritable")
    else {
        return;
    };
    std::fs::write(server.root.join("notes.txt"), b"x").unwrap();
    let run = fin(
        &server.sd,
        &server.root,
        &["project", "create", "notes.txt/film", "--name", "Film"],
    );
    assert_error(&run, 3, "PROJECT_DIR_UNWRITABLE");
    let details = &run.json["error"]["details"];
    assert_eq!(details["path"], s(&native(&server.root, "notes.txt/film")));
    assert!(details["reason"].as_str().is_some_and(|r| !r.is_empty()));
}

#[test]
fn project_create_retry_with_idem_key_returns_the_project() {
    let Some(server) = Server::start("project_create_retry_with_idem_key_returns_the_project")
    else {
        return;
    };
    let args = [
        "project",
        "create",
        "film",
        "--name",
        "Film",
        "--idem-key",
        "create-1",
    ];
    let first = ok(fin(&server.sd, &server.root, &args));
    let again = ok(fin(&server.sd, &server.root, &args));
    assert_eq!(
        again["project"]["projectId"], first["project"]["projectId"],
        "{again}"
    );
    // Without the key, or with the key and another name: not a retry.
    assert_error(
        &fin(&server.sd, &server.root, &args[..5]),
        3,
        "PROJECT_EXISTS",
    );
    let other = [
        "project",
        "create",
        "film",
        "--name",
        "Other",
        "--idem-key",
        "create-1",
    ];
    assert_error(&fin(&server.sd, &server.root, &other), 3, "IDEM_KEY_REUSED");
    let empty = ["project", "create", "x", "--name", " ", "--idem-key", "k"];
    assert_error(&fin(&server.sd, &server.root, &empty), 3, "INVALID_NAME");
}

#[test]
fn server_down_is_exit_5() {
    let Some((mut server, dir)) = project("server_down_is_exit_5") else {
        return;
    };
    server.stop();
    for args in [
        &["status"][..],
        &["clip", "delete", "c1"],
        &["asset", "add", "clip.mp4"],
    ] {
        let run = fin(&server.sd, &dir, args);
        assert_error(&run, 5, "SERVER_UNAVAILABLE");
        assert_eq!(run.json["error"]["fix"], "start finisherd");
    }
}

#[test]
fn no_server_and_no_project_are_typed_errors() {
    let (_tmp, root) = real_tempdir();
    let sd = root.join("sd");
    // No finisherd.json at all.
    let run = fin(&sd, &root, &["status", "--project", "."]);
    assert_error(&run, 5, "SERVER_UNAVAILABLE");
    assert_eq!(run.json["error"]["fix"], "start finisherd");
    // finisherd.json names a socket nobody listens on.
    std::fs::create_dir_all(&sd).unwrap();
    let info = json!({ "pid": 1, "wsPort": 1, "socket": s(&sd.join("run").join("fin.sock")), "protocolVersion": 2 });
    std::fs::write(sd.join("finisherd.json"), info.to_string()).unwrap();
    assert_error(
        &fin(&sd, &root, &["view", "--project", "."]),
        5,
        "SERVER_UNAVAILABLE",
    );
    // FIN_SERVER overrides server data.
    let gone = root.join("gone.sock");
    let run = fin_env(
        &sd,
        &root,
        &["status", "--project", "."],
        &[("FIN_SERVER", gone.as_os_str())],
    );
    assert_error(&run, 5, "SERVER_UNAVAILABLE");
    assert_eq!(run.json["error"]["details"]["endpoint"], s(&gone));
    // No project anywhere up the tree and no --project: nothing to connect for.
    let run = fin(&sd, &root, &["clip", "delete", "c1"]);
    assert_error(&run, 3, "PROJECT_NOT_FOUND");
    let fix = run.json["error"]["fix"].as_str().unwrap();
    assert!(
        fix.contains("fin project create <dir>") && fix.contains("--project"),
        "{fix}"
    );
}

#[test]
fn same_idem_key_twice_gives_identical_output_and_one_rev() {
    let Some((server, dir)) = project("same_idem_key_twice_gives_identical_output_and_one_rev")
    else {
        return;
    };
    let added = ok(fin(&server.sd, &dir, &["asset", "add", "clip.mp4"]));
    let a1 = added["bindings"]["$asset"].as_str().unwrap();
    let args = [
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        a1,
        "--dur",
        "2s",
        "--idem-key",
        "insert-1",
    ];
    let first = fin(&server.sd, &dir, &args);
    let again = fin(&server.sd, &dir, &args);
    assert_eq!(first.code, 0, "{}", first.stdout);
    assert_eq!(first.stdout, again.stdout);
    assert_eq!(first.json["txId"], "insert-1");
    let view = ok(fin(&server.sd, &dir, &["view"]));
    assert_eq!(view["rev"], 2);
    assert_eq!(support::view_items(&view).len(), 1, "{view}");
}

#[test]
fn same_idem_key_delete_twice_replays_the_commit() {
    let Some((server, dir)) = project("same_idem_key_delete_twice_replays_the_commit") else {
        return;
    };
    let run = |args: &[&str]| fin(&server.sd, &dir, args);
    let a1 = ok(run(&["asset", "add", "clip.mp4"]))["bindings"]["$asset"].clone();
    let inserted = ok(run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        a1.as_str().unwrap(),
        "--dur",
        "2s",
    ]));
    let c1 = inserted["bindings"]["$clip"].as_str().unwrap();
    let args = ["clip", "delete", c1, "--idem-key", "delete-1"];
    let first = run(&args);
    let again = run(&args);
    assert_eq!(first.code, 0, "{}", first.stdout);
    assert_eq!(again.code, 0, "{}", again.stdout);
    assert_eq!(first.stdout, again.stdout);
    assert_eq!(ok(run(&["status"]))["rev"], 3);
    // A new key for a delete that really is invalid: the local error, nothing committed.
    let fresh = run(&["clip", "delete", c1, "--idem-key", "delete-2"]);
    assert_error(&fresh, 3, "NOT_FOUND");
    assert_eq!(fresh.json["error"]["details"]["opIndex"], 0);
    // Without a key, local validation still answers.
    assert_error(&run(&["clip", "delete", c1]), 3, "NOT_FOUND");
    assert_eq!(ok(run(&["status"]))["rev"], 3);
}

#[test]
fn idem_key_reused_for_a_different_command_is_rejected() {
    let Some((server, dir)) = project("idem_key_reused_for_a_different_command_is_rejected") else {
        return;
    };
    let run = |args: &[&str]| fin(&server.sd, &dir, args);
    let t = Tag::of(&ok(run(&["asset", "add", "clip.mp4"]))["bindings"]["$asset"]);
    let (a1, c2, c3) = (t.id("a1"), t.id("c2"), t.id("c3"));
    for _ in 0..2 {
        ok(run(&[
            "clip", "insert", "--track", "t1", "--at", "end", "--asset", &a1, "--dur", "2s",
        ]));
    }
    let delete = ["clip", "delete", &c2, "--idem-key", "k1"];
    let first = run(&delete);
    assert_eq!(first.code, 0, "{}", first.stdout);
    assert_eq!(first.json["rev"], 4);
    let insert = [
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
        "--idem-key",
        "k1",
    ];
    let reused = run(&insert);
    assert_error(&reused, 3, "IDEM_KEY_REUSED");
    let error = &reused.json["error"];
    assert_eq!(error["details"]["txId"], "k1");
    assert_eq!(error["details"]["rev"], 4);
    assert_eq!(error["details"]["committedOps"][0]["op"], "item.delete");
    assert_eq!(error["details"]["committedOps"][0]["item"], c2);
    assert_eq!(error["fix"], "use a new --idem-key for a different command");
    // The same kind of op on another clip is a different command too.
    ok(run(&[
        "clip", "insert", "--track", "t1", "--at", "end", "--asset", &a1, "--dur", "2s",
    ]));
    assert_error(
        &run(&["clip", "delete", &c3, "--idem-key", "k1"]),
        3,
        "IDEM_KEY_REUSED",
    );
    // A genuine retry still replays the original commit, byte for byte.
    let again = run(&delete);
    assert_eq!(again.code, 0, "{}", again.stdout);
    assert_eq!(first.stdout, again.stdout);
    assert_eq!(ok(run(&["status"]))["rev"], 5);
}

/// Same op kind, other args: the ops alone cannot tell (a retry's positions move), the stored
/// command-input hash can. A retry of `--at end` after another commit is still the same command.
#[test]
fn idem_key_same_key_different_args_rejected() {
    let Some((server, dir)) = project("idem_key_same_key_different_args_rejected") else {
        return;
    };
    let run = |args: &[&str]| fin(&server.sd, &dir, args);
    let a1 = ok(run(&["asset", "add", "clip.mp4"]))["bindings"]["$asset"].clone();
    let a1 = a1.as_str().unwrap();
    let at_end = [
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        a1,
        "--dur",
        "2s",
        "--idem-key",
        "k1",
    ];
    let first = run(&at_end);
    assert_eq!(first.code, 0, "{}", first.stdout);
    ok(run(&[
        "clip", "insert", "--track", "t1", "--at", "end", "--asset", a1, "--dur", "1s",
    ]));
    // The retry plans `end` at 3s now, yet it is the command that committed.
    let again = run(&at_end);
    assert_eq!(again.code, 0, "{}", again.stdout);
    assert_eq!(again.json["rev"], first.json["rev"]);
    let mut at_zero = at_end;
    at_zero[5] = "0";
    assert_error(&run(&at_zero), 3, "IDEM_KEY_REUSED");
    let mut longer = at_end;
    longer[9] = "3s";
    assert_error(&run(&longer), 3, "IDEM_KEY_REUSED");
    assert_eq!(ok(run(&["status"]))["rev"], 3);
}

#[test]
fn idem_key_with_a_locally_invalid_step_keeps_the_servers_conflict() {
    let Some((server, dir)) =
        project("idem_key_with_a_locally_invalid_step_keeps_the_servers_conflict")
    else {
        return;
    };
    let a1 = ok(fin(&server.sd, &dir, &["asset", "add", "clip.mp4"]))["bindings"]["$asset"].clone();
    let inserted = ok(fin(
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
            a1.as_str().unwrap(),
            "--dur",
            "2s",
        ],
    ));
    let c1 = inserted["bindings"]["$clip"].as_str().unwrap();
    // Locally invalid (c1 is only 2 s long), so it is deferred and sent because of the key...
    let gate = server.root.join("gate");
    let args = ["clip", "trim", c1, "--end", "-10s", "--idem-key", "trim-1"];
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
    // ...but c1 is deleted before it commits, so the server's answer is a rebase conflict.
    ok(fin(&server.sd, &dir, &["clip", "delete", c1]));
    std::fs::write(&gate, b"").unwrap();
    let run = finish(&args, writer.wait_with_output().unwrap());
    assert_error(&run, 4, "CONFLICT");
    assert_eq!(run.json["error"]["details"]["txId"], "trim-1");
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 3);
}

#[test]
fn concurrent_inserts_on_one_snapshot_both_commit_rebased() {
    let Some((server, dir)) = project("concurrent_inserts_on_one_snapshot_both_commit_rebased")
    else {
        return;
    };
    let a1 = ok(fin(&server.sd, &dir, &["asset", "add", "clip.mp4"]))["bindings"]["$asset"].clone();
    let gate = server.root.join("gate");
    let args = [
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        a1.as_str().unwrap(),
        "--dur",
        "1s",
    ];
    let children: Vec<_> = (0..2)
        .map(|_| {
            fin_cmd(&server.sd, &dir, &args)
                .env("FIN_TEST_COMMIT_GATE", &gate)
                .spawn()
                .unwrap()
        })
        .collect();
    // Both have read the snapshot (rev 1) and wait before committing; then let them race.
    let deadline = Instant::now() + Duration::from_secs(30);
    let ready = || {
        std::fs::read_dir(&server.root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("gate.ready."))
            .count()
    };
    while ready() < 2 {
        assert!(
            Instant::now() < deadline,
            "writers never reached the commit gate"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(&gate, b"").unwrap();
    let mut docs: Vec<Value> = children
        .into_iter()
        .map(|c| ok(finish(&args, c.wait_with_output().unwrap())))
        .collect();
    docs.sort_by_key(|d| d["rev"].as_u64());
    assert_eq!(
        (docs[0]["rev"].clone(), docs[1]["rev"].clone()),
        (json!(2), json!(3))
    );
    assert_eq!(docs[0]["resolved"]["at"], "0");
    let view = ok(fin(&server.sd, &dir, &["view", "--track", "t1"]));
    let clips = support::view_items(&view);
    assert_eq!(clips.len(), 2, "{view}");
    assert_eq!(
        (clips[0].1.as_str(), clips[0].2.as_str()),
        ("00:00.0", "00:01.0")
    );
    assert_eq!(
        (clips[1].1.as_str(), clips[1].2.as_str()),
        ("00:01.0", "00:02.0")
    );
    // The later writer echoes where its clip actually landed after the rebase.
    let later = docs[1]["bindings"]["$clip"].as_str().unwrap();
    let landed = clips.iter().find(|c| c.0 == later).unwrap();
    let at: u32 = docs[1]["resolved"]["at"].as_str().unwrap().parse().unwrap();
    assert_eq!(format!("00:{at:02}.0"), landed.1);
}

#[test]
fn project_status_prints_json() {
    let Some((server, dir)) = project("project_status_prints_json") else {
        return;
    };
    let run = |args: &[&str]| fin(&server.sd, &dir, args);
    ok(run(&["asset", "add", "clip.mp4"]));
    let status = ok(run(&["project", "status"]));
    let st = &status["projectStatus"];
    // Per branch (U2 stage 3 Task 12): `leases` by branch id and the server's `beat`.
    assert_eq!(st["leases"]["main"]["state"], "held", "{status}");
    assert!(
        st.get("lease").is_none() && st.get("leaseCheck").is_none(),
        "{status}"
    );
    assert!(st["beat"]["ageServerMs"].is_i64(), "{status}");
    assert_eq!(st["beat"]["check"], Value::Null);
    assert_eq!(st["readOnly"], Value::Null);
    assert_eq!(st["busy"], Value::Null);
    assert_eq!(st["storage"], "local");
    assert_eq!(st["branches"][0]["head"], 1);
    assert!(st["incarnation"].as_str().is_some_and(|i| !i.is_empty()));
    // From outside the folder too.
    let outside = ok(fin(
        &server.sd,
        &server.root,
        &["project", "status", "--project", "film"],
    ));
    assert_eq!(outside["projectStatus"]["projectId"], st["projectId"]);

    let held = ok(run(&["project", "takeover"]));
    assert_eq!(held["projectStatus"]["leases"]["main"]["state"], "held");
    // `--branch` names the lease taken over (default `main`), resolved to its id first.
    let side = ok(run(&["branch", "new", "side"]))["branchInfo"]["id"].clone();
    let side = side.as_str().unwrap().to_string();
    let took = ok(run(&["project", "takeover", "--branch", "side"]));
    assert_eq!(
        took["projectStatus"]["leases"][&side]["state"], "held",
        "{took}"
    );
    assert_error(
        &run(&["project", "takeover", "--branch", "nope"]),
        3,
        "BRANCH_NOT_FOUND",
    );
    let verify = ok(run(&["project", "verify"]));
    assert_eq!(verify["report"]["ok"], true, "{verify}");
    assert!(ok(run(&["project", "compact"]))["report"].is_object());
    // 4B: the report of `project.recover`.
    let recovered = ok(run(&["project", "recover"]));
    assert_eq!(recovered["groups"], json!([]), "{recovered}");
    assert_eq!(recovered["manual"], Value::Null);
    let ack = ok(run(&["project", "acknowledge", "--rewind", "1"]));
    assert_eq!(ack, json!({ "acknowledged": false }));
    let ack = ok(run(&["project", "acknowledge", "--salvage", "nope"]));
    assert_eq!(ack, json!({ "acknowledged": false }));
    assert_error(&run(&["project", "acknowledge"]), 2, "USAGE");
    // Online, the rebuild goes through the server (it holds the database).
    let rebuilt = ok(run(&["project", "rebuild"]));
    assert_eq!(rebuilt["offline"], false, "{rebuilt}");
    assert_eq!(ok(run(&["status"]))["rev"], 1);
}

#[test]
fn read_only_commit_exits_4() {
    let Some((server, dir)) = project("read_only_commit_exits_4") else {
        return;
    };
    let a1 = ok(fin(&server.sd, &dir, &["asset", "add", "clip.mp4"]))["bindings"]["$asset"].clone();
    // A second server (its own server data) on the same folder follows, read-only.
    let Some(follower) = Server::start("read_only_commit_exits_4 (follower)") else {
        return;
    };
    let run = |args: &[&str]| fin(&follower.sd, &dir, args);
    let status = ok(run(&["project", "status"]));
    // `main`'s lease is held elsewhere: `main`'s reason, not the project's (U2 stage 3 Task 12).
    let st = &status["projectStatus"];
    assert_eq!(st["leases"]["main"]["state"], "heldElsewhere", "{status}");
    assert_eq!(st["readOnly"], Value::Null, "{status}");
    assert_eq!(st["branches"][0]["branch"], "main");
    assert_eq!(
        st["branches"][0]["readOnly"]["reason"], "LEASE_HELD",
        "{status}"
    );
    // It imports the writer's edit once exported (2 s), then refuses edits of its own.
    let deadline = Instant::now() + Duration::from_secs(20);
    while ok(run(&["status"]))["assets"] != json!([a1]) {
        assert!(Instant::now() < deadline, "the follower never imported a1");
        std::thread::sleep(Duration::from_millis(200));
    }
    // `fin status` shows `main`'s own reason, with its fix.
    let summary = ok(run(&["status"]));
    assert_eq!(summary["readOnly"]["reason"], "LEASE_HELD", "{summary}");
    assert_eq!(summary["readOnly"]["scope"], "main", "{summary}");
    assert!(
        summary["readOnly"]["fix"]
            .as_str()
            .is_some_and(|f| !f.is_empty())
    );
    assert_eq!(summary["leaseTable"][0]["lease"]["state"], "heldElsewhere");
    let refused = run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        a1.as_str().unwrap(),
        "--dur",
        "1s",
    ]);
    assert_error(&refused, 4, "PROJECT_READ_ONLY");
    assert_eq!(refused.json["error"]["details"]["reason"], "LEASE_HELD");
    // A confirmed takeover is a person's decision (5A Task 5): fin is refused...
    let human = run(&["project", "takeover", "--confirm"]);
    assert_error(&human, 7, "HUMAN_ONLY");
    assert_eq!(human.json["error"]["details"]["scope"], "project.confirm");
    // ...and the console, a person, is refused too while the holder is alive (with the typed
    // code; without it the server asks for one first).
    let id = status["projectStatus"]["projectId"]
        .as_str()
        .or_else(|| status["projectId"].as_str())
        .expect("the status names the project")
        .to_string();
    let mut console = support::console::Console::open(&follower);
    let unconfirmed = console.call(
        "project.takeover",
        json!({ "projectId": id, "confirm": true }),
    );
    assert_eq!(
        support::console::error_code(&unconfirmed).as_deref(),
        Some("CONFIRMATION_REQUIRED"),
        "{unconfirmed}"
    );
    let exit = console.confirmed(
        "project.takeover",
        json!({ "projectId": id, "confirm": true }),
    );
    assert_eq!(
        support::console::error_code(&exit).as_deref(),
        Some("LEASE_TAKEOVER_REFUSED"),
        "{exit}"
    );
    // Reads work on the follower.
    assert_eq!(ok(run(&["status"]))["assets"], json!([a1]));
}

#[test]
fn a_commit_against_a_rebuilt_database_exits_4() {
    let Some((server, dir)) = project("a_commit_against_a_rebuilt_database_exits_4") else {
        return;
    };
    let a1 = ok(fin(&server.sd, &dir, &["asset", "add", "clip.mp4"]))["bindings"]["$asset"].clone();
    // The writer reads the snapshot (and its generation), then waits at the gate...
    let gate = server.root.join("gate");
    let args = [
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        a1.as_str().unwrap(),
        "--dur",
        "1s",
    ];
    let writer = fin_cmd(&server.sd, &dir, &args)
        .env("FIN_TEST_COMMIT_GATE", &gate)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !std::fs::read_dir(&server.root)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("gate.ready."))
    {
        assert!(
            Instant::now() < deadline,
            "writer never reached the commit gate"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // ...while the database is rebuilt: what it read may not be what is there now.
    ok(fin(&server.sd, &dir, &["project", "rebuild"]));
    std::fs::write(&gate, b"").unwrap();
    let run = finish(&args, writer.wait_with_output().unwrap());
    assert_error(&run, 4, "HISTORY_REWOUND");
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 1);
    // Read again, it commits.
    ok(fin(&server.sd, &dir, &args));
}

#[test]
fn offline_rebuild_exports_unexported_commits_first() {
    let Some((mut server, dir)) = project("offline_rebuild_exports_unexported_commits_first")
    else {
        return;
    };
    // The folder takes no segments while the server runs, so the commit stays in the
    // database only (the server is killed: no flush either).
    let segments = dir.join(".finisher").join("segments");
    std::fs::create_dir_all(&segments).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&segments, std::fs::Permissions::from_mode(0o555)).unwrap();
    }
    let args = ["asset", "add", "clip.mp4", "--idem-key", "add-1"];
    let first = fin(&server.sd, &dir, &args);
    assert_eq!(first.json["rev"], 1, "{}", first.stdout);
    // The database must be free before the in-process open (#257).
    server.stop_and_release();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&segments, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // No server: fin opens the project in-process, exports what the database holds, then
    // rebuilds. Nothing is set aside: the commit is in the folder and the new database.
    let rebuilt = ok(fin(&server.sd, &dir, &["project", "rebuild"]));
    assert_eq!(rebuilt["offline"], true, "{rebuilt}");
    assert_eq!(rebuilt["report"]["salvaged"], 0, "{rebuilt}");
    assert_eq!(rebuilt["report"]["recordsTotal"], 1, "{rebuilt}");

    server.restart();
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 1);
    // The retry finds its commit: the same answer, nothing committed again.
    let retry = fin(&server.sd, &dir, &args);
    assert_eq!(retry.stdout, first.stdout);
    assert_eq!(ok(fin(&server.sd, &dir, &["status"]))["rev"], 1);
    // While a server has the project open, an in-process rebuild is never attempted: it goes
    // through the server.
    assert_eq!(
        ok(fin(&server.sd, &dir, &["project", "rebuild"]))["offline"],
        false
    );
}

#[test]
fn a_failed_verify_exits_3() {
    let Some((server, dir)) = project("a_failed_verify_exits_3") else {
        return;
    };
    ok(fin(&server.sd, &dir, &["asset", "add", "clip.mp4"]));
    let main = dir.join(".finisher").join("segments").join("main");
    let deadline = Instant::now() + Duration::from_secs(20);
    let segment = loop {
        let found = std::fs::read_dir(&main).ok().and_then(|d| {
            d.flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "fseg"))
        });
        if let Some(p) = found {
            break p;
        }
        assert!(Instant::now() < deadline, "no segment was exported");
        std::thread::sleep(Duration::from_millis(100));
    };
    // One byte of a record changes: its checksum no longer matches.
    let mut bytes = std::fs::read(&segment).unwrap();
    let i = bytes.iter().position(|b| *b == b'"').unwrap() + 1;
    bytes[i] = if bytes[i] == b'x' { b'y' } else { b'x' };
    std::fs::write(&segment, bytes).unwrap();
    let run = fin(&server.sd, &dir, &["project", "verify"]);
    assert_error(&run, 3, "VERIFY_FAILED");
    let details = &run.json["error"]["details"];
    assert_eq!(details["report"]["ok"], false, "{}", run.stdout);
    assert!(
        details["failed"]
            .as_array()
            .unwrap()
            .contains(&json!("segment_checksums")),
        "{}",
        run.stdout
    );
    assert!(
        run.json["error"]["fix"]
            .as_str()
            .unwrap()
            .contains("fin project rebuild")
    );
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
