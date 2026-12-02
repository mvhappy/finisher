//! `fin render`'s diagnostics (plan 6E Task 16) against a real finisherd and its `fin-workers
//! media`: the `job.done` entry of a render carries the `media` object with the video encoder,
//! and nothing the journal holds names a path, whether the export went to the default
//! destination, to an `--out` inside the project or to one outside it.
//!
//! Real renders need an adapter (lavapipe with `FIN_GPU=software`): without one they end
//! `GPU_UNAVAILABLE`, which these tests accept unless `FIN_REQUIRE_GPU=1`. The AV1 clip is made
//! by `fin-codecs`' `make_fixture` example (SVT-AV1), once per test binary.

use crate::support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;
use support::{Server, fin, fin_cmd, ok, repo_root};

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

/// One AV1 clip of 15 frames at 160x90, 30 fps, made once per test binary.
fn av1_fixture() -> &'static Path {
    static CLIP: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    &CLIP
        .get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join("clip.mp4");
            let status = Command::new("cargo")
                .args(["run", "--release", "-q", "-p", "fin-codecs"])
                .args(["--features", "testing", "--example", "make_fixture", "--"])
                .arg(&out)
                .args(["--frames", "15", "--size", "160x90", "--rate", "30"])
                .current_dir(repo_root())
                .stdin(Stdio::null())
                .status()
                .expect("cargo run make_fixture");
            assert!(status.success(), "make_fixture failed");
            (dir, out)
        })
        .1
}

/// A server with a software adapter, and a project `film` whose `tl1` (160x90) holds an AV1
/// clip over `[0, 1/2)`.
fn project(test: &str) -> Option<(Server, PathBuf)> {
    let env = vec![("FIN_GPU".to_string(), OsString::from("software"))];
    let server = Server::start_with(test, env, None)?;
    let (sd, root) = (&server.sd, &server.root);
    ok(fin(
        sd,
        root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let dir = root.join("film");
    std::fs::copy(av1_fixture(), dir.join("clip.mp4")).unwrap();
    let run = |args: &[&str]| ok(fin(sd, &dir, args));
    run(&["timeline", "set", "tl1", "resolution", "160x90"]);
    let added = run(&["asset", "add", "clip.mp4"]);
    let a1 = added["bindings"]["$asset"].as_str().unwrap();
    run(&[
        "clip", "insert", "--track", "t1", "--at", "0", "--asset", a1, "--dur", "f15",
    ]);
    Some((server, dir))
}

/// `fin render --template av1-web --json` with `extra` args: the report, or `None` without an
/// adapter (unless `FIN_REQUIRE_GPU=1`).
fn render(sd: &Path, dir: &Path, extra: &[&str]) -> Option<Value> {
    let mut args = vec!["render", "--template", "av1-web", "--json"];
    args.extend_from_slice(extra);
    let out = fin_cmd(sd, dir, &args).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let doc: Value =
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    let required = std::env::var("FIN_REQUIRE_GPU").is_ok_and(|v| v == "1");
    if doc["error"]["code"] == "GPU_UNAVAILABLE" && !required {
        eprintln!("no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
        return None;
    }
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    Some(doc)
}

/// The journal's `job.done` entries of `media.render`, polled until there are `n` (the server
/// writes an entry a moment after the job ends).
fn render_entries(sd: &Path, cwd: &Path, n: usize) -> Vec<Value> {
    let end = Instant::now() + support::HANG_GUARD;
    loop {
        let out = fin_cmd(sd, cwd, &["diagnostics", "export", "--kind", "job.done"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        let found: Vec<Value> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|e| e["payload"]["kind"] == "media.render")
            .collect();
        if found.len() >= n || Instant::now() > end {
            assert_eq!(found.len(), n, "{found:?}");
            return found;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Every file under `dir`, as (path, bytes).
fn files_under(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push((p.clone(), std::fs::read(&p).unwrap()));
        }
    }
    out
}

fn contains(hay: &[u8], needle: &str) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn job_done_media_render_has_encoder() {
    let Some((server, dir)) = project("job_done_media_render_has_encoder") else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    let Some(report) = render(sd, &dir, &[]) else {
        return;
    };
    let entries = render_entries(sd, root, 1);
    let done = &entries[0]["payload"];
    assert_eq!(done["outcome"], "succeeded", "{done}");
    let media = &done["media"];
    assert_eq!(
        media["encoder"],
        serde_json::json!({ "codec": "av1", "backend": "svt-av1", "hw": false }),
        "{done}"
    );
    // The first source decoded, every frame of the range, the template's frame.
    assert_eq!(media["codec"], "av1", "{done}");
    // The worker's first AV1 decoder: dav1d, or Media Foundation's own on Windows when it
    // decodes AV1 (#492).
    let decoders: &[&str] = if cfg!(windows) {
        &["mf-ms", "dav1d"]
    } else {
        &["dav1d"]
    };
    assert!(decoders.iter().any(|d| media["backend"] == *d), "{done}");
    assert_eq!(media["frames"], report["frames"], "{done}");
    assert_eq!(media["frames"], 15, "{done}");
    assert_eq!(media["resolution"], "sd", "{done}");
    assert_eq!(media["cacheHit"], false, "{done}");
    assert_eq!(media["copyPath"], "copy", "{done}");
    assert!(media["rtFactorMilli"].as_u64().unwrap() > 0, "{done}");
}

#[test]
fn journal_has_no_path() {
    let Some((server, dir)) = project("journal_has_no_path") else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    // A folder outside the project (and outside the server's root) with a name of its own.
    let outside = tempfile::tempdir().unwrap();
    let outside_root = dunce::canonicalize(outside.path()).unwrap();
    let outside_dir = outside_root.join("zqxfaraway5512");
    std::fs::create_dir(&outside_dir).unwrap();
    let outside_file = outside_dir.join("zqxoutside5512.mp4");
    let outside_arg = outside_file.to_str().unwrap();
    // The default destination, an `--out` inside the project, an `--out` outside it.
    let Some(default) = render(sd, &dir, &[]) else {
        return;
    };
    assert_eq!(default["file"]["external"], false, "{default}");
    let inside = render(sd, &dir, &["--out", "zqxinside5512/zqxcut5512.mp4"]).unwrap();
    assert_eq!(
        inside["file"]["path"], "zqxinside5512/zqxcut5512.mp4",
        "{inside}"
    );
    let external = render(sd, &dir, &["--out", outside_arg]).unwrap();
    assert_eq!(external["file"]["external"], true, "{external}");
    assert!(outside_file.is_file(), "{external}");
    let entries = render_entries(sd, root, 3);
    for e in &entries {
        assert_eq!(
            e["payload"]["media"]["encoder"]["backend"], "svt-av1",
            "{e}"
        );
    }
    // Everything on disk: no folder, file or directory name of any of the three exports.
    let default_path = default["file"]["path"].as_str().unwrap();
    let mut secrets = vec![
        root.display().to_string(),
        dir.display().to_string(),
        outside_root.display().to_string(),
        outside_dir.display().to_string(),
        "zqxfaraway5512".to_string(),
        "zqxoutside5512".to_string(),
        "zqxinside5512".to_string(),
        "zqxcut5512".to_string(),
        "clip.mp4".to_string(),
        default_path.to_string(),
    ];
    // The default file's name (its folders, `workspace/shared/exports`, are the project's
    // layout, the same for every project).
    secrets.extend(default_path.rsplit('/').next().map(str::to_string));
    let files = files_under(&sd.join("events"));
    assert!(!files.is_empty());
    let mut checked = 0;
    for (path, bytes) in files
        .iter()
        .filter(|(p, _)| p.file_name().is_none_or(|n| n != "key"))
    {
        checked += 1;
        for s in &secrets {
            assert!(!contains(bytes, s), "{s:?} in {}", path.display());
        }
    }
    assert!(checked > 0);
}
