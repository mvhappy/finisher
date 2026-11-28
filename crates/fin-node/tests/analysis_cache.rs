//! The analysis cache (plan 8C Task 14, Decisions 1 and 14, review focus 2): an artifact leaves a
//! job's `out/` only through the checked commit (no link, one link, a regular file of exactly the
//! declared size, copied with positional reads, the **copy** parsed and validated, its BLAKE3
//! checked), lands at `cache/analysis/<kind>/<hex16>.json` beside its host-written
//! `<hex16>.meta.json`, and is indexed in `cache/analysis/index.db`; every refusal is
//! `PLUGIN_OUTPUT_INVALID {reason}`. Eviction is least recently used above the cap and never
//! touches a pinned entry; an artifact serves a project only once `serve` names it; the index
//! survives a restart and is rebuilt from the entries on disk. The crate is a napi `cdylib`, so
//! this includes the napi-free modules.

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/analysis/adopt.rs"]
mod adopt;
mod analysis_support;
#[path = "../src/analysis/commit.rs"]
mod commit;
#[path = "../src/analysis/index.rs"]
mod index;
#[path = "../src/analysis/retain.rs"]
mod retain;
#[path = "../src/analysis/store.rs"]
mod store;

use std::fs;
use std::path::PathBuf;

use analysis_support::*;
use commit::CommitArgs;
use fin_core::CoreError;
use fin_core::analysis::{
    ArtifactKind, ArtifactRef, BuiltinArtifactKind, Provider, Recipe, RuntimeClass,
};
use fin_plugin_api::schema_subset::SchemaSubset;
use serde_json::json;
use store::Cache;

#[test]
fn commit_places_the_checked_copy_and_its_row() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(3);
    let mut a = fx.job("j1", &r, &bytes);
    a.projects = vec!["p1".into()];
    let done = cache.commit(&a).unwrap();
    assert!(!done.existed);
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript);
    assert_eq!(done.entry.artifact, id);
    assert_eq!(done.entry.fingerprint, "fp:1");
    assert_eq!(done.entry.bytes, bytes.len() as u64);
    assert_eq!(done.entry.content_blake3, a.content_blake3);
    let file = fx
        .root()
        .join("transcript")
        .join(format!("{}.json", id.hex16));
    assert_eq!(cache.file_of(&id), file);
    assert_eq!(fs::read(&file).unwrap(), bytes);
    // A copy: a new inode, the job's file untouched.
    assert_eq!(fs::read(a.out_dir.join("artifact.json")).unwrap(), bytes);
    let meta: serde_json::Value = serde_json::from_slice(
        &fs::read(
            fx.root()
                .join("transcript")
                .join(format!("{}.meta.json", id.hex16)),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(meta["artifact"], id.to_string());
    assert_eq!(meta["contentBlake3"], a.content_blake3);
    let got = cache.get(&id.to_string(), Some("p1")).unwrap().unwrap();
    assert_eq!(got.recipe, r);
    assert_eq!(cache.status().unwrap().entries, 1);
}

#[cfg(unix)]
#[test]
fn commit_refuses_symlink() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(2);
    let out = fx.out("j1");
    let real = fx.jobs.join("elsewhere.json");
    fs::write(&real, &bytes).unwrap();
    std::os::unix::fs::symlink(&real, out.join("artifact.json")).unwrap();
    let e = cache.commit(&args(out.clone(), &r, &bytes)).unwrap_err();
    assert_eq!(reason(&e), "link");
    // No refusal names a host path.
    assert!(!e.message.contains(fx.jobs.to_str().unwrap()), "{e:?}");
    // A linked `out/` itself is refused the same way.
    let other = fx.out("j2");
    fs::write(other.join("artifact.json"), &bytes).unwrap();
    let linked = fx.jobs.join("j3");
    std::os::unix::fs::symlink(other.parent().unwrap(), &linked).unwrap();
    let e = cache
        .commit(&args(linked.join("out"), &r, &bytes))
        .unwrap_err();
    assert_eq!(reason(&e), "link");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_refuses_hardlink() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(2);
    let a = fx.job("j1", &r, &bytes);
    fs::hard_link(a.out_dir.join("artifact.json"), fx.jobs.join("kept.json")).unwrap();
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(reason(&e), "linked");
    assert_empty(&fx, &cache);
}

#[cfg(unix)]
#[test]
fn commit_refuses_fifo() {
    use std::os::unix::ffi::OsStrExt;
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(2);
    let out = fx.out("j1");
    let path = out.join("artifact.json");
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    // Refused without blocking on the FIFO (no writer ever opens it).
    let e = cache.commit(&args(out, &r, &bytes)).unwrap_err();
    assert_eq!(reason(&e), "notRegular");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_refuses_a_directory() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(2);
    let out = fx.out("j2");
    fs::create_dir(out.join("artifact.json")).unwrap();
    let e = cache.commit(&args(out, &r, &bytes)).unwrap_err();
    assert_eq!(reason(&e), "notRegular");
    assert_empty(&fx, &cache);
}

/// A plugin that leaves its output unreadable to the host (mode 000): a refusal of the plugin's
/// output (`notRegular`), never the host's `CACHE_IO`. Root reads anything, so it is skipped then.
#[cfg(unix)]
#[test]
fn commit_refuses_an_unreadable_output() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: no arguments, no side effects.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped: root reads a mode-000 file");
        return;
    }
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let a = fx.job("j1", &recipe("fp:1", 1), &transcript_bytes(2));
    let path = a.out_dir.join("artifact.json");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(reason(&e), "notRegular", "{e:?}");
    assert!(e.details.get("cause").is_some(), "{e:?}");
    assert!(!e.message.contains(fx.jobs.to_str().unwrap()), "{e:?}");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_empty(&fx, &cache);
}

/// The host's own mistake (an `out/` that is not an absolute path) is `INVALID_REQUEST`, not a
/// refusal of the plugin's output.
#[test]
fn commit_refuses_a_relative_out_dir_as_the_hosts() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let mut a = fx.job("j1", &recipe("fp:1", 1), &transcript_bytes(2));
    a.out_dir = PathBuf::from("jobs/j1/out");
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_refuses_size_mismatch() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(2);
    for declared in [bytes.len() as u64 - 1, bytes.len() as u64 + 1, 0] {
        let mut a = fx.job("j1", &r, &bytes);
        a.bytes = declared;
        let e = cache.commit(&a).unwrap_err();
        assert_eq!(reason(&e), "size", "declared {declared}");
    }
    // Over the 64 MiB cap whatever the file holds.
    let mut a = fx.job("j2", &r, &bytes);
    a.bytes = (64 << 20) + 1;
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(reason(&e), "size");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_detects_truncation_during_copy() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(50);
    let a = fx.job("j1", &r, &bytes);
    let path = a.out_dir.join("artifact.json");
    // Between the checks and the copy, the plugin's file shrinks: positional reads come back
    // short, which is `truncated` (never a `SIGBUS`: nothing is mapped).
    cache.faults.after_open = Some(Box::new(move || {
        let f = fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(10).unwrap();
    }));
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(reason(&e), "truncated");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_detects_growth_during_copy() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let bytes = transcript_bytes(5);
    let a = fx.job("j1", &recipe("fp:1", 1), &bytes);
    let path = a.out_dir.join("artifact.json");
    // Between the checks and the copy, the plugin's file grows past its declared size.
    cache.faults.after_open = Some(Box::new(move || {
        use std::io::Write;
        let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"   ").unwrap();
    }));
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(reason(&e), "size");
    // Only the reason and the message: no host path or file name in the details.
    assert!(e.details.get("file").is_none(), "{e:?}");
    assert_empty(&fx, &cache);
}

/// The second rename (the artifact into place) fails after the first (its meta) succeeded: the
/// placed meta, both staging files and the row are all gone, and the error is the host's.
#[test]
fn a_failed_second_rename_leaves_nothing() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let a = fx.job("j1", &r, &transcript_bytes(2));
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript);
    // A non-empty directory where the artifact goes: a file cannot be renamed over it.
    let blocker = cache.file_of(&id);
    fs::create_dir_all(blocker.join("inside")).unwrap();
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(e.code, "CACHE_IO", "{e:?}");
    let meta = blocker.with_file_name(format!("{}.meta.json", id.hex16));
    assert!(!meta.exists(), "the placed meta is left");
    assert_eq!(cache.status().unwrap().entries, 0);
    let staging: Vec<_> = fs::read_dir(fx.root())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".tmp"))
        .collect();
    assert!(staging.is_empty(), "staging left: {staging:?}");
}

#[test]
fn commit_refuses_schema_violation() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let mut unknown: serde_json::Value = serde_json::from_slice(&transcript_bytes(1)).unwrap();
    unknown["extra"] = json!(1);
    let past_end = {
        let mut v: serde_json::Value = serde_json::from_slice(&transcript_bytes(1)).unwrap();
        v["words"][0]["endMs"] = json!(DURATION_MS + 1);
        v["segments"][0]["endMs"] = json!(DURATION_MS + 1);
        v
    };
    for (what, bytes) in [
        ("not json", b"{nope".to_vec()),
        ("unknown field", serde_json::to_vec(&unknown).unwrap()),
        ("past the input", serde_json::to_vec(&past_end).unwrap()),
    ] {
        let a = fx.job("j1", &r, &bytes);
        let e = cache.commit(&a).unwrap_err();
        assert_eq!(reason(&e), "schema", "{what}");
    }
    // The result's file name: a plain name, joined by the host to this job's `out/`.
    let bytes = transcript_bytes(1);
    for name in [
        "../artifact.json",
        "/etc/passwd",
        "a/b.json",
        "..",
        "",
        "Artifact.json",
        ".hidden",
        "con.json",
        "lpt1",
        &"a".repeat(65),
    ] {
        let mut a = fx.job("j2", &r, &bytes);
        a.file = name.into();
        let e = cache.commit(&a).unwrap_err();
        assert_eq!(reason(&e), "schema", "{name:?}");
    }
    // A listed file that is not there.
    let mut a = fx.job("j3", &r, &bytes);
    a.file = "other.json".into();
    assert_eq!(reason(&cache.commit(&a).unwrap_err()), "schema");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_refuses_hash_mismatch() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(2);
    let mut a = fx.job("j1", &r, &bytes);
    a.content_blake3 = blake3::hash(b"something else").to_hex().to_string();
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(reason(&e), "schema");
    assert_eq!(e.details["rule"], "contentBlake3");
    assert_empty(&fx, &cache);
    // A ref that is not the recipe's: the host's own mistake, refused before anything is read.
    let mut a = fx.job("j2", &r, &bytes);
    a.artifact = ArtifactRef::new(BuiltinArtifactKind::Transcript, "0123456789abcdef").unwrap();
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    assert_empty(&fx, &cache);
}

#[test]
fn commit_is_idempotent() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = transcript_bytes(3);
    let first = cache.commit(&fx.job("j1", &r, &bytes)).unwrap();
    fx.tick();
    let mut again = fx.job("j2", &r, &bytes);
    again.projects = vec!["p2".into()];
    let second = cache.commit(&again).unwrap();
    assert!(second.existed);
    assert_eq!(second.entry.artifact, first.entry.artifact);
    assert_eq!(second.entry.created_at, first.entry.created_at);
    assert_eq!(cache.status().unwrap().entries, 1);
    // The second commit still names the projects it serves.
    assert!(
        cache
            .get(&first.entry.artifact.to_string(), Some("p2"))
            .unwrap()
            .is_some()
    );
    // A second output that fails its checks is refused even though the ref is cached.
    let mut bad = fx.job("j3", &r, &bytes);
    bad.bytes += 1;
    assert_eq!(reason(&cache.commit(&bad).unwrap_err()), "size");
    let files: Vec<_> = fs::read_dir(fx.root().join("transcript"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(files.len(), 2, "the artifact and its meta");
}

#[test]
fn lru_respects_pins() {
    let fx = Fx::new();
    let bytes = transcript_bytes(20);
    let n = bytes.len() as u64;
    // Room for two artifacts.
    let (mut cache, _) = fx.open(Some(2 * n + n / 2));
    let ids: Vec<String> = (0..2)
        .map(|i| {
            fx.tick();
            let e = cache
                .commit(&fx.job(&format!("j{i}"), &recipe("fp:1", i), &bytes))
                .unwrap();
            e.entry.artifact.to_string()
        })
        .collect();
    // The oldest is a running job's input: never evicted.
    assert!(cache.pin(&ids[0], "job:run1").unwrap());
    fx.tick();
    let third = cache
        .commit(&fx.job("j2", &recipe("fp:1", 2), &bytes))
        .unwrap()
        .entry
        .artifact
        .to_string();
    // Over the cap: the least recently used unpinned entry (the second) went.
    assert!(cache.get(&ids[0], None).unwrap().is_some());
    assert!(cache.get(&ids[1], None).unwrap().is_none());
    assert!(cache.get(&third, None).unwrap().is_some());
    // An open project's captions cite the third: pinned for `project:<id>`.
    assert!(cache.pin(&third, "project:p1").unwrap());
    fx.tick();
    let g = cache.gc(Some(0)).unwrap();
    assert_eq!(g.evicted, 0, "both are pinned");
    assert_eq!(cache.release("job:run1").unwrap(), 1);
    let g = cache.gc(Some(0)).unwrap();
    assert_eq!(g.evicted, 1);
    assert!(cache.get(&ids[0], None).unwrap().is_none());
    assert!(cache.get(&third, None).unwrap().is_some());
    assert!(cache.unpin(&third, "project:p1").unwrap());
    cache.gc(Some(0)).unwrap();
    assert_eq!(cache.status().unwrap().entries, 0);
    assert_empty(&fx, &cache);
    // A holder is `job:<id>` or `project:<id>`.
    assert!(cache.pin(&third, "nobody").is_err());
    // The default cap is 2 GiB.
    let (cache, _) = fx.open(None);
    assert_eq!(cache.status().unwrap().cap_bytes, 2 << 30);
}

/// 6E Task 29: an automatic refresh pins every artifact of the asset's old content for
/// `refresh:<branch>:<txId>` until it can no longer be undone; another content's are not held.
#[test]
fn pin_fingerprint_holds_the_old_content_until_released() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let bytes = transcript_bytes(4);
    let mut commit = |job: &str, fp: &str, n: u64| {
        fx.tick();
        let e = cache.commit(&fx.job(job, &recipe(fp, n), &bytes)).unwrap();
        e.entry.artifact.to_string()
    };
    let old = [commit("j0", "fp:old", 0), commit("j1", "fp:old", 1)];
    let other = commit("j2", "fp:new", 2);
    assert_eq!(cache.pin_fingerprint("fp:old", "refresh:t1").unwrap(), 2);
    // Again: nothing more (already held); an unknown content pins nothing.
    assert_eq!(cache.pin_fingerprint("fp:old", "refresh:t1").unwrap(), 0);
    assert_eq!(cache.pin_fingerprint("fp:none", "refresh:t1").unwrap(), 0);
    for id in &old {
        assert_eq!(cache.pins_of(id).unwrap(), vec!["refresh:t1".to_string()]);
    }
    assert!(cache.pins_of(&other).unwrap().is_empty());
    // Held against eviction; the other content's artifact goes.
    let g = cache.gc(Some(0)).unwrap();
    assert_eq!(g.evicted, 1);
    assert!(cache.get(&old[0], None).unwrap().is_some());
    // Per branch too (`refresh:<branch>:<txId>`), released on its own.
    assert_eq!(
        cache.pin_fingerprint("fp:old", "refresh:main:t1").unwrap(),
        2
    );
    assert_eq!(cache.release("refresh:main:t1").unwrap(), 2);
    // Released (undone, or the asset removed): evictable again.
    assert_eq!(cache.release("refresh:t1").unwrap(), 2);
    assert_eq!(cache.gc(Some(0)).unwrap().evicted, 2);
    // A malformed holder is refused.
    assert!(cache.pin_fingerprint("fp:old", "refresh:").is_err());
    assert!(cache.pin_fingerprint("fp:old", "refresh:main:").is_err());
    assert!(cache.pin_fingerprint("fp:old", "refresh:a:b:c").is_err());
}

#[test]
fn entry_projects_gate_serve() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let id = cache
        .commit(&fx.job("j1", &r, &transcript_bytes(2)))
        .unwrap()
        .entry
        .artifact
        .to_string();
    // Made by a library stage: it serves no project yet.
    assert!(cache.get(&id, Some("p1")).unwrap().is_none());
    assert!(
        cache
            .find(
                "fp:1",
                BuiltinArtifactKind::Transcript.into(),
                None,
                Some("p1")
            )
            .unwrap()
            .is_none()
    );
    // The host itself (no project) reaches it.
    assert!(cache.get(&id, None).unwrap().is_some());
    assert!(cache.serve("p1", &id).unwrap());
    assert!(cache.get(&id, Some("p1")).unwrap().is_some());
    assert!(cache.get(&id, Some("p2")).unwrap().is_none());
    assert_eq!(cache.projects_of(&id).unwrap(), vec!["p1".to_string()]);
    // `serve` of nothing, or of a malformed ref, says so.
    assert!(!cache.serve("p1", "ar:transcript:0000000000000000").unwrap());
    assert!(!cache.serve("p1", "nonsense").unwrap());
    assert!(cache.serve("bad id!", &id).is_err());
}

#[test]
fn find_answers_the_newest_for_this_runtime() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let bytes = transcript_bytes(2);
    let old = cache
        .commit(&fx.job("j1", &recipe("fp:1", 1), &bytes))
        .unwrap()
        .entry
        .artifact
        .to_string();
    fx.tick();
    let new = cache
        .commit(&fx.job("j2", &recipe("fp:1", 2), &bytes))
        .unwrap()
        .entry
        .artifact
        .to_string();
    fx.tick();
    let mut gpu = recipe("fp:1", 3);
    gpu.runtime.provider = Provider::Gpu;
    let on_gpu = cache
        .commit(&fx.job("j3", &gpu, &bytes))
        .unwrap()
        .entry
        .artifact
        .to_string();
    let cpu = recipe("fp:1", 0).runtime;
    let found = |c: &mut Cache, rt: Option<&RuntimeClass>| {
        c.find("fp:1", BuiltinArtifactKind::Transcript.into(), rt, None)
            .unwrap()
            .map(|e| e.artifact.to_string())
    };
    assert_eq!(found(&mut cache, Some(&cpu)), Some(new.clone()));
    assert_eq!(found(&mut cache, None), Some(on_gpu));
    assert_ne!(old, new);
    assert!(
        cache
            .find("fp:2", BuiltinArtifactKind::Transcript.into(), None, None)
            .unwrap()
            .is_none()
    );
    assert!(
        cache
            .find("fp:1", BuiltinArtifactKind::Scenes.into(), None, None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn index_survives_restart_and_adopts_orphans() {
    let fx = Fx::new();
    let bytes = transcript_bytes(4);
    let (kept, orphan, tampered) = {
        let (mut cache, _) = fx.open(None);
        let mut a = fx.job("j1", &recipe("fp:1", 1), &bytes);
        a.projects = vec!["p1".into()];
        let kept = cache.commit(&a).unwrap().entry.artifact.to_string();
        let orphan = cache
            .commit(&fx.job("j2", &recipe("fp:1", 2), &bytes))
            .unwrap()
            .entry
            .artifact
            .to_string();
        let tampered = cache
            .commit(&fx.job("j3", &recipe("fp:1", 3), &bytes))
            .unwrap()
            .entry
            .artifact
            .to_string();
        assert!(cache.pin(&kept, "job:j9").unwrap());
        (kept, orphan, tampered)
    };
    // A restart: the rows are there, the pins are not (no pin outlives a run).
    {
        let (mut cache, adopted) = fx.open(None);
        assert_eq!(adopted.adopted, 0);
        assert!(cache.get(&kept, Some("p1")).unwrap().is_some());
        assert!(cache.pins_of(&kept).unwrap().is_empty());
        assert_eq!(cache.status().unwrap().entries, 3);
    }
    // The index is lost, a crash left a staging file, a tampered artifact, an artifact without
    // its meta and a stray file.
    let root = fx.root();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(root.join(format!("index.db{suffix}")));
    }
    fs::write(root.join(".tmp-1-2-x.json"), b"half").unwrap();
    let t = ArtifactRef::parse(&tampered).unwrap();
    fs::write(
        root.join("transcript").join(format!("{}.json", t.hex16)),
        transcript_bytes(5),
    )
    .unwrap();
    let lone = "fedcba9876543210";
    fs::write(root.join("transcript").join(format!("{lone}.json")), &bytes).unwrap();
    // A meta whose artifact never arrived (a crash between the two renames).
    let lone_meta = root.join("transcript").join("0123456789abcdef.meta.json");
    fs::write(&lone_meta, b"{}").unwrap();
    fs::write(root.join("transcript").join("stray.txt"), b"x").unwrap();
    let (mut cache, adopted) = fx.open(None);
    assert!(adopted.index_replaced || adopted.adopted > 0);
    assert_eq!(adopted.adopted, 2, "{adopted:?}");
    assert_eq!(adopted.deleted, 4, "{adopted:?}");
    assert!(!lone_meta.exists());
    // Adopted entries serve no project until a commit or `serve` names one.
    assert!(cache.get(&kept, None).unwrap().is_some());
    assert!(cache.get(&kept, Some("p1")).unwrap().is_none());
    assert!(cache.get(&orphan, None).unwrap().is_some());
    assert!(cache.get(&tampered, None).unwrap().is_none());
    let names: Vec<String> = fs::read_dir(root.join("transcript"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(!root.join(".tmp-1-2-x.json").exists());
    // A row whose file went is dropped at the next open.
    let k = ArtifactRef::parse(&kept).unwrap();
    drop(cache);
    fs::remove_file(root.join("transcript").join(format!("{}.json", k.hex16))).unwrap();
    let (mut cache, adopted) = fx.open(None);
    assert_eq!(adopted.dropped, 1);
    assert!(cache.get(&kept, None).unwrap().is_none());
    assert_eq!(cache.status().unwrap().entries, 1);
}

#[test]
fn a_damaged_index_is_replaced_and_rebuilt() {
    let fx = Fx::new();
    let id = {
        let (mut cache, _) = fx.open(None);
        cache
            .commit(&fx.job("j1", &recipe("fp:1", 1), &transcript_bytes(2)))
            .unwrap()
            .entry
            .artifact
            .to_string()
    };
    let root = fx.root();
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(root.join(format!("index.db{suffix}")));
    }
    fs::write(root.join("index.db"), b"not a database at all, just bytes").unwrap();
    let (mut cache, adopted) = fx.open(None);
    assert!(adopted.index_replaced);
    assert_eq!(adopted.adopted, 1);
    assert!(cache.get(&id, None).unwrap().is_some());
}

// Publisher-qualified kinds (#313, arch D47 Decisions 4, 7 and 10).

const FACES: &str = "@acme/vision:faces";

fn faces() -> ArtifactKind {
    ArtifactKind::parse(FACES).unwrap()
}

/// The pack kind's format (its analyzer's `artifactSchema`, #451): `{faces?: [{atMs, label?}], pad?}`.
fn faces_schema() -> SchemaSubset {
    SchemaSubset::new(json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "pad": { "type": "string" },
            "faces": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["atMs"],
                    "properties": {
                        "atMs": { "type": "integer", "minimum": 0 },
                        "label": { "type": "string", "enum": ["face"] }
                    }
                }
            }
        }
    }))
}

/// The commit arguments of `bytes` as an artifact of the pack kind `kind`, in the format
/// [`faces_schema`].
fn pack_job(fx: &Fx, job: &str, kind: &ArtifactKind, recipe: &Recipe, bytes: &[u8]) -> CommitArgs {
    let mut a = fx.job(job, recipe, bytes);
    a.artifact = recipe.artifact_ref(kind.clone());
    a.schema = Some(faces_schema());
    a
}

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// #616: a kind folder segment that is a link (made while the cache is open, or a pack kind's
/// `@<publisher>`/`<name>`, which the adoption leaves alone) refuses the commit, `CACHE_IO`, and
/// nothing is written through it.
#[cfg(unix)]
#[test]
fn a_commit_never_writes_through_a_kind_folder_link() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let away = fx.jobs.join("away");
    fs::create_dir_all(&away).unwrap();
    let links = [
        fx.root().join("transcript"),
        fx.root().join("@acme"),
        fx.root().join("@other").join("vision"),
    ];
    fs::create_dir_all(fx.root().join("@other")).unwrap();
    for l in &links {
        std::os::unix::fs::symlink(&away, l).unwrap();
    }
    let r = recipe("fp:1", 1);
    let other = ArtifactKind::parse("@other/vision:faces").unwrap();
    let jobs = [
        fx.job("j1", &r, &transcript_bytes(2)),
        pack_job(&fx, "j2", &faces(), &r, br#"{"faces":[]}"#),
        pack_job(&fx, "j3", &other, &r, br#"{"faces":[]}"#),
    ];
    for job in &jobs {
        let e = cache.commit(job).unwrap_err();
        assert_eq!(e.code, "CACHE_IO", "{e:?}");
        assert!(
            cache
                .get(&job.artifact.to_string(), None)
                .unwrap()
                .is_none()
        );
    }
    assert!(names_in(&away).is_empty(), "{:?}", names_in(&away));
    // Nothing staged is left behind.
    let staged = |root: &std::path::Path| {
        names_in(root)
            .into_iter()
            .filter(|n| n.starts_with(".tmp-"))
            .collect::<Vec<_>>()
    };
    assert!(staged(&fx.root()).is_empty(), "{:?}", staged(&fx.root()));
    // A dangling link is refused alike.
    std::os::unix::fs::symlink(fx.jobs.join("nowhere"), fx.root().join("@dangle")).unwrap();
    let dangle = ArtifactKind::parse("@dangle/vision:faces").unwrap();
    let e = cache
        .commit(&pack_job(&fx, "j5", &dangle, &r, br#"{"faces":[]}"#))
        .unwrap_err();
    assert_eq!(e.code, "CACHE_IO", "{e:?}");
    assert!(!fx.jobs.join("nowhere").exists());
    // A file where a kind folder goes is refused alike.
    fs::remove_file(&links[0]).unwrap();
    fs::write(&links[0], b"x").unwrap();
    assert_eq!(cache.commit(&jobs[0]).unwrap_err().code, "CACHE_IO");
    // Missing segments are made, as before.
    let fresh = ArtifactKind::parse("@new/vision:faces").unwrap();
    cache
        .commit(&pack_job(&fx, "j4", &fresh, &r, br#"{"faces":[]}"#))
        .unwrap();
    assert!(fx.root().join("@new").join("vision").join("faces").is_dir());
}

#[test]
fn a_pack_kind_lands_under_its_plugin_and_is_found_and_counted() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = br#"{"faces":[{"atMs":0}]}"#.to_vec();
    let done = cache
        .commit(&pack_job(&fx, "j1", &faces(), &r, &bytes))
        .unwrap();
    assert!(!done.existed);
    let id = done.entry.artifact.clone();
    assert_eq!(id.kind, faces());
    assert!(id.to_string().starts_with("ar:@acme/vision:faces:"), "{id}");
    assert_eq!(done.entry.kind.to_string(), FACES);
    // `@pub/name/<kind>/`: no `:` in any segment.
    let dir = fx.root().join("@acme").join("vision").join("faces");
    assert_eq!(cache.file_of(&id), dir.join(format!("{}.json", id.hex16)));
    assert_eq!(
        names_in(&dir),
        vec![
            format!("{}.json", id.hex16),
            format!("{}.meta.json", id.hex16)
        ]
    );
    assert_eq!(fs::read(cache.file_of(&id)).unwrap(), bytes);
    // The napi `fileOf` answers the same path.
    assert_eq!(store::artifact_file(&fx.root(), &id), cache.file_of(&id));
    // A built-in beside it keeps `<kind>/<hex16>.json` byte for byte.
    let t = cache
        .commit(&fx.job("j2", &recipe("fp:1", 2), &transcript_bytes(2)))
        .unwrap()
        .entry
        .artifact;
    assert!(t.to_string().starts_with("ar:transcript:"));
    assert_eq!(
        cache.file_of(&t),
        fx.root()
            .join("transcript")
            .join(format!("{}.json", t.hex16))
    );
    assert_eq!(store::artifact_file(&fx.root(), &t), cache.file_of(&t));
    // Found by fingerprint, of its own kind only.
    let found = cache.find("fp:1", faces(), None, None).unwrap().unwrap();
    assert_eq!(found.artifact, id);
    let other = ArtifactKind::parse("@acme/vision:hands").unwrap();
    assert!(cache.find("fp:1", other, None, None).unwrap().is_none());
    assert!(cache.get(&id.to_string(), None).unwrap().is_some());
    // Counted with its full name.
    let status = cache.status().unwrap();
    assert_eq!(status.entries, 2);
    assert_eq!(status.by_kind.get(FACES), Some(&1), "{:?}", status.by_kind);
    assert_eq!(status.by_kind.get("transcript"), Some(&1));
    assert_eq!(status.by_kind.len(), 2);
}

#[test]
fn a_pack_kind_commit_checks_size_an_object_and_its_schema() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    // A JSON object in the analyzer's format passes (#451).
    for (i, ok) in [
        &br#"{}"#[..],
        br#"{"faces":[{"atMs":0},{"atMs":5,"label":"face"}]}"#,
    ]
    .iter()
    .enumerate()
    {
        let r = recipe("fp:ok", i as u64);
        cache
            .commit(&pack_job(&fx, "ok", &faces(), &r, ok))
            .unwrap();
    }
    // Not an object: `rule: object`, checked before the schema.
    for (what, bytes) in [
        ("an array", b"[1]".to_vec()),
        ("a string", b"\"x\"".to_vec()),
        ("a number", b"1".to_vec()),
        ("null", b"null".to_vec()),
        ("not json", b"{nope".to_vec()),
        ("empty", Vec::new()),
    ] {
        let e = cache
            .commit(&pack_job(&fx, "j1", &faces(), &r, &bytes))
            .unwrap_err();
        assert_eq!(reason(&e), "schema", "{what}");
        assert_eq!(e.details["rule"], "object", "{what}");
    }
    // Over 64 MiB is `size`, as for any kind.
    let mut a = pack_job(&fx, "j2", &faces(), &r, b"{}");
    a.bytes = commit::MAX_ARTIFACT_BYTES + 1;
    assert_eq!(reason(&cache.commit(&a).unwrap_err()), "size");
    assert_eq!(cache.status().unwrap().entries, 2);
    // A reserved built-in is still `schema` (refused before a job runs).
    let mut a = fx.job("j3", &r, b"{}");
    a.artifact = r.artifact_ref(BuiltinArtifactKind::Scenes);
    assert_eq!(reason(&cache.commit(&a).unwrap_err()), "schema");
}

#[test]
fn a_pack_kind_copy_outside_its_schema_is_refused_with_its_problems() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = br#"{"faces":[{"atMs":-1},{"label":"x","atMs":1}],"other":1}"#;
    let e = cache
        .commit(&pack_job(&fx, "j1", &faces(), &r, bytes))
        .unwrap_err();
    assert_eq!(reason(&e), "schema");
    assert_eq!(e.details["rule"], "artifactSchema");
    assert_eq!(e.details["truncated"], false);
    assert_eq!(
        e.details["problems"],
        json!([
            { "path": "/faces/0/atMs", "reason": "minimum" },
            { "path": "/faces/1/label", "reason": "enum" },
            { "path": "/other", "reason": "additionalProperties" },
        ])
    );
    // Nothing was written.
    assert_eq!(cache.status().unwrap().entries, 0);
    assert!(names_in(&fx.root().join("@acme")).is_empty());
    // Over 16 problems: the first 16, sorted by path, and `truncated`.
    let many = json!({ "faces": vec![json!({ "atMs": "x" }); 100] });
    let bytes = serde_json::to_vec(&many).unwrap();
    let e = cache
        .commit(&pack_job(&fx, "j2", &faces(), &r, &bytes))
        .unwrap_err();
    assert_eq!(e.details["rule"], "artifactSchema");
    assert_eq!(e.details["truncated"], true);
    let problems = e.details["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 16);
    assert!(
        problems
            .iter()
            .all(|p| p["reason"] == "type" && p.as_object().unwrap().len() == 2)
    );
    // A huge offending value is in neither the details nor the message; a long path is cut.
    let huge = "q".repeat(1 << 20);
    let long_key = "k".repeat(4096);
    let mut v = json!({ "faces": [{ "atMs": 1, "label": huge }] });
    v[long_key.as_str()] = json!(1);
    let bytes = serde_json::to_vec(&v).unwrap();
    let e = cache
        .commit(&pack_job(&fx, "j3", &faces(), &r, &bytes))
        .unwrap_err();
    let details = e.details.to_string();
    assert!(!details.contains("qqqq"), "{} bytes", details.len());
    assert!(!e.message.contains("qqqq"));
    assert!(details.len() < 2048, "{} bytes", details.len());
    let problems = e.details["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(problems[0]["path"], "/faces/0/label");
    let cut = problems[1]["path"].as_str().unwrap();
    assert!(cut.len() <= 256 && cut.starts_with("/kkk"), "{}", cut.len());
    // A cut that would land inside a character stops before it.
    let mut v = json!({});
    v["é".repeat(1000).as_str()] = json!(1);
    let bytes = serde_json::to_vec(&v).unwrap();
    let e = cache
        .commit(&pack_job(&fx, "j4", &faces(), &r, &bytes))
        .unwrap_err();
    assert_eq!(
        e.details["problems"][0]["path"].as_str().unwrap().len(),
        255
    );
    assert_eq!(cache.status().unwrap().entries, 0);
}

#[test]
fn a_recommit_is_checked_against_the_schema_passed() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let bytes = br#"{"faces":[{"atMs":1}]}"#;
    let done = cache
        .commit(&pack_job(&fx, "j1", &faces(), &r, bytes))
        .unwrap();
    assert!(!done.existed);
    // The same ref again with a schema the copy does not match: refused, the entry kept.
    let mut a = pack_job(&fx, "j2", &faces(), &r, bytes);
    a.schema = Some(SchemaSubset::new(json!({
        "type": "object", "additionalProperties": false, "properties": {}
    })));
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(e.details["rule"], "artifactSchema");
    assert!(
        cache
            .get(&done.entry.artifact.to_string(), None)
            .unwrap()
            .is_some()
    );
    let again = cache
        .commit(&pack_job(&fx, "j3", &faces(), &r, bytes))
        .unwrap();
    assert!(again.existed);
}

#[test]
fn the_schema_argument_is_the_hosts_and_checked_first() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let host = |e: CoreError| {
        assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
        assert_eq!(e.details["reason"], "artifactSchema", "{e:?}");
        assert_eq!(e.details["cache"], "analysis");
    };
    // A pack kind without one; the plugin's file is not touched (it is not even there).
    let mut a = pack_job(&fx, "j1", &faces(), &r, b"{}");
    a.schema = None;
    a.file = "missing.json".into();
    host(cache.commit(&a).unwrap_err());
    // A built-in kind with one.
    let mut a = fx.job("j2", &r, &transcript_bytes(1));
    a.schema = Some(faces_schema());
    host(cache.commit(&a).unwrap_err());
    // A schema outside the subset.
    for bad in [
        json!({ "type": "object" }),
        json!({ "type": "array", "items": { "type": "string" } }),
        json!({ "type": "object", "additionalProperties": false, "$ref": "#" }),
    ] {
        let mut a = pack_job(&fx, "j3", &faces(), &r, b"{}");
        a.schema = Some(SchemaSubset::new(bad.clone()));
        a.file = "missing.json".into();
        host(cache.commit(&a).unwrap_err());
    }
    assert_eq!(cache.status().unwrap().entries, 0);
    // The napi argument carries it as `schema`.
    let a: CommitArgs = serde_json::from_value(json!({
        "outDir": "/x", "file": "a.json", "bytes": 2, "contentBlake3": "c",
        "artifact": r.artifact_ref(faces()).to_string(), "recipe": r, "durationMs": 1,
        "schema": { "type": "object", "additionalProperties": false }
    }))
    .unwrap();
    assert!(a.schema.is_some());
    // A present `null` does not parse (a built-in's commit cannot carry the key).
    let napi = |schema: serde_json::Value| {
        serde_json::from_value::<CommitArgs>(json!({
            "outDir": "/x", "file": "a.json", "bytes": 2, "contentBlake3": "c",
            "artifact": r.artifact_ref(BuiltinArtifactKind::Transcript).to_string(),
            "recipe": r, "durationMs": 1, "schema": schema
        }))
    };
    assert!(napi(serde_json::Value::Null).is_err());
}

/// A schema of one property `x` of type `ty`.
fn x_of(ty: &str) -> SchemaSubset {
    SchemaSubset::new(json!({
        "type": "object", "additionalProperties": false, "required": ["x"],
        "properties": { "x": { "type": ty } }
    }))
}

#[test]
fn a_recommit_never_answers_a_cached_copy_outside_the_schema_passed() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let old = br#"{"x":1}"#;
    let mut a = pack_job(&fx, "j1", &faces(), &r, old);
    a.schema = Some(x_of("integer"));
    a.projects = vec!["p1".into()];
    let first = cache.commit(&a).unwrap();
    assert!(!first.existed);
    let id = first.entry.artifact.to_string();
    assert!(cache.pin(&id, "job:7").unwrap());
    let meta = fs::read(
        fx.root()
            .join("@acme/vision/faces")
            .join(format!("{}.meta.json", first.entry.artifact.hex16)),
    )
    .unwrap();
    // The same ref, another copy under another schema (a plugin bug: a schema change takes a
    // new analyzer version, which re-keys): the cached `{"x":1}` fails it, so the commit is
    // refused and nothing changes; the new copy is not kept.
    let mut b = pack_job(&fx, "j2", &faces(), &r, br#"{"x":"face"}"#);
    b.schema = Some(x_of("string"));
    b.projects = vec!["p2".into()];
    let e = cache.commit(&b).unwrap_err();
    assert_eq!(reason(&e), "schema");
    assert_eq!(e.details["rule"], "artifactSchema");
    assert_eq!(e.details["cached"], true);
    assert_eq!(e.details["truncated"], false);
    assert_eq!(
        e.details["problems"],
        json!([{ "path": "/x", "reason": "type" }])
    );
    assert_eq!(fs::read(cache.file_of(&first.entry.artifact)).unwrap(), old);
    assert_eq!(
        fs::read(
            fx.root()
                .join("@acme/vision/faces")
                .join(format!("{}.meta.json", first.entry.artifact.hex16))
        )
        .unwrap(),
        meta
    );
    let entry = cache.get(&id, None).unwrap().unwrap();
    assert_eq!(entry.content_blake3, first.entry.content_blake3);
    assert_eq!(cache.projects_of(&id).unwrap(), ["p1"]);
    assert_eq!(cache.pins_of(&id).unwrap(), ["job:7"]);
    assert_eq!(cache.status().unwrap().entries, 1);
    // A different copy the cached one also satisfies: the cached entry is answered.
    let mut c = pack_job(&fx, "j3", &faces(), &r, br#"{"x":2}"#);
    c.schema = Some(x_of("integer"));
    let again = cache.commit(&c).unwrap();
    assert!(again.existed);
    assert_eq!(fs::read(cache.file_of(&first.entry.artifact)).unwrap(), old);
}

/// A row whose digest equals the incoming copy's is not trusted for the schema: after a power
/// loss an index row may outlive a gc and stand over bytes a later commit wrote (review of
/// #451). Simulated by rewriting the cached file under its row.
#[test]
fn a_recommit_checks_the_cached_file_not_its_row() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let old = br#"{"x":1}"#;
    let mut a = pack_job(&fx, "j1", &faces(), &r, old);
    a.schema = Some(x_of("integer"));
    let first = cache.commit(&a).unwrap();
    let file = cache.file_of(&first.entry.artifact);
    fs::write(&file, br#"{"x":"face"}"#).unwrap();
    let mut b = pack_job(&fx, "j2", &faces(), &r, old);
    b.schema = Some(x_of("integer"));
    let e = cache.commit(&b).unwrap_err();
    assert_eq!(e.details["rule"], "artifactSchema");
    assert_eq!(e.details["cached"], true);
    assert_eq!(fs::read(&file).unwrap(), br#"{"x":"face"}"#);
}

#[test]
fn a_bad_file_name_is_refused_briefly() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let mut a = fx.job("j1", &r, &transcript_bytes(1));
    a.file = "A".repeat(1 << 20);
    let e = cache.commit(&a).unwrap_err();
    assert_eq!(e.details["rule"], "file");
    assert!(e.message.len() < 256, "{}", e.message.len());
}

#[test]
fn a_pack_kind_is_lru_evicted() {
    let fx = Fx::new();
    let bytes = serde_json::to_vec(&json!({"pad": "x".repeat(400)})).unwrap();
    let n = bytes.len() as u64;
    let (mut cache, _) = fx.open(Some(n + n / 2));
    let first = cache
        .commit(&pack_job(&fx, "j1", &faces(), &recipe("fp:1", 1), &bytes))
        .unwrap()
        .entry
        .artifact;
    fx.tick();
    let second = cache
        .commit(&pack_job(&fx, "j2", &faces(), &recipe("fp:1", 2), &bytes))
        .unwrap()
        .entry
        .artifact;
    assert!(cache.get(&first.to_string(), None).unwrap().is_none());
    assert!(!cache.file_of(&first).exists());
    assert!(cache.get(&second.to_string(), None).unwrap().is_some());
    assert_eq!(cache.status().unwrap().by_kind.get(FACES), Some(&1));
}

#[test]
fn pack_kinds_are_adopted_and_strays_at_the_at_levels_left_alone() {
    let fx = Fx::new();
    let bytes = br#"{"faces":[]}"#.to_vec();
    let id = {
        let (mut cache, _) = fx.open(None);
        cache
            .commit(&pack_job(&fx, "j1", &faces(), &recipe("fp:1", 1), &bytes))
            .unwrap()
            .entry
            .artifact
    };
    let root = fx.root();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(root.join(format!("index.db{suffix}")));
    }
    let kind_dir = root.join("@acme").join("vision").join("faces");
    // Inside a kind's directory the rule is unchanged: anything else goes.
    fs::write(kind_dir.join("stray.txt"), b"x").unwrap();
    fs::write(kind_dir.join("0123456789abcdef.meta.json"), b"{}").unwrap();
    // Names that do not parse at the `@` levels are left alone, with what is in them.
    let kept = [
        root.join("@Acme").join("x.json"),
        root.join("@a").join("vision").join("faces").join("x.json"),
        root.join("@acme").join("v").join("faces").join("x.json"),
        // A `<kind>` directory whose name does not decode (#460): uppercase (an interim
        // build's un-encoded `hAnds`, its pair included), a `_` not before a lowercase letter, a
        // character outside the grammar. Names with no lowercase sibling here, so that a
        // case-insensitive disk does not alias them to `faces/`.
        root.join("@acme")
            .join("vision")
            .join("Legs")
            .join("x.json"),
        root.join("@acme")
            .join("vision")
            .join("hAnds")
            .join("x.json"),
        root.join("@acme")
            .join("vision")
            .join("hAnds")
            .join("0123456789abcdef.json"),
        root.join("@acme")
            .join("vision")
            .join("hAnds")
            .join("0123456789abcdef.meta.json"),
        root.join("@acme").join("vision").join("f_").join("x.json"),
        root.join("@acme")
            .join("vision")
            .join("fa-ces")
            .join("x.json"),
        root.join("notakind").join("x.json"),
    ];
    for p in &kept {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"{}").unwrap();
    }
    let loose = [
        root.join("@acme").join("loose.txt"),
        root.join("@acme").join("vision").join("loose.txt"),
    ];
    for p in &loose {
        fs::write(p, b"x").unwrap();
    }
    let (mut cache, adopted) = fx.open(None);
    assert_eq!(adopted.adopted, 1, "{adopted:?}");
    assert_eq!(adopted.deleted, 2, "{adopted:?}");
    for p in kept.iter().chain(&loose) {
        assert!(p.exists(), "{} went", p.display());
    }
    assert_eq!(
        names_in(&kind_dir),
        vec![
            format!("{}.json", id.hex16),
            format!("{}.meta.json", id.hex16)
        ]
    );
    let e = cache.get(&id.to_string(), None).unwrap().unwrap();
    assert_eq!(e.kind, faces());
    assert_eq!(cache.status().unwrap().by_kind.get(FACES), Some(&1));
    // A row whose pack files went is dropped at the next open.
    drop(cache);
    fs::remove_file(kind_dir.join(format!("{}.json", id.hex16))).unwrap();
    let (cache, adopted) = fx.open(None);
    assert_eq!(adopted.dropped, 1, "{adopted:?}");
    assert_eq!(cache.status().unwrap().entries, 0);
}

#[test]
fn two_spellings_of_a_pack_kind_with_one_hex16_are_two_entries() {
    // #460: the recipe hash excludes the kind, so `faces` and `fAces` from one recipe share a
    // hex16; their directories (`faces/`, `f_aces/`) differ on every file system.
    let fx = Fx::new();
    let mixed = ArtifactKind::parse("@acme/vision:fAces").unwrap();
    let r = recipe("fp:1", 1);
    let lower_bytes = br#"{"faces":[{"atMs":1}]}"#.to_vec();
    let mixed_bytes = br#"{"faces":[{"atMs":2}]}"#.to_vec();
    let (lower, upper) = {
        let (mut cache, _) = fx.open(None);
        let a = cache
            .commit(&pack_job(&fx, "j1", &faces(), &r, &lower_bytes))
            .unwrap();
        let b = cache
            .commit(&pack_job(&fx, "j2", &mixed, &r, &mixed_bytes))
            .unwrap();
        assert!(!a.existed && !b.existed);
        (a.entry.artifact, b.entry.artifact)
    };
    assert_eq!(lower.hex16, upper.hex16);
    assert_ne!(lower, upper);
    let plugin_dir = fx.root().join("@acme").join("vision");
    assert_eq!(names_in(&plugin_dir), ["f_aces", "faces"]);
    for (id, dir, bytes) in [
        (&lower, "faces", &lower_bytes),
        (&upper, "f_aces", &mixed_bytes),
    ] {
        let file = plugin_dir.join(dir).join(format!("{}.json", id.hex16));
        assert_eq!(store::artifact_file(&fx.root(), id), file);
        assert_eq!(fs::read(&file).unwrap(), *bytes);
    }
    // Both are adopted after the index goes.
    let root = fx.root();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(root.join(format!("index.db{suffix}")));
    }
    let (mut cache, adopted) = fx.open(None);
    assert_eq!(
        (adopted.adopted, adopted.deleted, adopted.dropped),
        (2, 0, 0),
        "{adopted:?}"
    );
    assert_eq!(
        cache.get(&lower.to_string(), None).unwrap().unwrap().kind,
        faces()
    );
    assert_eq!(
        cache.get(&upper.to_string(), None).unwrap().unwrap().kind,
        mixed
    );
    let by_kind = cache.status().unwrap().by_kind;
    assert_eq!(by_kind.get(FACES), Some(&1));
    assert_eq!(by_kind.get("@acme/vision:fAces"), Some(&1));
    // They evict independently: the unpinned one goes, the pinned one keeps its files.
    assert!(cache.pin(&upper.to_string(), "job:1").unwrap());
    let gc = cache.gc(Some(mixed_bytes.len() as u64)).unwrap();
    assert_eq!(gc.evicted, 1, "{gc:?}");
    assert!(cache.get(&lower.to_string(), None).unwrap().is_none());
    assert!(!cache.file_of(&lower).exists());
    assert_eq!(fs::read(cache.file_of(&upper)).unwrap(), mixed_bytes);
    assert!(cache.unpin(&upper.to_string(), "job:1").unwrap());
    // And the other way round.
    let lower = cache
        .commit(&pack_job(&fx, "j3", &faces(), &r, &lower_bytes))
        .unwrap()
        .entry
        .artifact;
    assert!(cache.pin(&lower.to_string(), "job:2").unwrap());
    let gc = cache.gc(Some(lower_bytes.len() as u64)).unwrap();
    assert_eq!(gc.evicted, 1, "{gc:?}");
    assert!(cache.get(&upper.to_string(), None).unwrap().is_none());
    assert!(!cache.file_of(&upper).exists());
    assert_eq!(fs::read(cache.file_of(&lower)).unwrap(), lower_bytes);
}

#[test]
fn the_napi_kind_argument_parses_any_kind() {
    assert_eq!(
        store::kind_arg("transcript").unwrap(),
        BuiltinArtifactKind::Transcript
    );
    assert_eq!(store::kind_arg(FACES).unwrap(), faces());
    for bad in [
        "@acme/vision",
        "nonsense",
        "@acme/vision:Faces",
        "Transcript",
        "",
    ] {
        let e = store::kind_arg(bad).unwrap_err();
        assert_eq!(e.code, "INVALID_REQUEST", "{bad:?}");
        assert_eq!(e.details["field"], "kind");
    }
    // `analysisArtifactRef` is `recipe.artifact_ref(kind_arg(kind))`.
    let r = recipe("fp:1", 1);
    let pack = r.artifact_ref(store::kind_arg(FACES).unwrap()).to_string();
    let builtin = r.artifact_ref(BuiltinArtifactKind::Transcript).to_string();
    // The recipe hash excludes the kind: one hex16, two kinds.
    assert_eq!(
        pack,
        format!("ar:{FACES}:{}", &builtin["ar:transcript:".len()..])
    );
}

#[test]
fn the_longest_ref_round_trips_through_the_cache() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let kind = format!("@{}/{}:{}", "p".repeat(39), "n".repeat(64), "k".repeat(64));
    let kind = ArtifactKind::parse(&kind).unwrap();
    let a = pack_job(&fx, "j1", &kind, &recipe("fp:1", 1), b"{}");
    let id = cache.commit(&a).unwrap().entry.artifact;
    assert_eq!(id.to_string().len(), 190);
    drop(cache);
    let root = fx.root();
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(root.join(format!("index.db{suffix}")));
    }
    let (mut cache, adopted) = fx.open(None);
    assert_eq!(adopted.adopted, 1, "{adopted:?}");
    assert!(cache.get(&id.to_string(), None).unwrap().is_some());
}

#[test]
fn a_v1_index_with_builtin_rows_opens_unchanged() {
    let fx = Fx::new();
    let ids: Vec<String> = {
        let (mut cache, _) = fx.open(None);
        (0..2)
            .map(|i| {
                cache
                    .commit(&fx.job(&format!("j{i}"), &recipe("fp:1", i), &transcript_bytes(2)))
                    .unwrap()
                    .entry
                    .artifact
                    .to_string()
            })
            .collect()
    };
    let db = fx.root().join("index.db");
    let rows = |db: &std::path::Path| -> (i64, Vec<(String, String)>) {
        let c = rusqlite::Connection::open(db).unwrap();
        let v: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        let mut s = c
            .prepare("SELECT ref, kind FROM entries ORDER BY ref")
            .unwrap();
        let rows = s
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        (v, rows)
    };
    let before = rows(&db);
    assert_eq!(before.0, 1);
    assert!(
        before.1.iter().all(|(_, k)| k == "transcript"),
        "{before:?}"
    );
    let (mut cache, adopted) = fx.open(None);
    assert!(!adopted.index_replaced);
    assert_eq!(
        (adopted.adopted, adopted.deleted, adopted.dropped),
        (0, 0, 0)
    );
    for id in &ids {
        assert!(cache.get(id, None).unwrap().is_some());
    }
    drop(cache);
    assert_eq!(rows(&db), before);
}

/// Plan arch-schema9 Task 14.1 (#302): artifacts made from a `legacy` asset's `fp1` and from a
/// converted asset's `fp2` live side by side and both read (by id and by fingerprint); once no
/// asset names the `fp1` value its artifact is unreferenced (no project cites it) and eviction
/// takes it first, while the cited `fp2` one stays.
#[test]
fn an_unreferenced_fp1_artifact_is_evicted_first() {
    let fx = Fx::new();
    let bytes = transcript_bytes(20);
    let n = bytes.len() as u64;
    let (mut cache, _) = fx.open(None);
    let fp1 = format!("fp1:{}", "1".repeat(64));
    let fp2 = format!("fp2:{}", "2".repeat(64));
    let old = cache
        .commit(&fx.job("j1", &recipe(&fp1, 1), &bytes))
        .unwrap()
        .entry
        .artifact
        .to_string();
    fx.tick();
    let new = cache
        .commit(&fx.job("j2", &recipe(&fp2, 1), &bytes))
        .unwrap()
        .entry
        .artifact
        .to_string();
    assert_ne!(old, new, "the identity string is in the recipe");
    for (fp, id) in [(&fp1, &old), (&fp2, &new)] {
        fx.tick();
        assert!(cache.get(id, None).unwrap().is_some(), "{fp}");
        let kind: ArtifactKind = BuiltinArtifactKind::Transcript.into();
        let found = cache.find(fp, kind, None, None).unwrap().unwrap();
        assert_eq!(&found.artifact.to_string(), id);
    }
    // The converted asset's captions cite the `fp2` artifact; nothing names the `fp1` one.
    assert!(cache.pin(&new, "project:p1").unwrap());
    fx.tick();
    assert!(
        cache.get(&old, None).unwrap().is_some(),
        "a read is no reference"
    );
    let g = cache.gc(Some(n)).unwrap();
    assert_eq!(g.evicted, 1);
    assert!(cache.get(&old, None).unwrap().is_none());
    assert!(cache.get(&new, None).unwrap().is_some());
}
