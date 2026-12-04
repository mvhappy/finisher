//! `fin render` (plan 6E Task 15, Decision 21, owner answer 12) against a real finisherd and its
//! `fin-workers media`, and against a scripted fake server where the server's own behaviour must
//! be forced (a watch ended `WATCH_LAGGING`, a `jobs.cancel` that never answers, a pack's
//! templates).
//!
//! Real renders need an adapter (lavapipe with `FIN_GPU=software`): without one they end
//! `GPU_UNAVAILABLE`, which these tests accept unless `FIN_REQUIRE_GPU=1`. The AV1 clips are
//! made by `fin-codecs`' `make_fixture` example (SVT-AV1), once per test binary.

use crate::support;

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{Server, assert_error, fin, fin_cmd, fin_env, media, ok, repo_root};

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

fn gpu_required() -> bool {
    std::env::var("FIN_REQUIRE_GPU").is_ok_and(|v| v == "1")
}

/// One AV1 clip of 15 frames at 160x90, 30 fps, made once per test binary.
fn av1_fixture() -> &'static Path {
    static CLIP: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    &CLIP
        .get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join("clip.mp4");
            let status = Command::new("cargo")
                .args([
                    "run",
                    "--release",
                    "-q",
                    "-p",
                    "fin-codecs",
                    "--features",
                    "testing",
                ])
                .args(["--example", "make_fixture", "--"])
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

/// A server with a software adapter, and a project `film` whose `tl1` (160x90 unless `tall`)
/// holds an AV1 clip over `[0, 1/2)`.
fn project(test: &str, tall: bool) -> Option<(Server, PathBuf)> {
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
    if !tall {
        run(&["timeline", "set", "tl1", "resolution", "160x90"]);
    }
    let added = run(&["asset", "add", "clip.mp4"]);
    let a1 = added["bindings"]["$asset"].as_str().unwrap();
    run(&[
        "clip", "insert", "--track", "t1", "--at", "0", "--asset", a1, "--dur", "f15",
    ]);
    Some((server, dir))
}

/// A running `fin` whose stderr lines arrive on a channel as they are written.
struct Running {
    child: Child,
    lines: Receiver<String>,
    seen: Vec<String>,
}

impl Running {
    fn spawn(mut cmd: Command) -> Running {
        let mut child = cmd.spawn().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Running {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    /// Waits up to `within` for a stderr line holding `needle`; answers it.
    fn wait_for(&mut self, needle: &str, within: Duration) -> String {
        let end = Instant::now() + within;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    self.seen.push(line.clone());
                    if line.contains(needle) {
                        return line;
                    }
                }
                Err(_) => panic!("no stderr line with {needle:?}: {:?}", self.seen),
            }
        }
    }

    /// Sends SIGINT to this `fin` (its own pid only).
    #[cfg(unix)]
    fn interrupt(&self) {
        let pid = self.child.id().to_string();
        let status = Command::new("kill").args(["-INT", &pid]).status().unwrap();
        assert!(status.success());
    }

    /// Waits for the exit (at most `within`): `(code, stdout, every stderr line)`.
    fn finish(mut self, within: Duration) -> (i32, String, Vec<String>) {
        let end = Instant::now() + within;
        let status = loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                break s;
            }
            if Instant::now() > end {
                let _ = self.child.kill();
                panic!("fin did not exit within {within:?}: {:?}", self.seen);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut out = String::new();
        std::io::Read::read_to_string(self.child.stdout.as_mut().unwrap(), &mut out).unwrap();
        while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
            self.seen.push(line);
        }
        (status.code().unwrap_or(-1), out, self.seen)
    }
}

/// The job id of the `{"render": {"job": …}}` line `fin render` writes once it submitted.
#[cfg(unix)]
fn job_of(line: &str) -> String {
    let v: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
    v["render"]["job"]
        .as_str()
        .unwrap_or_else(|| panic!("{line}"))
        .to_string()
}

#[test]
fn render_check_prints_refusals() {
    let Some(server) = Server::start("render_check_prints_refusals") else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    ok(fin(
        sd,
        root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let dir = root.join("film");
    media(&dir.join("one.mp4"), 1);
    media(&dir.join("two.mp4"), 1);
    let run = |args: &[&str]| ok(fin(sd, &dir, args));
    let a1 = run(&["asset", "add", "one.mp4"])["bindings"]["$asset"].clone();
    let a2 = run(&["asset", "add", "two.mp4"])["bindings"]["$asset"].clone();
    let (a1, a2) = (a1.as_str().unwrap(), a2.as_str().unwrap());
    run(&[
        "clip", "insert", "--track", "t1", "--at", "0", "--asset", a1, "--dur", "f10",
    ]);
    run(&[
        "clip", "insert", "--track", "t1", "--at", "f10", "--asset", a2, "--dur", "f10",
    ]);
    std::fs::remove_file(dir.join("one.mp4")).unwrap();
    std::fs::remove_file(dir.join("two.mp4")).unwrap();

    let r = fin(sd, &dir, &["render", "--check", "--template", "av1-web"]);
    assert_error(&r, 3, "ORIGINALS_MISSING");
    let lines: Vec<&str> = r.json["error"]["details"]["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("{}", r.stdout))
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    let missing: Vec<&&str> = lines
        .iter()
        .filter(|l| l.starts_with("ORIGINALS_MISSING "))
        .collect();
    assert_eq!(missing.len(), 2, "one line per asset: {lines:?}");
    assert!(
        missing[0].contains(a1) && missing[1].contains(a2),
        "{lines:?}"
    );
    // Nothing was submitted.
    assert_eq!(
        ok(fin(sd, &dir, &["job", "ls", "--kind", "media.render"]))["jobs"],
        json!([])
    );
}

#[test]
fn render_list_templates_marks_unsupported() {
    let Some(server) = Server::start("render_list_templates_marks_unsupported") else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    let doc = ok(fin(sd, root, &["render", "--list-templates"]));
    let templates = doc["templates"]
        .as_array()
        .unwrap_or_else(|| panic!("{doc}"));
    // P0 Task 8: the bundled pack's rows, named qualified, with their bare alias.
    let by = |name: &str| {
        templates
            .iter()
            .find(|t| t["alias"] == name && t["name"] == format!("@finisher/formats:{name}"))
            .unwrap_or_else(|| panic!("no {name}: {doc}"))
            .clone()
    };
    assert_eq!(by("av1-web")["supported"], true, "{doc}");
    if cfg!(target_os = "linux") {
        for name in [
            "social-9x16-1080p",
            "master-16x9-1080p",
            "master-16x9-2160p",
        ] {
            let t = by(name);
            assert_eq!(t["supported"], false, "{doc}");
            let note = t["note"].as_str().unwrap_or_default();
            assert!(
                note.contains("needs the codec plugin; try av1-web"),
                "{doc}"
            );
        }
        let lines = doc["lines"].to_string();
        assert!(
            lines.contains("social-9x16-1080p") && lines.contains("try av1-web"),
            "{doc}"
        );
    }
}

#[test]
fn render_default_template_falls_back_to_av1_web() {
    let Some((server, dir)) = project("render_default_template_falls_back", true) else {
        return;
    };
    // tl1 is 1080x1920 (9:16): `social-9x16-1080p`, which Linux cannot produce, so `av1-web`.
    let doc = ok(fin(&server.sd, &dir, &["render", "--check"]));
    if cfg!(target_os = "linux") {
        // P0 Task 8: named by the bundled pack's qualified id.
        assert_eq!(
            doc["picked"]["template"], "@finisher/formats:av1-web",
            "{doc}"
        );
        assert_eq!(
            doc["picked"]["wanted"], "@finisher/formats:social-9x16-1080p",
            "{doc}"
        );
        assert_eq!(doc["picked"]["reason"], "unsupported", "{doc}");
        let said = doc["lines"][0].as_str().unwrap_or_default();
        assert!(
            said.contains("av1-web") && said.contains("social-9x16-1080p"),
            "{doc}"
        );
    }
    assert_eq!(doc["preflight"]["refusals"], json!([]), "{doc}");
}

#[test]
fn render_no_wait_prints_job() {
    let Some((server, dir)) = project("render_no_wait_prints_job", false) else {
        return;
    };
    let (sd, dir) = (&server.sd, &dir);
    ok(fin(sd, dir, &["job", "pause", "--all"]));
    let doc = ok(fin(
        sd,
        dir,
        &["render", "--template", "av1-web", "--no-wait"],
    ));
    let id = doc["job"]
        .as_str()
        .unwrap_or_else(|| panic!("{doc}"))
        .to_string();
    // `job` is the job's id (#571 item 4).
    assert_eq!(doc["kind"], "queued", "{doc}");
    assert!(
        doc["next"]
            .as_str()
            .unwrap_or_default()
            .contains(&format!("wait {id}")),
        "{doc}"
    );
    assert_eq!(
        ok(fin(sd, dir, &["job", "cancel", &id]))["state"],
        "cancelled"
    );
}

/// Whether `doc` is a render that ended `GPU_UNAVAILABLE` here and the GPU is not required.
fn no_gpu(doc: &Value) -> bool {
    let skip = doc["error"]["code"] == "GPU_UNAVAILABLE" && !gpu_required();
    if skip {
        eprintln!("no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
    }
    skip
}

/// The `{"render": {…, phase, …}}` progress lines among `err`.
fn progress_lines(err: &[String]) -> Vec<Value> {
    err.iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["render"].get("phase").is_some())
        .collect()
}

#[test]
fn render_json_is_report_only() {
    let Some((server, dir)) = project("render_json_is_report_only", false) else {
        return;
    };
    let (sd, dir) = (&server.sd, &dir);
    let out = fin_cmd(sd, dir, &["render", "--template", "av1-web", "--json"])
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let doc: Value =
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    if no_gpu(&doc) {
        return;
    }
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    // The report alone: no job, no lines, no envelope.
    assert_eq!(doc["frames"], 15, "{doc}");
    assert_eq!(
        doc["templateRef"]["name"], "@finisher/formats:av1-web",
        "{doc}"
    );
    assert!(
        doc["video"]["encoderName"].is_string() && doc["digests"].is_object(),
        "{doc}"
    );
    assert!(
        doc.get("job").is_none() && doc.get("lines").is_none() && doc.get("ok").is_none(),
        "{doc}"
    );
    let path = doc["file"]["path"].as_str().unwrap();
    assert!(dir.join(path).is_file(), "{doc}");

    // Without --json: the file and the summary lines. An export does not replace a file on
    // Windows yet (`EXPORT_DESTINATION`), so there the first one is removed first (#228).
    if cfg!(windows) {
        std::fs::remove_file(dir.join(path)).unwrap();
    }
    let text = ok_any(fin_cmd(
        sd,
        dir,
        &["render", "--template", "av1-web", "--overwrite"],
    ));
    assert_eq!(text["file"], doc["file"], "{text}");
    let lines = text["lines"].to_string();
    assert!(
        lines.contains("15 frames") && lines.contains("av1"),
        "{text}"
    );
}

#[test]
fn render_progress_on_stderr() {
    let Some((server, dir)) = project("render_progress_on_stderr", false) else {
        return;
    };
    let (sd, dir) = (&server.sd, &dir);
    let running = Running::spawn(fin_cmd(sd, dir, &["render", "--template", "av1-web"]));
    let (code, out, err) = running.finish(Duration::from_secs(600));
    let doc: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}"));
    if no_gpu(&doc) {
        return;
    }
    assert_eq!(code, 0, "{out}\n{err:?}");
    // stdout holds the answer alone; progress is on stderr, one JSON line each.
    assert_eq!(out.trim().lines().count(), 1, "{out}");
    assert!(!out.contains("\"phase\""), "{out}");
    let progress = progress_lines(&err);
    assert!(!progress.is_empty(), "{err:?}");
    // A short render's progress is coalesced by the watch: some phases, not necessarily all.
    let phases = ["mixMeasure", "mixEncode", "video", "verify"];
    assert!(
        progress.iter().all(|p| p["render"]["phase"]
            .as_str()
            .is_some_and(|ph| phases.contains(&ph))),
        "{err:?}"
    );
    assert!(
        progress
            .iter()
            .all(|p| p["render"]["done"].is_number() && p["render"]["job"].is_string()),
        "{err:?}"
    );
}

#[test]
fn render_outlives_fin_deadline() {
    let Some((server, dir)) = project("render_outlives_fin_deadline", false) else {
        return;
    };
    let (sd, dir) = (&server.sd, &dir);
    // Dispatch held for 5 s while fin's overall deadline is 2 s: following needs none.
    ok(fin(sd, dir, &["job", "pause", "--all"]));
    let mut cmd = fin_cmd(sd, dir, &["render", "--template", "av1-web", "--json"]);
    cmd.env("FIN_DEADLINE_S", "2");
    let mut running = Running::spawn(cmd);
    running.wait_for("\"render\"", Duration::from_secs(60));
    std::thread::sleep(Duration::from_secs(5));
    ok(fin(sd, dir, &["job", "resume", "--all"]));
    let (code, out, err) = running.finish(Duration::from_secs(600));
    let doc: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}"));
    if no_gpu(&doc) {
        return;
    }
    assert_eq!(code, 0, "{out}\n{err:?}");
    assert_eq!(doc["frames"], 15, "{doc}");
}

/// Runs `cmd` to its end and answers its stdout document, asserting exit 0 (stderr may hold
/// progress, unlike `support::ok`).
fn ok_any(mut cmd: Command) -> Value {
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"))
}

#[cfg(unix)]
#[test]
fn render_interrupt_cancels() {
    let Some((server, dir)) = project("render_interrupt_cancels", false) else {
        return;
    };
    let (sd, dir) = (&server.sd, &dir);
    ok(fin(sd, dir, &["job", "pause", "--all"]));
    let mut running = Running::spawn(fin_cmd(sd, dir, &["render", "--template", "av1-web"]));
    let id = job_of(&running.wait_for("\"render\"", Duration::from_secs(60)));
    running.interrupt();
    let (code, out, err) = running.finish(Duration::from_secs(30));
    assert_eq!(code, 130, "{out}\n{err:?}");
    let doc: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(doc["error"]["code"], "JOB_CANCELLED", "{doc}");
    assert_eq!(
        ok(fin(sd, dir, &["job", "show", &id]))["state"],
        "cancelled"
    );
    assert!(
        !dir.join("workspace/shared/exports/tl1-av1-web.mp4")
            .exists()
    );
}

#[test]
fn render_without_jobs_read_prints_job() {
    let Some((server, dir)) = project("render_without_jobs_read_prints_job", false) else {
        return;
    };
    let (sd, dir) = (&server.sd, &dir);
    ok(fin(sd, dir, &["job", "pause", "--all"]));
    let mut console = support::console::Console::open(&server);
    let minted = console.confirmed_ok(
        "auth.credential.mint",
        json!({ "kind": "agent", "label": "render", "scopes": ["project.read", "jobs.submit"] }),
    );
    let creds = tempfile::tempdir().unwrap();
    let file = creds.path().join("agent.json");
    std::fs::write(&file, minted["file"].to_string()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let socket = OsString::from(&server.socket);
    let env = [
        ("FIN_CREDENTIAL", file.as_os_str()),
        ("FIN_SERVER", socket.as_os_str()),
        ("FIN_PROJECT_DIR", dir.as_os_str()),
    ];
    let mut cmd = fin_cmd(sd, dir, &["render", "--template", "av1-web"]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let doc = ok_any(cmd);
    let id = doc["job"]
        .as_str()
        .unwrap_or_else(|| panic!("{doc}"))
        .to_string();
    assert!(
        doc["notice"]
            .as_str()
            .unwrap_or_default()
            .contains("jobs.read"),
        "{doc}"
    );
    let _ = fin_env(sd, dir, &["job", "cancel", &id], &[]);
}

#[test]
fn render_pack_template_bad_reference_usage() {
    let dir = tempfile::tempdir().unwrap();
    for bad in ["@acme/pack", "@acme/pack:", "@acme:reel"] {
        let r = fin(
            &dir.path().join("no-server"),
            dir.path(),
            &["render", "--template", bad],
        );
        assert_error(&r, 2, "USAGE");
        assert_eq!(r.json["error"]["details"]["template"], bad, "{}", r.stdout);
    }
}

// ---- A scripted fake server ----

/// What the fake answers to `jobs.watch` (by call: the first, the second, …).
#[derive(Clone)]
enum Watch {
    /// Chunks of events, then the stream fails with `code`.
    FailWith(Vec<Value>, &'static str),
    /// Chunks of events, then nothing (the stream stays open).
    Hold(Vec<Value>),
    /// Chunks of events, then the connection is closed after a pause (the server stays up).
    #[cfg_attr(not(unix), allow(dead_code))]
    CloseAfter(Vec<Value>, Duration),
}

/// How the fake answers the calls other than `jobs.watch`.
#[derive(Clone, Default)]
struct Answers {
    /// `jobs.cancel`'s answer; `None`: never answered.
    cancel: Option<Value>,
    /// `jobs.get`'s answer after a pause; `None`: a running job at once.
    get: Option<(Duration, Value)>,
}

struct Fake {
    _dir: tempfile::TempDir,
    socket: PathBuf,
    sd: PathBuf,
    project: PathBuf,
    requests: Arc<Mutex<Vec<Value>>>,
}

fn view(state: &str, result: Option<Value>) -> Value {
    let mut v = json!({ "id": "01fakejob00000000000000000", "kind": "media.render", "state": state,
        "attempts": 0, "maxAttempts": 2 });
    if let Some(r) = result {
        v["result"] = r;
    }
    v
}

/// A whole `ExportReport` (fin-media), as `fin render --json` prints it (arch D54).
fn report() -> Value {
    json!({ "report": { "file": { "external": false, "path": "workspace/shared/exports/tl1-av1-web.mp4" },
        "bytes": 1000, "frames": 15, "duration": "1/2", "rate": "30", "size": { "width": 160, "height": 90 },
        "template": { "name": "av1-web", "version": 1 }, "warnings": [],
        "blake3": "0".repeat(64), "range": { "from": "0", "to": "1/2" }, "purpose": "export",
        "video": { "codec": "av1", "profile": "main", "encoder": "svt-av1", "class": "software", "hw": false, "bitrate": 2000000 },
        "audio": { "codec": "opus", "encoder": "libopus", "bitrate": 160000, "rate": 48000, "channels": 2, "priming": 312,
            "loudness": { "before": { "range": 0 }, "after": { "range": 0 }, "target": { "integrated": -14, "truePeak": -1 },
                "ceiling": -1, "gainDb": 0, "limited": false } },
        "avOffsetSamples": 0, "fellBack": [],
        "verify": { "frames": 15, "samples": 24000, "first": { "psnr": 50.0, "ssim": 0.99 }, "last": { "psnr": 50.0, "ssim": 0.99 } },
        "digests": { "plan": "0".repeat(64), "render": "0".repeat(64), "mix": "0".repeat(64) },
        "renderVersion": 4, "audioVersion": 5, "planSamples": [], "rev": 3, "branch": "main" } })
}

impl Fake {
    fn start(watches: Vec<Watch>, templates: Value) -> Fake {
        Fake::start_with(watches, templates, Answers::default())
    }

    fn start_with(watches: Vec<Watch>, templates: Value, answers: Answers) -> Fake {
        use interprocess::local_socket::prelude::*;
        use interprocess::local_socket::{GenericFilePath, ListenerOptions};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let socket = support::fake_endpoint(&root, "render.sock");
        let sd = root.join("sd");
        let key = support::auth::give_key(&sd);
        let project = root.join("film");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("finisher.project.json"), "{}").unwrap();
        let name = socket.as_path().to_fs_name::<GenericFilePath>().unwrap();
        let listener = ListenerOptions::new().name(name).create_sync().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let watches = Arc::new(Mutex::new(watches.into_iter()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (key, seen, watches, templates, answers) = (
                    key.clone(),
                    seen.clone(),
                    watches.clone(),
                    templates.clone(),
                    answers.clone(),
                );
                std::thread::spawn(move || {
                    let mut io = BufReader::new(conn);
                    let mut line = String::new();
                    while io.read_line(&mut line).map(|n| n > 0).unwrap_or(false) {
                        let frame: Value =
                            serde_json::from_str(line.trim_end()).unwrap_or_default();
                        line.clear();
                        if frame["_tag"] != "Request" {
                            continue;
                        }
                        seen.lock().unwrap().push(frame.clone());
                        let id = frame["id"].clone();
                        let exit = |value: Value| json!({ "_tag": "Exit", "requestId": id, "exit": { "_tag": "Success", "value": value } });
                        let chunk =
                            |v: &Value| json!({ "_tag": "Chunk", "requestId": id, "values": [v] });
                        let mut out: Vec<Value> = Vec::new();
                        if let Some(a) = support::auth::handshake_answer(&frame, &key) {
                            out.push(a);
                        } else {
                            match frame["tag"].as_str().unwrap_or("") {
                                "project.open" => out.push(exit(
                                    json!({ "projectId": "01fakeproject0000000000000" }),
                                )),
                                // The job by its id, with its state (#571 item 4).
                                "media.render" => out.push(exit(json!({
                                    "job": "01fakejob00000000000000000", "state": "queued",
                                }))),
                                "media.templates" => out.push(exit(templates.clone())),
                                "jobs.get" => match &answers.get {
                                    Some((pause, v)) => {
                                        std::thread::sleep(*pause);
                                        out.push(exit(v.clone()));
                                    }
                                    None => out.push(exit(view("running", None))),
                                },
                                "jobs.cancel" => out.extend(answers.cancel.clone().map(exit)),
                                "jobs.watch" => match watches.lock().unwrap().next() {
                                    Some(Watch::FailWith(events, code)) => {
                                        out.extend(events.iter().map(chunk));
                                        let error = json!({ "_tag": "FinError", "code": code, "message": "lagging", "details": { "buffer": 1 }, "fix": "watch again" });
                                        out.push(json!({ "_tag": "Exit", "requestId": id, "exit": { "_tag": "Failure", "cause": [{ "_tag": "Fail", "error": error }] } }));
                                    }
                                    Some(Watch::Hold(events)) => {
                                        out.extend(events.iter().map(chunk))
                                    }
                                    Some(Watch::CloseAfter(events, pause)) => {
                                        for f in events.iter().map(chunk) {
                                            let _ =
                                                io.get_mut().write_all(format!("{f}\n").as_bytes());
                                        }
                                        std::thread::sleep(pause);
                                        return;
                                    }
                                    None => {}
                                },
                                // Anything else: never answered.
                                _ => {}
                            }
                        }
                        for f in out {
                            if io.get_mut().write_all(format!("{f}\n").as_bytes()).is_err() {
                                return;
                            }
                        }
                    }
                });
            }
        });
        Fake {
            _dir: dir,
            socket,
            sd,
            project,
            requests,
        }
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = fin_cmd(&self.sd, &self.project, args);
        cmd.env("FIN_SERVER", &self.socket);
        cmd
    }

    fn tags(&self) -> Vec<String> {
        let skip = [
            "server.hello",
            "auth.prove",
            "cli.command",
            "diagnostics.record",
        ];
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter_map(|f| f["tag"].as_str().map(str::to_string))
            .filter(|t| !skip.contains(&t.as_str()))
            .collect()
    }

    fn request(&self, tag: &str) -> Value {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .find(|f| f["tag"] == tag)
            .cloned()
            .unwrap_or_else(|| panic!("no {tag} request"))
    }
}

#[test]
fn render_watch_lagging_rewatches() {
    let ev = |kind: &str, v: Value| json!({ "type": kind, "jobView": v });
    let mut progress = view("running", None);
    progress["progress"] =
        json!({ "done": 5, "total": 15, "unit": "frames", "phase": "video", "updatedAt": 1 });
    let fake = Fake::start(
        vec![
            Watch::FailWith(
                vec![ev("state", view("running", None)), ev("progress", progress)],
                "WATCH_LAGGING",
            ),
            Watch::Hold(vec![
                ev("state", view("running", None)),
                ev("state", view("succeeded", Some(report()))),
            ]),
        ],
        json!({}),
    );
    let mut cmd = fake.cmd(&["render", "--template", "av1-web", "--json"]);
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert_eq!(stdout.lines().count(), 1, "the report once: {stdout}");
    let doc: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(doc["frames"], 15, "{doc}");
    let tags = fake.tags();
    let follow: Vec<&str> = tags
        .iter()
        .map(String::as_str)
        .filter(|t| t.starts_with("jobs."))
        .collect();
    assert_eq!(follow, ["jobs.watch", "jobs.get", "jobs.watch"], "{tags:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("\"phase\":\"video\""),
        "progress on stderr: {stderr}"
    );
}

/// Arch D39 (#299): a `jobs.watch` member fin does not know is skipped, not taken for a state
/// change: an unknown event carrying a failed view neither ends the follow nor is shown.
#[test]
fn render_watch_skips_unknown_event_types() {
    let ev = |kind: &str, v: Value| json!({ "type": kind, "jobView": v });
    let fake = Fake::start(
        vec![Watch::Hold(vec![
            ev("state", view("running", None)),
            ev("retried", view("failed", None)),
            json!({ "type": "heartbeat" }),
            json!({ "type": "state" }),
            ev("state", view("succeeded", Some(report()))),
        ])],
        json!({}),
    );
    let out = fake
        .cmd(&["render", "--template", "av1-web", "--json"])
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stdout}{stderr}");
    let doc: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(doc["frames"], 15, "{doc}");
    assert!(
        !stderr.contains("failed"),
        "the unknown event was shown: {stderr}"
    );
    assert!(
        !stderr.contains("\"?\""),
        "an event without a job was shown: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn render_second_interrupt_exits() {
    let ev = json!({ "type": "state", "jobView": view("running", None) });
    let fake = Fake::start(vec![Watch::Hold(vec![ev])], json!({}));
    let mut running = Running::spawn(fake.cmd(&["render", "--template", "av1-web"]));
    running.wait_for("\"render\"", Duration::from_secs(30));
    running.interrupt();
    // The first Ctrl-C asks the server to cancel; this server never answers it.
    let end = Instant::now() + Duration::from_secs(10);
    while !fake.tags().iter().any(|t| t == "jobs.cancel") {
        assert!(Instant::now() < end, "no jobs.cancel: {:?}", fake.tags());
        std::thread::sleep(Duration::from_millis(20));
    }
    running.interrupt();
    let (code, _, _) = running.finish(Duration::from_secs(5));
    assert_eq!(code, 130);
    assert_eq!(
        fake.request("jobs.cancel")["payload"]["job"],
        "01fakejob00000000000000000"
    );
}

#[test]
fn render_pack_template_reference() {
    let templates = json!({ "templates": [
        { "name": "av1-web", "title": "AV1 for the web", "templateVersion": 1, "videoCodec": "av1", "audioCodec": "opus", "supported": true },
        { "name": "@acme/pack:reel", "title": "Reel", "templateVersion": 2, "videoCodec": "av1", "audioCodec": "opus",
          "pack": { "id": "@acme/pack", "version": "1.0.0" }, "supported": true },
    ] });
    let ev = json!({ "type": "state", "jobView": view("succeeded", Some(report())) });
    let fake = Fake::start(vec![Watch::Hold(vec![ev])], templates);
    let out = fake
        .cmd(&["render", "--template", "@acme/pack:reel", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(
        fake.request("media.render")["payload"]["template"],
        "@acme/pack:reel"
    );
    assert_eq!(fake.request("media.render")["payload"]["wait"], false);

    let listed = ok_any(fake.cmd(&["render", "--list-templates"]));
    let lines = listed["lines"].to_string();
    assert!(
        lines.contains("@acme/pack:reel") && lines.contains("@acme/pack 1.0.0"),
        "{listed}"
    );
}

/// Waits (up to 10 s) until the fake has seen a `tag` request.
#[cfg(unix)]
fn until_seen(fake: &Fake, tag: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !fake.tags().iter().any(|t| t == tag) {
        assert!(Instant::now() < end, "no {tag}: {:?}", fake.tags());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A Ctrl-C, then the watch connection closes while the server stays up: the job is still
/// cancelled (review of f47a2485, 1). A long stream tick makes the closed stream, not the tick,
/// the first thing fin sees after the Ctrl-C.
#[cfg(unix)]
fn interrupt_then_watch_closes(
    answers: Answers,
    env: &[(&str, &str)],
) -> (Fake, i32, Value, Vec<String>) {
    let fake = Fake::start_with(
        vec![Watch::CloseAfter(vec![], Duration::from_millis(1500))],
        json!({}),
        answers,
    );
    let mut cmd = fake.cmd(&["render", "--template", "av1-web"]);
    cmd.env("FIN_TEST_STREAM_TICK_MS", "60000");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut running = Running::spawn(cmd);
    running.wait_for("\"render\"", Duration::from_secs(30));
    until_seen(&fake, "jobs.watch");
    std::thread::sleep(Duration::from_millis(300));
    running.interrupt();
    let (code, out, err) = running.finish(Duration::from_secs(20));
    let doc: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}"));
    (fake, code, doc, err)
}

#[cfg(unix)]
#[test]
fn render_interrupt_cancels_when_the_watch_breaks() {
    let answers = Answers {
        cancel: Some(view("cancelled", None)),
        ..Answers::default()
    };
    let (fake, code, doc, err) = interrupt_then_watch_closes(answers, &[]);
    assert_eq!(code, 130, "{doc}\n{err:?}");
    assert_eq!(
        fake.request("jobs.cancel")["payload"]["job"],
        "01fakejob00000000000000000"
    );
    assert_eq!(doc["error"]["code"], "JOB_CANCELLED", "{doc}");
}

#[cfg(unix)]
#[test]
fn render_interrupt_says_when_the_cancel_fails() {
    // `jobs.cancel` is never answered: it times out after 1 s.
    let (fake, code, doc, err) =
        interrupt_then_watch_closes(Answers::default(), &[("FIN_TEST_CALL_TIMEOUT_MS", "1000")]);
    assert_eq!(code, 130, "{doc}\n{err:?}");
    assert!(
        fake.tags().iter().any(|t| t == "jobs.cancel"),
        "{:?}",
        fake.tags()
    );
    let said = err
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["render"]["cancel"] == "failed")
        .unwrap_or_else(|| panic!("no cancel failure on stderr: {err:?}"));
    assert!(said["render"]["error"]["code"].is_string(), "{said}");
    assert_ne!(
        doc["error"]["code"], "JOB_CANCELLED",
        "the cancel did not happen: {doc}"
    );
    assert!(
        doc["error"]["fix"]
            .as_str()
            .unwrap_or_default()
            .contains("fin job cancel"),
        "{doc}"
    );
}

/// A Ctrl-C while the finished job's result is read: the report is printed (the job is done,
/// nothing to cancel), with a note on stderr, and the command exits 130 (review of f47a2485, 2).
#[cfg(unix)]
#[test]
fn render_interrupt_after_success_prints_report_and_exits_130() {
    let ev = json!({ "type": "state", "jobView": view("succeeded", None) });
    let answers = Answers {
        get: Some((
            Duration::from_millis(1500),
            view("succeeded", Some(report())),
        )),
        ..Answers::default()
    };
    let fake = Fake::start_with(vec![Watch::Hold(vec![ev])], json!({}), answers);
    let mut running = Running::spawn(fake.cmd(&["render", "--template", "av1-web", "--json"]));
    running.wait_for("\"render\"", Duration::from_secs(30));
    until_seen(&fake, "jobs.get");
    running.interrupt();
    let (code, out, err) = running.finish(Duration::from_secs(20));
    assert_eq!(code, 130, "{out}\n{err:?}");
    let doc: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}"));
    assert_eq!(doc["frames"], 15, "the report: {doc}");
    assert!(
        err.iter()
            .any(|l| l.contains("\"interrupted\"") && l.contains("already")),
        "a note on stderr: {err:?}"
    );
    assert!(
        !fake.tags().iter().any(|t| t == "jobs.cancel"),
        "{:?}",
        fake.tags()
    );
}

/// CLI-2 (D4): fin follows an export for at most its wait (90 s; `FIN_TEST_WAIT_MS` here), then
/// ends `WAIT_TIMEOUT {jobs}` with the re-run, under the agent tool timeout; the export is not
/// cancelled.
#[test]
fn render_follow_ends_with_wait_timeout_and_leaves_the_export_running() {
    let ev = json!({ "type": "state", "jobView": view("running", None) });
    let fake = Fake::start(vec![Watch::Hold(vec![ev])], json!({}));
    let out = fake
        .cmd(&["render", "--template", "av1-web"])
        .env("FIN_TEST_WAIT_MS", "1500")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(5), "{stdout}");
    let doc: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(doc["error"]["code"], "WAIT_TIMEOUT", "{doc}");
    assert_eq!(
        doc["error"]["details"]["jobs"],
        json!(["01fakejob00000000000000000"])
    );
    assert_eq!(doc["error"]["details"]["timeoutMs"], 1500);
    let fix = doc["error"]["fix"].as_str().unwrap();
    assert!(fix.contains("fin wait 01fakejob00000000000000000"), "{fix}");
    assert!(
        !fake.tags().iter().any(|t| t == "jobs.cancel"),
        "{:?}",
        fake.tags()
    );
}

/// CLI-1 (D3): the global `--dry-run` is `fin render`'s preflight (`--check`), never a render.
#[test]
fn render_dry_run_sends_the_preflight() {
    let fake = Fake::start(vec![], json!({}));
    let _ = fake
        .cmd(&["render", "--template", "av1-web", "--dry-run"])
        .output()
        .unwrap();
    assert_eq!(fake.request("media.render")["payload"]["dryRun"], true);
    assert!(
        !fake.tags().iter().any(|t| t == "jobs.watch"),
        "{:?}",
        fake.tags()
    );
}
