//! The model manager's store and fetcher (plan 8C Task 13, Decision 10): models land under
//! `<root>/<sha256>/` with `model.json`, a file set only when every file is verified, read-only;
//! a file's identity is taken around its hash and checked again before and after each job; a
//! failed digest turns the model `failed` and a later fetch downloads it again. Against a local
//! HTTPS server only. The crate is a napi `cdylib`, so this includes the napi-free modules.

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/models/fetch.rs"]
mod fetch;
#[path = "../src/models/settle.rs"]
mod settle;
#[path = "../src/models/store.rs"]
mod store;
#[path = "../../fin-fetch/tests/support/mod.rs"]
mod support;
#[cfg(windows)]
#[path = "../src/models/win_identity.rs"]
mod win_identity;

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use fetch::{FetchConfig, Fetcher, ModelState, ModelStatus};
use fin_fetch::Origins;
use store::{FileIdentity, ModelSpec, SpecFile, Store};
use support::{Route, Server, bytes, hooks, model_http, sha};

struct Fx {
    _tmp: tempfile::TempDir,
    root: std::path::PathBuf,
    srv: Server,
    events: Arc<Mutex<Vec<ModelStatus>>>,
    fetcher: Fetcher,
    store: Arc<Store>,
}

impl Fx {
    fn new() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("plugins").join("models");
        let srv = Server::https();
        let store = Arc::new(Store::open(&root).unwrap());
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let h = hooks(&srv);
        let cfg = FetchConfig {
            backoff: vec![Duration::from_millis(1); 3],
            max_downloads: 2,
            http: Arc::new(move |_spec: &ModelSpec| model_http(Origins::Any, h.clone())),
        };
        let fetcher = Fetcher::new(
            store.clone(),
            cfg,
            Arc::new(move |s: &ModelStatus| ev.lock().unwrap().push(s.clone())),
        );
        Fx {
            _tmp: tmp,
            root,
            srv,
            events,
            fetcher,
            store,
        }
    }

    /// A model of `files` (`(name, body)`), served at `/<id>/<name>`.
    fn model(
        &self,
        id: &str,
        files: &[(&str, Vec<u8>)],
        route: impl Fn(Vec<u8>) -> Route,
    ) -> ModelSpec {
        let files: Vec<SpecFile> = files
            .iter()
            .map(|(name, body)| {
                let path = format!("/{id}/{name}");
                self.srv.route(&path, route(body.clone()));
                SpecFile {
                    name: name.to_string(),
                    url: self.srv.url(&path),
                    sha256: sha(body),
                    bytes: body.len() as u64,
                }
            })
            .collect();
        ModelSpec::from_files(
            id,
            files,
            "MIT",
            Some("Test model, MIT".into()),
            Some("generated".into()),
            "registry",
            "@test/models",
        )
        .unwrap()
    }

    fn states(&self, sha: &str) -> Vec<ModelState> {
        let mut out: Vec<ModelState> = Vec::new();
        for e in self
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.sha256 == sha)
        {
            if out.last() != Some(&e.state) {
                out.push(e.state);
            }
        }
        out
    }
}

fn plain(body: Vec<u8>) -> Route {
    Route::new(body)
}

fn slow(body: Vec<u8>) -> Route {
    Route {
        chunk_delay: Duration::from_millis(40),
        ..Route::new(body)
    }
}

fn ready(s: &ModelStatus) -> &[FileIdentity] {
    assert_eq!(s.state, ModelState::Ready, "{s:?}");
    s.verified.as_deref().unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Makes `path` writable, runs `f`, and makes it read-only again (a writer with the user's rights).
fn writable(path: &Path, f: impl FnOnce()) {
    let dir = path.parent().unwrap();
    store::set_writable(dir, true).unwrap();
    store::set_writable(path, true).unwrap();
    f();
    store::set_writable(path, false).unwrap();
    store::set_writable(dir, false).unwrap();
}

#[test]
fn places_under_sha256_with_model_json() {
    let fx = Fx::new();
    let body = bytes(1, 40_000);
    // The `url` form: one file, the model's hash is the file's own, its name the URL's last segment.
    let path = "/vad/silero_vad.onnx";
    fx.srv.route(path, Route::new(body.clone()));
    let r: fin_plugin_api::manifest::ModelRef = serde_json::from_value(serde_json::json!({
        "id": "silero-vad", "url": fx.srv.url(path), "sha256": sha(&body), "bytes": body.len(),
        "license": "MIT", "attribution": "Silero VAD, MIT", "provenance": "upstream", "purpose": "models.vad",
    }))
    .unwrap();
    let spec = ModelSpec::from_ref(&r, "@finisher/speech", "bundled").unwrap();
    assert_eq!(spec.sha256, sha(&body));
    let s = fx.fetcher.fetch(spec.clone()).wait();
    ready(&s);
    let dir = fx.root.join(&spec.sha256);
    assert_eq!(names(&dir), ["model.json", "silero_vad.onnx"]);
    assert_eq!(fs::read(dir.join("silero_vad.onnx")).unwrap(), body);
    let mj: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("model.json")).unwrap()).unwrap();
    assert_eq!(mj["id"], "silero-vad");
    assert_eq!(mj["sha256"], spec.sha256);
    assert_eq!(mj["bytes"], body.len());
    assert_eq!(
        mj["files"],
        serde_json::json!([{ "name": "silero_vad.onnx", "sha256": sha(&body), "bytes": body.len() }])
    );
    assert_eq!(mj["licence"], "MIT");
    assert_eq!(mj["attribution"], "Silero VAD, MIT");
    assert_eq!(mj["provenance"], "upstream");
    assert_eq!(
        mj["source"], "bundled",
        "the manifest source the model came from"
    );
    assert_eq!(mj["plugin"], "@finisher/speech");
    assert!(mj["fetchedAt"].as_i64().unwrap() > 0);
    assert_eq!(
        names(&fx.root),
        std::slice::from_ref(&spec.sha256),
        "the temp directory is gone"
    );
}

#[test]
fn file_set_lands_in_one_dir_and_ready_only_when_complete() {
    let fx = Fx::new();
    let (a, b) = (bytes(2, 30_000), bytes(3, 400_000));
    let spec = fx.model(
        "whisper",
        &[("vocab.json", a.clone()), ("model.onnx", b.clone())],
        slow,
    );
    let (sha_a, sha_b) = (sha(&a), sha(&b));
    let expect = fin_plugin_api::validate::models::set_digest(&[
        fin_plugin_api::manifest::ModelFile {
            name: "vocab.json".into(),
            url: String::new(),
            sha256: sha_a,
            bytes: a.len() as u64,
        },
        fin_plugin_api::manifest::ModelFile {
            name: "model.onnx".into(),
            url: String::new(),
            sha256: sha_b,
            bytes: b.len() as u64,
        },
    ]);
    assert_eq!(
        (spec.sha256.clone(), spec.bytes),
        expect,
        "a set's id is its canonical digest"
    );
    let h = fx.fetcher.fetch(spec.clone());
    // While the set downloads, nothing is under `<sha256>/`.
    std::thread::sleep(Duration::from_millis(150));
    assert!(!fx.root.join(&spec.sha256).exists());
    assert_eq!(
        fx.fetcher
            .status()
            .iter()
            .map(|s| s.state)
            .collect::<Vec<_>>(),
        [ModelState::Fetching]
    );
    ready(&h.wait());
    assert_eq!(
        names(&fx.root.join(&spec.sha256)),
        ["model.json", "model.onnx", "vocab.json"]
    );

    // One file missing upstream: the set fails, nothing is placed.
    let bad = fx.model(
        "broken",
        &[("a.bin", bytes(4, 1000)), ("b.bin", bytes(5, 1000))],
        plain,
    );
    fx.srv.route(
        "/broken/b.bin",
        Route {
            fail_first: 99,
            status: 404,
            ..Route::new(Vec::new())
        },
    );
    let s = fx.fetcher.fetch(bad.clone()).wait();
    assert_eq!(s.state, ModelState::Failed);
    let e = s.error.unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("MODEL_DOWNLOAD_FAILED", &serde_json::json!("http404"))
    );
    assert!(!fx.root.join(&bad.sha256).exists());
}

#[test]
fn external_data_beside_graph() {
    let fx = Fx::new();
    let spec = fx.model(
        "asr",
        &[
            ("model.onnx", bytes(6, 5000)),
            ("model.onnx.data", bytes(7, 90_000)),
        ],
        plain,
    );
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    let p = fx.store.paths(&spec);
    let dir = fx.root.join(&spec.sha256);
    assert_eq!(
        fx.store.grants(std::slice::from_ref(&spec.sha256))[0].path,
        dir
    );
    assert_eq!(p.files, ["model.onnx", "model.onnx.data"]);
    for f in &p.files {
        assert!(dir.join(f).is_file(), "{f} sits beside the graph");
    }
}

#[test]
fn verifying_state_reported() {
    let fx = Fx::new();
    let spec = fx.model("v", &[("m.onnx", bytes(8, 200_000))], plain);
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    assert_eq!(
        fx.states(&spec.sha256),
        [
            ModelState::Fetching,
            ModelState::Verifying,
            ModelState::Ready
        ]
    );
    let events = fx.events.lock().unwrap();
    let fetching: Vec<_> = events
        .iter()
        .filter(|e| e.state == ModelState::Fetching)
        .map(|e| e.received)
        .collect();
    assert_eq!(fetching.first(), Some(&0));
    assert!(
        fetching.windows(2).all(|w| w[0] <= w[1]),
        "progress only grows"
    );
    assert!(events.iter().all(|e| e.bytes == 200_000));
}

#[test]
fn rehash_only_when_identity_changes() {
    let fx = Fx::new();
    let spec = fx.model("r", &[("m.onnx", bytes(9, 10_000))], plain);
    let recorded = ready(&fx.fetcher.fetch(spec.clone()).wait()).to_vec();
    let v = fx.store.verify(&spec, Some(&recorded)).unwrap();
    assert!(v.rehashed.is_empty(), "an unchanged identity is trusted");
    assert_eq!(v.identities, recorded);
    type Tweak = (&'static str, fn(&mut FileIdentity));
    let tweaks: [Tweak; 5] = [
        ("size", |i| i.size += 1),
        ("mtime", |i| i.mtime_ns += 1),
        ("ctime", |i| i.ctime_ns += 1),
        ("dev", |i| i.dev += 1),
        ("ino", |i| i.ino += 1),
    ];
    for (what, tweak) in tweaks {
        let mut old = recorded.clone();
        tweak(&mut old[0]);
        let v = fx.store.verify(&spec, Some(&old)).unwrap();
        assert_eq!(v.rehashed, ["m.onnx"], "a {what} change forces a hash");
        assert_eq!(
            v.identities, recorded,
            "and the current identity is recorded"
        );
    }
    assert!(
        fx.store.verify(&spec, None).unwrap().rehashed == ["m.onnx"],
        "nothing recorded: hashed"
    );
}

#[test]
fn in_place_write_with_restored_mtime_detected() {
    let fx = Fx::new();
    let body = bytes(10, 20_000);
    let spec = fx.model("w", &[("m.onnx", body.clone())], plain);
    let recorded = ready(&fx.fetcher.fetch(spec.clone()).wait()).to_vec();
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    let mtime = fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    writable(&file, || {
        let mut other = body.clone();
        other[100] ^= 0xff;
        fs::write(&file, other).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    });
    let now = store::identity("m.onnx", &file).unwrap();
    assert_eq!(
        (now.size, now.mtime_ns),
        (recorded[0].size, recorded[0].mtime_ns),
        "size and mtime restored"
    );
    assert_ne!(now.ctime_ns, recorded[0].ctime_ns, "ctime moved");
    let e = fx.store.verify(&spec, Some(&recorded)).unwrap_err();
    assert_eq!(e.code, "MODEL_HASH_MISMATCH");
}

#[test]
fn replacement_by_rename_detected() {
    let fx = Fx::new();
    let body = bytes(11, 20_000);
    let spec = fx.model("n", &[("m.onnx", body.clone())], plain);
    let recorded = ready(&fx.fetcher.fetch(spec.clone()).wait()).to_vec();
    let dir = fx.root.join(&spec.sha256);
    let file = dir.join("m.onnx");
    let mtime = fs::metadata(&file).unwrap().modified().unwrap();
    store::set_writable(&dir, true).unwrap();
    let swap = dir.join("swap");
    let mut other = body.clone();
    other[0] ^= 1;
    fs::write(&swap, other).unwrap();
    fs::File::options()
        .write(true)
        .open(&swap)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    // Windows renames over no read-only file: the replacer clears the bit first (#499).
    #[cfg(windows)]
    store::set_writable(&file, true).unwrap();
    fs::rename(&swap, &file).unwrap();
    store::set_writable(&dir, false).unwrap();
    assert_ne!(
        store::identity("m.onnx", &file).unwrap().ino,
        recorded[0].ino,
        "inode moved"
    );
    assert_eq!(
        fx.store.verify(&spec, Some(&recorded)).unwrap_err().code,
        "MODEL_HASH_MISMATCH"
    );
}

#[test]
fn no_grant_writes_model_dir() {
    let fx = Fx::new();
    let a = fx.model("g1", &[("m.onnx", bytes(12, 1000))], plain);
    let b = fx.model(
        "g2",
        &[
            ("x.onnx", bytes(13, 1000)),
            ("x.onnx.data", bytes(14, 1000)),
        ],
        plain,
    );
    ready(&fx.fetcher.fetch(a.clone()).wait());
    ready(&fx.fetcher.fetch(b.clone()).wait());
    let grants = fx.store.grants(&[a.sha256.clone(), b.sha256.clone()]);
    assert_eq!(grants.len(), 2);
    for g in &grants {
        assert!(g.path.starts_with(&fx.root));
        assert_eq!(g.mode, fin_jobs::FileMode::Read, "{g:?}");
    }
    // The plugin profile built over them writes nothing under the store.
    let tmp = fx._tmp.path();
    let input = fin_sandbox::PluginInput {
        store_dir: tmp.join("plugins").join("store").join("p"),
        runtime: Vec::new(),
        system: Vec::new(),
        onnx_runtime: None,
        models: grants.iter().map(|g| g.path.clone()).collect(),
        call_dir: tmp.join("call"),
        job_read: vec![],
        job_write: vec![],
        tmp: tmp.join("ptmp"),
        plugin_data: None,
        gpu: Vec::new(),
        memory_bytes: None,
        server_data: tmp.to_path_buf(),
        home: tmp.join("home"),
    };
    let policy = fin_sandbox::profile::plugin(&input).unwrap();
    assert!(
        policy
            .write
            .iter()
            .all(|w| !w.starts_with(&fx.root) && !fx.root.starts_with(w)),
        "{:?}",
        policy.write
    );
}

#[test]
fn identity_taken_before_and_after_hash() {
    let fx = Fx::new();
    let spec = fx.model("i", &[("m.onnx", bytes(15, 50_000))], plain);
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    // The bytes stay right, but the file changed while it was hashed: nothing is recorded.
    let e = fx
        .store
        .verify_with(&spec, None, &mut |p: &Path| {
            assert_eq!(p, file);
            let t = SystemTime::now() + Duration::from_secs(5);
            writable(p, || {
                fs::File::options()
                    .write(true)
                    .open(p)
                    .unwrap()
                    .set_modified(t)
                    .unwrap()
            });
        })
        .unwrap_err();
    assert_eq!(e.code, "MODEL_HASH_MISMATCH");
    assert_eq!(e.details["reason"], "changedWhileHashing");
    // Unchanged around the hash: recorded.
    let v = fx.store.verify_with(&spec, None, &mut |_| {}).unwrap();
    assert_eq!(v.identities[0], store::identity("m.onnx", &file).unwrap());
}

/// #13: a link to a model file is refused, never followed to its target's identity (Unix by
/// `symlink_metadata`, Windows by opening the reparse point itself).
#[test]
fn identity_refuses_a_link() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real.onnx");
    fs::write(&real, b"weights").unwrap();
    let link = tmp.path().join("m.onnx");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).unwrap();
    #[cfg(windows)]
    if let Err(e) = std::os::windows::fs::symlink_file(&real, &link) {
        // Creating a symlink needs Developer Mode or the privilege; without it there is nothing to test.
        eprintln!("identity_refuses_a_link: skipped, no symlink here: {e}");
        return;
    }
    assert!(store::identity("m.onnx", &real).is_ok());
    let e = store::identity("m.onnx", &link).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidData, "{e}");
}

#[cfg(unix)]
#[test]
fn verified_files_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let spec = fx.model(
        "ro",
        &[
            ("a.onnx", bytes(16, 1000)),
            ("a.onnx.data", bytes(17, 1000)),
        ],
        plain,
    );
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    let dir = fx.root.join(&spec.sha256);
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o555
    );
    for n in ["a.onnx", "a.onnx.data", "model.json"] {
        assert_eq!(
            fs::metadata(dir.join(n)).unwrap().permissions().mode() & 0o777,
            0o444,
            "{n}"
        );
    }
    assert!(
        fs::OpenOptions::new()
            .write(true)
            .open(dir.join("a.onnx"))
            .is_err()
    );
    assert!(fs::write(dir.join("new"), b"x").is_err());
    // Removal (the store's own) still works.
    fx.store.remove(&spec.sha256).unwrap();
    assert!(!dir.exists());
}

#[test]
fn rehash_after_job_discards_artifact_on_change() {
    let fx = Fx::new();
    let spec = fx.model("j", &[("m.onnx", bytes(18, 10_000))], plain);
    let recorded = ready(&fx.fetcher.fetch(spec.clone()).wait()).to_vec();
    fx.store.after_job(&spec, &recorded).unwrap();
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    let t = SystemTime::now() + Duration::from_secs(5);
    writable(&file, || {
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(t)
            .unwrap()
    });
    let e = fx.store.after_job(&spec, &recorded).unwrap_err();
    assert_eq!(e.code, "ANALYSIS_FAILED");
    assert_eq!(e.details["stage"], "model");
    assert_eq!(e.details["model"], "j");
}

#[test]
fn failed_digest_marks_failed_unregisters_and_refetches() {
    let fx = Fx::new();
    let body = bytes(19, 30_000);
    let spec = fx.model("f", &[("m.onnx", body.clone())], plain);
    let recorded = ready(&fx.fetcher.fetch(spec.clone()).wait()).to_vec();
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    writable(&file, || {
        let mut other = body.clone();
        other[5] ^= 1;
        fs::write(&file, other).unwrap();
    });
    let s = fx.fetcher.reverify(&spec, Some(&recorded));
    assert_eq!(s.state, ModelState::Failed);
    assert_eq!(s.error.as_ref().unwrap().code, "MODEL_HASH_MISMATCH");
    assert_eq!(
        fx.events.lock().unwrap().last().unwrap().state,
        ModelState::Failed,
        "listeners hear it (stages unregister)"
    );
    assert!(
        !fx.root.join(&spec.sha256).exists(),
        "its files are deleted"
    );
    let again = fx.fetcher.fetch(spec.clone()).wait();
    ready(&again);
    assert_eq!(fx.srv.hits("/f/m.onnx").len(), 2, "fetched again");
    assert_eq!(fs::read(&file).unwrap(), body);
}

#[test]
fn tmp_dir_swept_at_start() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("models");
    let keep = "a".repeat(64);
    let drop = "b".repeat(64);
    let part = "c".repeat(64);
    for d in [
        format!(".tmp-{keep}"),
        format!(".tmp-{drop}"),
        ".tmp-junk".into(),
    ] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    let kept = root.join(format!(".tmp-{keep}"));
    fs::write(kept.join(format!("{part}.part")), b"12345").unwrap();
    fs::write(
        kept.join(format!("{part}.part.json")),
        br#"{"url":"https://x.test/m","received":5}"#,
    )
    .unwrap();
    fs::write(kept.join("stray"), b"?").unwrap();
    fs::write(
        root.join(format!(".tmp-{drop}"))
            .join(format!("{part}.part")),
        b"1",
    )
    .unwrap();
    let store = Store::open(&root).unwrap();
    let removed = store.sweep(std::slice::from_ref(&keep));
    assert_eq!(removed.len(), 3, "{removed:?}");
    assert_eq!(names(&root), [format!(".tmp-{keep}")]);
    assert_eq!(
        names(&kept),
        [format!("{part}.part"), format!("{part}.part.json")],
        "a wanted download resumes"
    );
}

#[test]
fn two_fetches_of_one_model_share_one_download() {
    let fx = Fx::new();
    let spec = fx.model("s", &[("m.onnx", bytes(20, 150_000))], slow);
    let (h1, h2) = (
        fx.fetcher.fetch(spec.clone()),
        fx.fetcher.fetch(spec.clone()),
    );
    let (a, b) = (h1.wait(), h2.wait());
    ready(&a);
    ready(&b);
    assert_eq!(fx.srv.hits("/s/m.onnx").len(), 1);
    // Fetching a ready model again downloads nothing.
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    assert_eq!(fx.srv.hits("/s/m.onnx").len(), 1);
}

#[test]
fn at_most_two_downloads() {
    let fx = Fx::new();
    let specs: Vec<ModelSpec> = (0..4u8)
        .map(|i| {
            fx.model(
                &format!("c{i}"),
                &[("m.onnx", bytes(30 + i, 120_000))],
                slow,
            )
        })
        .collect();
    let handles: Vec<_> = specs.iter().map(|s| fx.fetcher.fetch(s.clone())).collect();
    for h in handles {
        ready(&h.wait());
    }
    assert_eq!(
        fx.srv.max_active.load(Ordering::SeqCst),
        2,
        "two downloads at once, never more"
    );
}

#[test]
fn reverify_is_registered_and_joined_by_a_fetch() {
    let mut fx = Fx::new();
    let spec = fx.model("j", &[("m.onnx", bytes(40, 30_000))], plain);
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    // A listener that holds the re-verify at its `verifying` event until released.
    let (at_gate, reached) = std::sync::mpsc::channel::<()>();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let events = fx.events.clone();
    let held = std::sync::atomic::AtomicBool::new(false);
    let h = hooks(&fx.srv);
    fx.fetcher = Fetcher::new(
        fx.store.clone(),
        FetchConfig {
            backoff: vec![Duration::from_millis(1); 3],
            max_downloads: 2,
            http: Arc::new(move |_spec: &ModelSpec| model_http(Origins::Any, h.clone())),
        },
        Arc::new(move |s: &ModelStatus| {
            events.lock().unwrap().push(s.clone());
            if s.state == ModelState::Verifying && !held.swap(true, Ordering::SeqCst) {
                at_gate.send(()).unwrap();
                gate.lock().unwrap().recv().unwrap();
            }
        }),
    );
    fx.events.lock().unwrap().clear();
    let first = fx.fetcher.start_reverify(&spec, None);
    // Registered before the call returns: `status()` shows it, a fetch joins it.
    let now = fx.fetcher.status();
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].state, ModelState::Verifying);
    reached.recv().unwrap();
    let joined = fx.fetcher.fetch(spec.clone());
    let again = fx.fetcher.start_reverify(&spec, None);
    release.send(()).unwrap();
    for s in [first.wait(), joined.wait(), again.wait()] {
        ready(&s);
    }
    let verifying = fx
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.state == ModelState::Verifying)
        .count();
    assert_eq!(verifying, 1, "one check, the others joined it");
    assert_eq!(fx.srv.hits("/j/m.onnx").len(), 1, "nothing downloaded");
    assert!(fx.fetcher.status().is_empty());
}

#[cfg(unix)]
#[test]
fn io_error_on_reverify_keeps_the_files() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let spec = fx.model("io", &[("m.onnx", bytes(41, 20_000))], plain);
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    // An unreadable file: the hash fails with an I/O error, not a digest.
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let s = fx.fetcher.reverify(&spec, None);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
    assert_eq!(s.state, ModelState::Failed);
    assert_eq!(s.error.as_ref().unwrap().code, "IO_ERROR", "{s:?}");
    assert!(file.is_file(), "an I/O error deletes nothing");
    // Once readable again it checks out without a download.
    ready(&fx.fetcher.reverify(&spec, None));
    assert_eq!(fx.srv.hits("/io/m.onnx").len(), 1);
}

#[test]
fn unknown_manifest_source_refused() {
    let fx = Fx::new();
    let mut spec = fx.model("u", &[("m.onnx", bytes(42, 1000))], plain);
    for ok in ["bundled", "registry", "dev"] {
        spec.source = ok.into();
        assert!(spec.check().is_ok(), "{ok}");
    }
    spec.source = "elsewhere".into();
    assert_eq!(spec.check().unwrap_err().code, "INVALID_REQUEST");
    assert!(
        matches!(fetch::origins_for(&spec), Origins::Listed(h) if h.is_empty()),
        "an unknown source admits no origin"
    );
}

/// #338: a same-size in-place rewrite right after the identity was recorded (in the same
/// change-time tick, before the fix) is hashed and caught, by `verify` and by `after_job`.
#[test]
fn a_rewrite_in_the_recording_tick_is_caught() {
    let fx = Fx::new();
    let body = bytes(23, 30_000);
    let spec = fx.model("r", &[("m.onnx", body.clone())], plain);
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    let flip = |on: bool| {
        writable(&file, || {
            let mut b = body.clone();
            if on {
                b[7] ^= 1;
            }
            fs::write(&file, b).unwrap();
        })
    };
    for i in 0..50 {
        let recorded = fx.store.verify(&spec, None).unwrap().identities;
        flip(true);
        let e = fx.store.verify(&spec, Some(&recorded)).unwrap_err();
        assert_eq!(e.code, "MODEL_HASH_MISMATCH", "run {i}: {e:?}");
        flip(false);
        let recorded = fx.store.verify(&spec, None).unwrap().identities;
        flip(true);
        let e = fx.store.after_job(&spec, &recorded).unwrap_err();
        assert_eq!(e.code, "ANALYSIS_FAILED", "run {i}: {e:?}");
        flip(false);
    }
    // The probe never outlives a check.
    let probes = |root: &Path| {
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(settle::PROBE_PREFIX)
            })
            .count()
    };
    assert_eq!(probes(&fx.root), 0);
    // A leftover (a crash mid-wait) is swept at start.
    fs::write(fx.root.join(format!("{}9-9", settle::PROBE_PREFIX)), b"x").unwrap();
    fx.store.sweep(&[]);
    assert_eq!(probes(&fx.root), 0);
}

/// A clock that moves only when slept on (#338): mono from 0, wall from `wall`.
struct FakeClock {
    mono: Duration,
    wall: i64,
}

impl settle::Clock for FakeClock {
    fn mono(&mut self) -> Duration {
        self.mono
    }
    fn wall_ns(&mut self) -> i64 {
        self.wall
    }
    fn sleep(&mut self, d: Duration) {
        self.mono += d;
        self.wall += d.as_nanos() as i64;
    }
}

const SEC: i64 = 1_000_000_000;

/// #338: `settle` ends when the filesystem stamps a newer change time, however many polls that
/// takes (independent of the filesystem's granularity).
#[test]
fn settle_waits_for_a_newer_stamp() {
    let mut clock = FakeClock {
        mono: Duration::ZERO,
        wall: 100 * SEC,
    };
    let mut polls = 0;
    let mut stamp = || {
        polls += 1;
        Some(if polls <= 4 { 100 * SEC } else { 100 * SEC + 1 })
    };
    assert!(settle::settle_with(
        100 * SEC,
        100 * SEC,
        Duration::from_secs(3),
        &mut stamp,
        &mut clock
    ));
    assert_eq!(polls, 5, "the same tick four times, then a newer one");
    assert_eq!(clock.mono, Duration::from_millis(4));
}

/// #338: what ends the wait when the stamp never passes the file's, or there is none.
#[test]
fn settle_falls_back_to_the_wall_clock_within_its_deadline() {
    let deadline = Duration::from_secs(3);
    // A change time in the future (a clock step): polled until the deadline, then given up.
    let mut clock = FakeClock {
        mono: Duration::ZERO,
        wall: 100 * SEC,
    };
    let mut polls = 0;
    let future = 160 * SEC;
    let mut same = || {
        polls += 1;
        Some(future)
    };
    assert!(!settle::settle_with(
        future, future, deadline, &mut same, &mut clock
    ));
    assert!(polls > 2_000, "polled every ms until the deadline: {polls}");
    assert_eq!(clock.mono, deadline);
    // No stamp, the wall clock past the file's times (an old file, or a wall clock ahead of the
    // filesystem's): still the 2 s margin, on the monotonic clock (#338 review).
    let mut clock = FakeClock {
        mono: Duration::ZERO,
        wall: 103 * SEC,
    };
    assert!(!settle::settle_with(
        100 * SEC,
        100 * SEC,
        deadline,
        &mut || None,
        &mut clock
    ));
    assert_eq!(clock.mono, Duration::from_secs(2));
    // An exhausted deadline (an earlier file used it) asks no stamp and does not wait.
    let mut clock = FakeClock {
        mono: deadline,
        wall: 100 * SEC,
    };
    let mut asked = false;
    let mut ask = || {
        asked = true;
        Some(1)
    };
    assert!(!settle::settle_with(
        100 * SEC,
        100 * SEC,
        deadline,
        &mut ask,
        &mut clock
    ));
    assert!(!asked);
    assert_eq!(clock.mono, deadline);
    // No stamp, a fresh file: until its times plus the 2 s margin.
    let mut clock = FakeClock {
        mono: Duration::ZERO,
        wall: 100 * SEC,
    };
    assert!(!settle::settle_with(
        100 * SEC,
        99 * SEC,
        deadline,
        &mut || None,
        &mut clock
    ));
    assert_eq!(clock.wall, 102 * SEC);
    // ... bounded by the deadline.
    let mut clock = FakeClock {
        mono: Duration::ZERO,
        wall: 100 * SEC,
    };
    // Not a multiple of the 1 ms or 5 ms sleeps: each sleep is clamped to what is left.
    let short = Duration::from_millis(83) + Duration::from_micros(300);
    assert!(!settle::settle_with(
        100 * SEC,
        100 * SEC,
        short,
        &mut || None,
        &mut clock
    ));
    assert_eq!(clock.mono, short);
    // A missing change time (0) asks no stamp and goes to the fallback (mtime).
    let mut clock = FakeClock {
        mono: Duration::ZERO,
        wall: 100 * SEC,
    };
    let mut asked = false;
    assert!(!settle::settle_with(
        0,
        100 * SEC,
        deadline,
        &mut || {
            asked = true;
            Some(1)
        },
        &mut clock
    ));
    assert!(!asked);
    assert_eq!(clock.wall, 102 * SEC);
    // The real probe leaves nothing behind.
    let tmp = tempfile::tempdir().unwrap();
    use settle::Clock as _;
    let by = settle::RealClock.mono() + Duration::from_secs(1);
    assert!(settle::settle(tmp.path(), 1, 1, by));
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

/// #338 review: on the store's own path, a file whose identity is not the recorded one is settled
/// on its change time before it is hashed; a matching one is neither settled nor hashed.
#[test]
fn verify_settles_an_unmatched_file_before_its_hash() {
    static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn settled(_: &Path, ctime_ns: i64, _: i64, _: Duration) -> bool {
        CALLS.lock().unwrap().push(format!("settle {ctime_ns}"));
        true
    }
    let fx = Fx::new();
    let spec = fx.model("s", &[("m.onnx", bytes(31, 20_000))], plain);
    ready(&fx.fetcher.fetch(spec.clone()).wait());
    let file = fx.root.join(&spec.sha256).join("m.onnx");
    let ctime = store::identity("m.onnx", &file).unwrap().ctime_ns;
    let s = store::Store::open(&fx.root).unwrap().with_settle(settled);
    let mut hashed = |_: &Path| CALLS.lock().unwrap().push("hash".into());
    let v = s.verify_with(&spec, None, &mut hashed).unwrap();
    let calls = std::mem::take(&mut *CALLS.lock().unwrap());
    assert_eq!(calls, [format!("settle {ctime}"), "hash".into()]);
    s.verify_with(&spec, Some(&v.identities), &mut hashed)
        .unwrap();
    assert_eq!(*CALLS.lock().unwrap(), Vec::<String>::new());
}
