//! `media.probe` v1 (readiness audit MEDIAIO-2 part 2) in a real `fin-workers media` process: a
//! cold worker probes the job's one input (`asset:probe`, or a library file through its
//! binding) at the worker's sample limit and answers the `Probe` the in-process probe gives, its
//! fingerprint included; a file over the in-process limit is read here; one over the worker's
//! limit is `MEDIA_LIMIT`; a fingerprint other than the params' is `FILE_CHANGED`; a warm worker
//! refuses the kind. Its sibling `media.exportCheck` (#778) checks an export over the in-process
//! limit against its report at the container's default limit.
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod support;

use std::path::Path;

use fin_jobs::HostMsg;
use fin_media::jobs::{ExportCheckParams, MediaProbeParams, ProxyLibraryFile, media_probe_input};
use fin_probe::fixtures::{write_export_mp4, write_fragmented_mp4, write_sample_table_mp4};
use fin_probe::{
    CONTENT_HASH_MAX_BYTES, IN_PROCESS_MAX_SAMPLES, Probe, WORKER_MAX_SAMPLES, in_process_limit,
};
use support::{
    Job, Run, bind_library, binding, bound_file, expect_of, no_calls, rel, spawn_with, write_inputs,
};

fn run(args: &[&str], job: &Job, p: &MediaProbeParams) -> Run {
    run_kind(args, job, "media.probe", serde_json::to_value(p).unwrap())
}

fn run_kind(args: &[&str], job: &Job, kind: &str, params: serde_json::Value) -> Run {
    let mut w = spawn_with(args, &[]);
    w.hello();
    let start = job.start(kind, params, &[]);
    w.send(&HostMsg::Start(start));
    w.drive(no_calls)
}

/// A job whose `asset:probe` input is bound to `path`.
fn job_for(path: &Path) -> Job {
    let job = Job::new();
    write_inputs(
        &job,
        None,
        &binding([(media_probe_input(), bound_file(path))]),
    );
    job
}

fn params(fingerprint: &str) -> MediaProbeParams {
    MediaProbeParams {
        fingerprint: fingerprint.into(),
        source: "0".repeat(64),
        file: None,
        hash: true,
    }
}

fn probed(run: &Run) -> Probe {
    serde_json::from_value(run.result().clone()).unwrap()
}

/// `asset.probe`'s in-process probe of `path` (its content hash included).
fn in_process(path: &Path) -> Result<Probe, fin_core::CoreError> {
    fin_probe::probe_svg(None, path, None, Some(CONTENT_HASH_MAX_BYTES))
}

#[test]
fn just_under_the_limit_the_worker_answers_the_in_process_probe() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("under.mp4");
    write_sample_table_mp4(&path, IN_PROCESS_MAX_SAMPLES);
    let here = in_process(&path).unwrap();
    let there = probed(&run(
        &["media"],
        &job_for(&path),
        &params(&here.fingerprint),
    ));
    assert_eq!(there, here);
}

#[test]
fn over_the_limit_the_worker_reads_what_the_process_handed_off() {
    let dir = tempfile::tempdir().unwrap();
    for (name, write) in [
        ("table.mp4", write_sample_table_mp4 as fn(&Path, u32)),
        ("frag.mp4", write_fragmented_mp4),
    ] {
        let path = dir.path().join(name);
        write(&path, IN_PROCESS_MAX_SAMPLES + 1);
        let refused = in_process(&path).unwrap_err();
        assert!(in_process_limit(&refused), "{name}: {refused:?}");
        let fp = refused.details["fingerprint"].as_str().unwrap();
        let there = probed(&run(&["media"], &job_for(&path), &params(fp)));
        assert_eq!(there.fingerprint, fp, "{name}");
        assert!(there.content_hash.is_some(), "{name}");
        let video = there.media.unwrap().video.unwrap();
        assert_eq!(
            video.frames,
            u64::from(IN_PROCESS_MAX_SAMPLES) + 1,
            "{name}"
        );
    }
}

#[test]
fn a_library_file_is_read_through_its_binding() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("clips").join("big.mp4");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    write_sample_table_mp4(&path, IN_PROCESS_MAX_SAMPLES + 1);
    let fp = fin_probe::fingerprint(&path).unwrap();
    let job = Job::new();
    let host = ProxyLibraryFile {
        library: "lib1".into(),
        input: fin_media::jobs::InputName::library("lib1").unwrap(),
        root: None,
        rel: serde_json::to_value(rel(&["clips", "big.mp4"])).unwrap(),
        expect: Some(serde_json::to_value(expect_of(&path)).unwrap()),
        hydrate: false,
    };
    let file = bind_library(&job, &host, root.path());
    let p = MediaProbeParams {
        file: Some(file),
        ..params(&fp)
    };
    assert_eq!(probed(&run(&["media"], &job, &p)).fingerprint, fp);
}

#[test]
fn past_the_worker_limit_it_is_media_limit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge.mp4");
    write_sample_table_mp4(&path, WORKER_MAX_SAMPLES + 1);
    let fp = fin_probe::fingerprint(&path).unwrap();
    let r = run(&["media"], &job_for(&path), &params(&fp));
    let e = r.error();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["max"], WORKER_MAX_SAMPLES);
}

#[test]
fn another_fingerprint_is_file_changed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("small.mp4");
    write_sample_table_mp4(&path, 100);
    let r = run(&["media"], &job_for(&path), &params("fp2:0000"));
    assert_eq!(r.error().code, "FILE_CHANGED", "{:?}", r.error());
}

#[test]
fn a_warm_worker_refuses_the_probe() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("small.mp4");
    write_sample_table_mp4(&path, 100);
    let fp = fin_probe::fingerprint(&path).unwrap();
    let r = run(&["media", "--warm"], &job_for(&path), &params(&fp));
    assert_eq!(r.error().code, "JOB_KIND_UNKNOWN", "{:?}", r.error());
}

// ---- media.exportCheck (#778) ----------------------------------------------------------------

fn check(args: &[&str], path: &Path, p: &ExportCheckParams) -> Run {
    run_kind(
        args,
        &job_for(path),
        "media.exportCheck",
        serde_json::to_value(p).unwrap(),
    )
}

/// An export over the in-process limit, which `finisherd` hands off, passes the worker's check
/// (it read up to the container's default limit before #778); a report that differs is the
/// check's `PLAN_MISMATCH`.
#[test]
fn an_export_over_the_in_process_limit_is_checked_by_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.mp4");
    let report = write_export_mp4(&path, IN_PROCESS_MAX_SAMPLES + 1);
    let fp = fin_probe::fingerprint(&path).unwrap();
    let p = ExportCheckParams {
        fingerprint: fp.clone(),
        expect: (&report).into(),
    };
    let r = check(&["media"], &path, &p);
    assert_eq!(r.result(), &serde_json::Value::Null);
    let mut other = p.clone();
    other.expect.frames -= 1;
    let r = check(&["media"], &path, &other);
    let e = r.error();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["what"], "frames", "{e:?}");
}

/// Past the container's default limit the worker refuses the export as the host did before #778,
/// unexpanded; another fingerprint is `FILE_CHANGED`; a warm worker refuses the kind.
#[test]
fn the_worker_refuses_what_its_check_refused_before() {
    let dir = tempfile::tempdir().unwrap();
    let small = dir.path().join("small.mp4");
    let report = write_export_mp4(&small, 30);
    let huge = dir.path().join("huge.mp4");
    write_sample_table_mp4(&huge, fin_probe::CONTAINER_MAX_SAMPLES + 1);
    let p = |path: &Path| ExportCheckParams {
        fingerprint: fin_probe::fingerprint(path).unwrap(),
        expect: fin_media::jobs::ExportExpect {
            bytes: std::fs::metadata(path).unwrap().len(),
            ..(&report).into()
        },
    };
    let r = check(&["media"], &huge, &p(&huge));
    let e = r.error();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["what"], "container", "{e:?}");
    assert_eq!(e.details["actual"], "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["max"], fin_probe::CONTAINER_MAX_SAMPLES, "{e:?}");
    let changed = ExportCheckParams {
        fingerprint: "fp2:0000".into(),
        ..p(&small)
    };
    let r = check(&["media"], &small, &changed);
    assert_eq!(r.error().code, "FILE_CHANGED", "{:?}", r.error());
    let warm = check(&["media", "--warm"], &small, &p(&small));
    assert_eq!(warm.error().code, "JOB_KIND_UNKNOWN", "{:?}", warm.error());
}
