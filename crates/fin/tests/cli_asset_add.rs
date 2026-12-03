//! `fin asset add|update` against a real `finisherd` (plan 7G Task 10, Decisions 9–11; OD2–OD4,
//! OD11, OD12): a workspace file is placed into `assets/` by the server and the asset records the
//! copy; a project file is linked where it lies; the size limits answer `ASSET_TOO_LARGE` from
//! `fin`'s own pre-check, the same as the server's, without a round trip; `--source-url` and
//! `--licence` do not exist (no provenance); `fin asset update` commits `asset.update` and its
//! refusals are `ASSET_UPDATE_INVALID` with Decision 11's reasons.

use crate::support;

use std::path::{Path, PathBuf};

use fin_probe::fixtures::{self, FixtureOpts};
use serde_json::{Value, json};
use support::agent_host::{AgentHost, Session};
use support::{Server, assert_error, fin, media, media_av, offline, ok};

/// The id an `asset add` minted (device-tagged, spec 4 §4.9.1).
fn minted(run: &Value) -> String {
    run["bindings"]["$asset"]
        .as_str()
        .unwrap_or_else(|| panic!("no $asset binding in {run}"))
        .to_string()
}

/// The asset `id`'s row in `fin asset ls`.
fn asset(run: Value, id: &str) -> Value {
    run["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["id"] == id).cloned())
        .unwrap_or_else(|| panic!("no {id} in {run}"))
}

fn assets_dir(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir.join("assets"))
        .map(|r| {
            r.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A short hex name check: `assets/<stem>-<16 hex>.<ext>`.
fn is_placed(path: &str, stem: &str, ext: &str) -> bool {
    path.strip_prefix(&format!("assets/{stem}-"))
        .and_then(|r| r.strip_suffix(&format!(".{ext}")))
        .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// An agent session's host, project and workspace (a1 = `clip.mp4`, 10 s, by a person).
fn agent(test: &str) -> Option<(AgentHost, PathBuf, Session, PathBuf)> {
    let host = AgentHost::start(test)?;
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    Some((host, dir, s, ws))
}

#[test]
fn workspace_file_is_placed_and_project_file_linked() {
    let Some((host, dir, s, ws)) = agent("workspace_file_is_placed_and_project_file_linked") else {
        return;
    };
    fixtures::write_png(&ws.join("logo.png"), 64, 48);
    let original = std::fs::read(ws.join("logo.png")).unwrap();
    let a = ok(host.agent(&s, &ws, &["asset", "add", "logo.png"]));
    let path = a["resolved"]["path"].as_str().unwrap().to_string();
    assert!(is_placed(&path, "logo", "png"), "{a}");
    assert_eq!(a["resolved"]["placed"]["path"], path.as_str(), "{a}");
    assert_eq!(a["resolved"]["placed"]["copied"], true, "{a}");
    assert_eq!(std::fs::read(dir.join(&path)).unwrap(), original);
    assert_eq!(
        std::fs::read(ws.join("logo.png")).unwrap(),
        original,
        "the original is kept"
    );
    let listed = asset(ok(host.agent(&s, &ws, &["asset", "ls"])), &minted(&a));
    assert_eq!(listed["path"], path.as_str(), "{listed}");
    // A project file outside `workspace/` is linked where it lies: nothing more in `assets/`.
    std::fs::create_dir_all(dir.join("media")).unwrap();
    fixtures::write_png(&dir.join("media").join("still.png"), 8, 8);
    let linked = ok(host.agent(&s, &ws, &["asset", "add", "../../media/still.png"]));
    assert!(linked["resolved"]["placed"].is_null(), "{linked}");
    let still = linked["resolved"]["path"].as_str().unwrap();
    assert!(
        Path::new(still).is_absolute() && still.ends_with("still.png"),
        "{linked}"
    );
    assert_eq!(assets_dir(&dir).len(), 1);
}

#[test]
fn limits_before_probe() {
    let Some(server) = Server::start("limits_before_probe") else {
        return;
    };
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let big_svg = dir.join("big.svg");
    std::fs::write(&big_svg, "<svg xmlns='http://www.w3.org/2000/svg'>").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&big_svg)
        .unwrap()
        .set_len((16 << 20) + 1)
        .unwrap();
    // A placed copy (a file from the project's workspace/) keeps the 2 GiB media limit, checked
    // by the server before any byte is copied; a linked file has no media limit (#869).
    let ws = dir.join("workspace/s1");
    std::fs::create_dir_all(&ws).unwrap();
    let big_mp4 = ws.join("big.mp4");
    std::fs::write(&big_mp4, b"\0\0\0\x18ftypisom").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&big_mp4)
        .unwrap()
        .set_len((2 << 30) + 1)
        .unwrap();
    {
        let (file, kind, max) = (&big_svg, "svg", 16u64 << 20);
        let online = fin(
            &server.sd,
            &dir,
            &["asset", "add", &file.display().to_string()],
        );
        assert_error(&online, 3, "ASSET_TOO_LARGE");
        let details = &online.json["error"]["details"];
        // fin reports the resolved path: on Windows a temp dir under an 8.3 name
        // (`C:\Users\RUNNER~1`) comes back long (#228).
        let resolved = dunce::canonicalize(file).unwrap().display().to_string();
        assert_eq!(
            *details,
            json!({ "path": resolved, "size": max + 1, "max": max, "kind": kind })
        );
        // Offline (no server to ask): the same answer from fin's own pre-check.
        let off = offline(
            &support::scripted::empty_snapshot(),
            &["asset", "add", &file.display().to_string()],
        );
        assert_error(&off, 3, "ASSET_TOO_LARGE");
        assert_eq!(off.json["error"], online.json["error"]);
    }
    let placed = fin(
        &server.sd,
        &dir,
        &["asset", "add", &big_mp4.display().to_string()],
    );
    assert_error(&placed, 3, "ASSET_TOO_LARGE");
    assert_eq!(placed.json["error"]["details"]["kind"], "media");
    assert_eq!(placed.json["error"]["details"]["max"], json!(2u64 << 30));
    let linked_mp4 = dir.join("big.mp4");
    std::fs::rename(&big_mp4, &linked_mp4).unwrap();
    let linked = fin(
        &server.sd,
        &dir,
        &["asset", "add", &linked_mp4.display().to_string()],
    );
    assert_ne!(
        linked.json["error"]["code"], "ASSET_TOO_LARGE",
        "a linked media file has no size limit: {}",
        linked.stdout
    );
    assert!(assets_dir(&dir).is_empty());
}

#[test]
fn type_not_allowed() {
    let Some(server) = Server::start("type_not_allowed") else {
        return;
    };
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    std::fs::write(dir.join("tool"), b"\x7fELF\x02\x01\x01\0").unwrap();
    let run = fin(&server.sd, &dir, &["asset", "add", "tool"]);
    assert_error(&run, 3, "ASSET_TYPE_UNSUPPORTED");
    assert!(
        run.json["error"]["details"].get("detected").is_none(),
        "{}",
        run.stdout
    );
}

#[test]
fn asset_add_has_no_provenance_flags() {
    for flag in ["--source-url", "--licence", "--license"] {
        let run = offline(
            &json!({ "rev": 1, "project": {} }),
            &["asset", "add", "x.png", flag, "cc0"],
        );
        assert_error(&run, 2, "USAGE");
        let update = offline(
            &json!({ "rev": 1, "project": {} }),
            &["asset", "update", "a1", "x.png", flag, "cc0"],
        );
        assert_error(&update, 2, "USAGE");
    }
}

#[test]
fn asset_update_places_and_commits() {
    let Some((host, dir, s, ws)) = agent("asset_update_places_and_commits") else {
        return;
    };
    fixtures::write_png(&ws.join("logo.png"), 64, 48);
    let id = minted(&ok(host.agent(&s, &ws, &["asset", "add", "logo.png"])));
    fixtures::write_png(&ws.join("logo-v2.png"), 64, 48);
    let mut v2 = std::fs::read(ws.join("logo-v2.png")).unwrap();
    v2.extend_from_slice(b"v2");
    std::fs::write(ws.join("logo-v2.png"), &v2).unwrap();
    let rel = format!("workspace/{}/logo-v2.png", s.id);
    let u = ok(host.agent(&s, &ws, &["asset", "update", &id, &format!("../../{rel}")]));
    let path = u["resolved"]["path"].as_str().unwrap().to_string();
    assert!(is_placed(&path, "logo-v2", "png"), "{u}");
    assert_eq!(u["resolved"]["asset"], id.as_str());
    assert_eq!(std::fs::read(dir.join(&path)).unwrap(), v2);
    assert_eq!(
        asset(ok(host.agent(&s, &ws, &["asset", "ls"])), &id)["path"],
        path.as_str()
    );
    // Undo puts the old file back.
    ok(host.agent(&s, &ws, &["undo"]));
    let back = asset(ok(host.agent(&s, &ws, &["asset", "ls"])), &id);
    assert!(
        is_placed(back["path"].as_str().unwrap(), "logo", "png"),
        "{back}"
    );
}

#[test]
fn asset_update_links_project_file() {
    let Some(server) = Server::start("asset_update_links_project_file") else {
        return;
    };
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media(&dir.join("a.mp4"), 4);
    let id = minted(&ok(fin(&server.sd, &dir, &["asset", "add", "a.mp4"])));
    media(&dir.join("media").join("b.mp4"), 6);
    let u = ok(fin(
        &server.sd,
        &dir,
        &["asset", "update", &id, "media/b.mp4"],
    ));
    let path = dir.join("media").join("b.mp4").display().to_string();
    assert_eq!(u["resolved"]["path"], path.as_str(), "{u}");
    assert!(u["resolved"]["placed"].is_null(), "{u}");
    // The record names the file below the project folder (arch D40): `asset ls` lists its location.
    let listed = asset(ok(fin(&server.sd, &dir, &["asset", "ls"])), &id);
    assert_eq!(listed["path"], "media/b.mp4", "{listed}");
    assert_eq!(
        listed["location"],
        json!({ "root": { "kind": "project" }, "path": "media/b.mp4" })
    );
    assert!(assets_dir(&dir).is_empty());
}

/// Arch D40 (plan arch-schema9 Task 9): the server hashes a file of at most 256 MiB at probe,
/// and `fin asset add` commits that hash as the asset's `contentHash`.
#[test]
fn asset_add_commits_the_probe_content_hash() {
    let Some(server) = Server::start("asset_add_commits_the_probe_content_hash") else {
        return;
    };
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media(&dir.join("a.mp4"), 4);
    let added = ok(fin(&server.sd, &dir, &["asset", "add", "a.mp4"]));
    let tx = added["txId"]
        .as_str()
        .unwrap_or_else(|| panic!("no txId in {added}"));
    let logged = ok(fin(&server.sd, &dir, &["log", tx]));
    let bytes = std::fs::read(dir.join("a.mp4")).unwrap();
    let want = format!("blake3:{}", blake3::hash(&bytes).to_hex());
    assert_eq!(logged["tx"]["ops"][0]["op"], "asset.add", "{logged}");
    assert_eq!(
        logged["tx"]["ops"][0]["contentHash"],
        want.as_str(),
        "{logged}"
    );
}

/// `fin asset update <id> <file>`'s refusal reason.
fn refused(server: &Server, dir: &Path, id: &str, file: &str) -> Value {
    let run = fin(&server.sd, dir, &["asset", "update", id, file]);
    assert_error(&run, 3, "ASSET_UPDATE_INVALID");
    assert_eq!(run.json["error"]["details"]["asset"], id, "{}", run.stdout);
    run.json["error"]["details"].clone()
}

#[test]
fn asset_update_refusal_codes() {
    let Some(server) = Server::start("asset_update_refusal_codes") else {
        return;
    };
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media_av(&dir.join("a.mp4"), 10);
    let id = minted(&ok(fin(&server.sd, &dir, &["asset", "add", "a.mp4"])));
    ok(fin(
        &server.sd,
        &dir,
        &[
            "clip", "insert", "--track", "t1", "--at", "0", "--asset", &id, "--dur", "8s",
        ],
    ));
    let write = |name: &str, opts: FixtureOpts| {
        fixtures::write_fixture_mp4(&dir.join(name), opts);
        name.to_string()
    };
    let av = FixtureOpts {
        seconds: 10,
        ..Default::default()
    };
    fixtures::write_png(&dir.join("still.png"), 8, 8);
    assert_eq!(
        refused(&server, &dir, &id, "still.png")["reason"],
        "kindChanged"
    );
    assert_eq!(
        refused(&server, &dir, &id, "a.mp4")["reason"],
        "sameContent"
    );
    let short = refused(
        &server,
        &dir,
        &id,
        &write("short.mp4", FixtureOpts { seconds: 4, ..av }),
    );
    assert_eq!(short["reason"], "tooShort", "{short}");
    let mute = refused(
        &server,
        &dir,
        &id,
        &write("mute.mp4", FixtureOpts { audio: false, ..av }),
    );
    assert_eq!(
        (&mute["reason"], &mute["streams"]),
        (&json!("streamsMissing"), &json!(["audio"])),
        "{mute}"
    );
    let fps = refused(
        &server,
        &dir,
        &id,
        &write("fps.mp4", FixtureOpts { fps: 30, ..av }),
    );
    assert_eq!(fps["reason"], "frameRateChanged", "{fps}");
    // `layoutChanged`, `slotsMissing` and `fontPinned` need fixtures fin's tests cannot write
    // (a rotated or resized clip, a template, a second font file): fin-core's `asset_update`
    // tests hold them; the code and its reasons reach fin as these do.
    // Nothing was committed by any of them.
    let a1 = asset(ok(fin(&server.sd, &dir, &["asset", "ls"])), &id);
    assert!(a1["path"].as_str().unwrap().ends_with("a.mp4"), "{a1}");
}

/// Windows: a placed copy is a copy, never a link to the workspace file the agent can still write.
#[cfg(windows)]
#[test]
fn placed_by_copy_not_link() {
    let Some((host, dir, s, ws)) = agent("placed_by_copy_not_link") else {
        return;
    };
    fixtures::write_png(&ws.join("logo.png"), 16, 16);
    let original = std::fs::read(ws.join("logo.png")).unwrap();
    let a = ok(host.agent(&s, &ws, &["asset", "add", "logo.png"]));
    let placed = dir.join(a["resolved"]["path"].as_str().unwrap());
    assert!(std::fs::metadata(&placed).unwrap().permissions().readonly());
    std::fs::write(ws.join("logo.png"), b"changed by the agent").unwrap();
    assert_eq!(std::fs::read(&placed).unwrap(), original);
}
