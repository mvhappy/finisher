//! #224 (owner's decision of 2026-11-26): a cold `media.probe` worker, and a cold `library.probe`
//! one, reads the worst shapes at the 16 Mi-sample limit (two tracks of 16 Mi samples each, in an
//! MP4's tables, in one fragment of a fragmented MP4, in a WebM's blocks; and an MP4's tables
//! written out sample by sample as long as `maxBoxBytes` lets them be) under its own
//! address-space limit, and stays within the host's resident rule for both kinds
//! (`MEDIA_PROBE_MEMORY` in `finisherd`'s `media/memory.ts`, 3.5 GiB); one sample more is
//! `MEDIA_LIMIT` at the limit.
//! Release builds only (`cargo test --release -p fin-workers --test media_probe_cap`): a debug
//! worker takes minutes over these tables.
// Tests build fixtures by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::support;

use std::path::Path;

use fin_jobs::HostMsg;
use fin_library::params::{FileLine, LibraryProbeParams, ProbedCall};
use fin_media::jobs::{MediaProbeParams, media_probe_input};
use fin_probe::fixtures::{
    EXPLICIT_MAX_SAMPLES, write_explicit_tables_mp4, write_fragmented_av_mp4,
    write_sample_table_av_mp4, write_webm_av,
};
use fin_probe::{Probe, WORKER_MAX_SAMPLES};
use serde_json::json;
use support::{
    Job, Run, binding, bound_file, expect_of, identity_of, no_calls, rel, spawn, spawn_with,
    write_inputs,
};

type Writer = fn(&Path, u32);

const SHAPES: [(&str, Writer); 3] = [
    ("table.mp4", write_sample_table_av_mp4),
    ("frag.mp4", write_fragmented_av_mp4),
    ("blocks.webm", write_webm_av),
];

/// [`SHAPES`] at the limit, and the explicit tables at their own most, with the frames each has.
fn at_the_cap(dir: &Path) -> Vec<(&'static str, std::path::PathBuf, u32)> {
    let mut out = Vec::new();
    for (name, write) in SHAPES {
        let path = dir.join(name);
        write(&path, WORKER_MAX_SAMPLES);
        out.push((name, path, WORKER_MAX_SAMPLES));
    }
    let path = dir.join("explicit.mp4");
    write_explicit_tables_mp4(&path, EXPLICIT_MAX_SAMPLES);
    out.push(("explicit.mp4", path, EXPLICIT_MAX_SAMPLES));
    out
}

/// The host's resident rule for `media.probe` and `library.probe`
/// (`MEDIA_PROBE_MEMORY.fixedMiB`).
const RESIDENT_RULE: u64 = 3584 << 20;

/// Prints `peaks` and holds the resident one to [`RESIDENT_RULE`]. The address space is the
/// worker's own limit (`media_probe.rs` `ADDRESS_SPACE`): an allocation past it would have
/// failed the probe.
fn within_the_rule(name: &str, peaks: Option<(u64, u64)>) {
    if let Some((resident, mapped)) = peaks {
        eprintln!(
            "{name}: resident peak {} MiB, address space peak {} MiB",
            resident >> 20,
            mapped >> 20
        );
        assert!(resident <= RESIDENT_RULE, "{name}: {} MiB", resident >> 20);
    }
}

/// What the worker answered for `path`, and its resident and address-space peaks (Linux).
fn probe_in_worker(path: &Path) -> (Run, Option<(u64, u64)>) {
    let job = Job::new();
    write_inputs(
        &job,
        None,
        &binding([(media_probe_input(), bound_file(path))]),
    );
    let p = MediaProbeParams {
        fingerprint: fin_probe::fingerprint(path).unwrap(),
        source: "0".repeat(64),
        file: None,
        hash: false,
    };
    let mut w = spawn_with(&["media"], &[]);
    let peaks = watch(w.pid());
    w.hello();
    w.send(&HostMsg::Start(job.start(
        "media.probe",
        serde_json::to_value(&p).unwrap(),
        &[],
    )));
    let run = w.drive(no_calls);
    drop(w);
    (run, peaks.join().unwrap())
}

/// `VmHWM` and `VmPeak` of process `pid` as last read before it exited (both only grow).
#[cfg(target_os = "linux")]
fn watch(pid: u32) -> std::thread::JoinHandle<Option<(u64, u64)>> {
    let field = |status: &str, name: &str| -> Option<u64> {
        let line = status.lines().find(|l| l.starts_with(name))?;
        let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kib << 10)
    };
    std::thread::spawn(move || {
        let mut last = None;
        while let Ok(s) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
            match (field(&s, "VmHWM:"), field(&s, "VmPeak:")) {
                (Some(hwm), Some(peak)) => last = Some((hwm, peak)),
                // A zombie has no memory lines left.
                _ => break,
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        last
    })
}

#[cfg(not(target_os = "linux"))]
fn watch(_pid: u32) -> std::thread::JoinHandle<Option<(u64, u64)>> {
    std::thread::spawn(|| None)
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "16 Mi samples a track: minutes in debug, run with --release"
)]
fn two_tracks_at_the_worker_limit_probe_within_the_workers_memory() {
    let dir = tempfile::tempdir().unwrap();
    for (name, path, frames) in at_the_cap(dir.path()) {
        let (run, peaks) = probe_in_worker(&path);
        let probed: Probe = serde_json::from_value(run.result().clone()).unwrap();
        let media = probed.media.unwrap();
        assert_eq!(media.video.unwrap().frames, u64::from(frames), "{name}");
        assert!(media.audio.is_some(), "{name}");
        within_the_rule(name, peaks);
        std::fs::remove_file(&path).unwrap();
    }
}

/// A library scan's probe reads the same files in one cold job, under the same limits.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "16 Mi samples a track: minutes in debug, run with --release"
)]
fn a_library_probe_reads_them_within_the_same_limits() {
    let root = tempfile::tempdir().unwrap();
    let files = at_the_cap(root.path());
    let lines: Vec<serde_json::Value> = files
        .iter()
        .enumerate()
        .map(|(i, (name, path, _))| {
            let line = FileLine {
                id: i as i64 + 1,
                rel: rel(&[name]),
                expect: expect_of(path),
            };
            serde_json::to_value(line).unwrap()
        })
        .collect();
    let job = Job::new();
    job.write_in("in/files.ndjson", &lines);
    let p = LibraryProbeParams {
        library: "lib1".into(),
        root: root.path().to_str().unwrap().into(),
        hydrate: false,
        read_bps: None,
        volume: identity_of(root.path()),
        extensions: None,
        files: "in/files.ndjson".into(),
        items: (1..=files.len()).map(|i| i.to_string()).collect(),
    };
    let mut w = spawn("library");
    let peaks = watch(w.pid());
    w.hello();
    w.send(&HostMsg::Start(job.start(
        "library.probe",
        serde_json::to_value(&p).unwrap(),
        &["in/files.ndjson"],
    )));
    let run = w.drive(|_, _| Ok(json!({})));
    drop(w);
    let results: Vec<_> = run
        .calls("library.probed")
        .into_iter()
        .flat_map(|c| {
            serde_json::from_value::<ProbedCall>(c.clone())
                .unwrap()
                .results
        })
        .collect();
    assert_eq!(results.len(), files.len());
    for (r, (name, _, frames)) in results.iter().zip(&files) {
        assert_eq!(r.state, "present", "{name}: {r:?}");
        let media = r.probe.as_ref().unwrap().media.as_ref().unwrap();
        assert_eq!(
            media.video.as_ref().unwrap().frames,
            u64::from(*frames),
            "{name}"
        );
    }
    within_the_rule("library.probe", peaks.join().unwrap());
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "16 Mi samples a track: minutes in debug, run with --release"
)]
fn one_sample_past_the_worker_limit_is_media_limit_for_every_shape() {
    let dir = tempfile::tempdir().unwrap();
    for (name, write) in SHAPES {
        let path = dir.path().join(name);
        write(&path, WORKER_MAX_SAMPLES + 1);
        let (run, _) = probe_in_worker(&path);
        let e = run.error();
        assert_eq!(e.code, "MEDIA_LIMIT", "{name}: {e:?}");
        assert_eq!(e.details["limit"], "maxSamples", "{name}: {e:?}");
        assert_eq!(e.details["max"], WORKER_MAX_SAMPLES, "{name}: {e:?}");
        std::fs::remove_file(&path).unwrap();
    }
}
