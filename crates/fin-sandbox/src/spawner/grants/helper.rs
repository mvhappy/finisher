//! The `worker` input of a helper's request (plan 7C Task 19, decision A; sp5 §6.4):
//! `apps/finisherd/src/jobs/helpers.ts` spawns a helper with `cwd` `<job>/helpers/<id>`, its
//! own `tmp/` (read-write, `TMPDIR`) and its own files at their modes, never the job directory.

use std::path::{Component, Path};

use fin_jobhost::spawner::{PathGrant, Program, Role, SpawnRequest};
use fin_jobs::{FileMode, HelperKind};

use super::{WARM_DIR_PREFIX, covered, is_plain_part, refuse, tmp};
use crate::inputs::{WorkerInput, WorkerScope};
use crate::policy::under;

/// The directory of a job that holds its helpers' directories (`helpers/<id>/`).
pub const HELPERS_DIR: &str = "helpers";

fn plain(c: Component<'_>) -> bool {
    matches!(c, Component::Normal(n) if n.to_str().is_some_and(is_plain_part))
}

/// Whether `job_dir` is a cold job's (`<jobs>/<jobId>`, not a warm worker's directory) or a
/// warm worker's visiting job (`<jobs>/warm-…/jobs/<jobId>`), plain names only. The profile
/// checks a helper's input against the same layouts.
pub(crate) fn is_job_dir(job_dir: &Path, jobs: &Path) -> bool {
    let Ok(rest) = job_dir.strip_prefix(jobs) else {
        return false;
    };
    let parts: Vec<Component<'_>> = rest.components().collect();
    if !parts.iter().all(|c| plain(*c)) {
        return false;
    }
    let name = |c: &Component<'_>| c.as_os_str().to_str().unwrap_or("").to_owned();
    match parts.as_slice() {
        [job] => !name(job).starts_with(WARM_DIR_PREFIX),
        [warm, jobs_dir, _] => name(warm).starts_with(WARM_DIR_PREFIX) && name(jobs_dir) == "jobs",
        _ => false,
    }
}

/// How a helper's grant of one of its job's files is mapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobFile {
    Read,
    Write,
}

/// A helper's grant `g` of a file of its job at `job_dir`, by the worker's rule (read under
/// `in/`, write and read-write under `out/`), never `in/`, `out/` or anything under
/// `helpers/`; and one exception, [`HelperKind::worker_ring`]: a codec helper reads its own
/// request ring in `out/`, which the worker alone writes, so it is granted read and nothing
/// more (one writer per ring; the helper's reply ring is its own to write).
pub(crate) fn job_file(
    job_dir: &Path,
    kind: HelperKind,
    id: &str,
    g: &PathGrant,
) -> Result<JobFile, String> {
    let inside = g
        .path
        .strip_prefix(job_dir)
        .is_ok_and(|rest| rest.components().count() > 0 && rest.components().all(plain));
    if !inside {
        return Err(refuse(g, "not a file of the helper's job"));
    }
    if g.path.starts_with(job_dir.join(HELPERS_DIR)) {
        return Err(refuse(g, "under helpers/ (another helper's directory)"));
    }
    if g.path == job_dir.join("in") || g.path == job_dir.join("out") {
        return Err(refuse(g, "in/ or out/ wholesale (a helper gets its files)"));
    }
    let ring = kind
        .worker_ring(id)
        .map(|n| n.split('/').fold(job_dir.to_path_buf(), |p, s| p.join(s)));
    if ring.as_ref() == Some(&g.path) {
        return match g.mode {
            FileMode::Read => Ok(JobFile::Read),
            _ => Err(refuse(
                g,
                "the worker's request ring is read-only to its helper (one writer)",
            )),
        };
    }
    if !covered(job_dir, g) {
        return Err(refuse(
            g,
            "a helper reads under in/ and writes under out/ only",
        ));
    }
    Ok(match g.mode {
        FileMode::Read => JobFile::Read,
        FileMode::Write | FileMode::ReadWrite => JobFile::Write,
    })
}

/// The job directory of a helper whose directory (its `cwd`) is `helper_dir`:
/// `<jobDir>/helpers/<id>` of a cold or a warm worker's job in server data.
pub(crate) fn helper_job_dir(
    helper_dir: &Path,
    id: &str,
    server_data: &Path,
) -> Result<std::path::PathBuf, String> {
    let jobs = under(server_data, "jobs");
    helper_dir
        .parent()
        .filter(|h| h.file_name().is_some_and(|n| n == HELPERS_DIR))
        .and_then(Path::parent)
        .filter(|j| is_job_dir(j, &jobs))
        .filter(|_| helper_dir.file_name().is_some_and(|n| n == id))
        .filter(|_| is_plain_part(id))
        .ok_or_else(|| {
            format!(
                "the helper's directory {} is not <job>/{HELPERS_DIR}/{id} of a job in {}",
                helper_dir.display(),
                jobs.display()
            )
        })
        .map(Path::to_owned)
}

/// The helper's input: `helperDir` = `cwd` = `<jobDir>/helpers/<id>` (its `id`), `tmp` its
/// `tmp/`, and each other grant a file of the job by [`job_file`]. No caches, sources or
/// devices. Only a bundled program takes the profile.
pub fn helper_input(req: &SpawnRequest, server_data: &Path) -> Result<WorkerInput, String> {
    let Role::Helper { id, kind } = &req.role else {
        return Err("not a helper's request".into());
    };
    if !matches!(req.program, Program::Bundled(_)) {
        return Err("a helper under the worker profile must be a bundled program".into());
    }
    let helper_dir = &req.cwd;
    let job_dir = helper_job_dir(helper_dir, id, server_data)?;
    let tmp = tmp(req)?;
    if tmp != helper_dir.join("tmp") {
        return Err(format!(
            "TMPDIR {} is not the helper's own {}",
            tmp.display(),
            helper_dir.join("tmp").display()
        ));
    }
    let (mut read, mut write) = (Vec::new(), Vec::new());
    for g in &req.grants {
        if g.path == tmp {
            continue;
        }
        match job_file(&job_dir, *kind, id, g)? {
            JobFile::Read => read.push(g.path.clone()),
            JobFile::Write => write.push(g.path.clone()),
        }
    }
    Ok(WorkerInput {
        tmp,
        caches: vec![],
        devices: vec![],
        server_data: server_data.to_owned(),
        scope: WorkerScope::Helper {
            job_dir,
            helper_dir: helper_dir.clone(),
            read,
            write,
        },
    })
}

/// Unix paths (the profile refuses them as relative on Windows).
#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use fin_jobhost::spawner::{PathGrant, Profile, Qos};
    use fin_jobs::HelperKind;

    use super::super::worker_input;
    use super::*;

    const SD: &str = "/srv/fin";

    fn g(p: &str, mode: FileMode) -> PathGrant {
        PathGrant {
            path: p.into(),
            mode,
        }
    }

    /// A helper `id` of the job at `job`, as `helpers.ts` asks for it: its `tmp/` and `files`.
    fn req(job: &str, id: &str, files: Vec<PathGrant>) -> SpawnRequest {
        let dir = format!("{job}/helpers/{id}");
        let tmp = format!("{dir}/tmp");
        let mut grants = vec![g(&tmp, FileMode::ReadWrite)];
        grants.extend(files);
        SpawnRequest {
            role: Role::Helper {
                kind: HelperKind::Codec,
                id: id.into(),
            },
            profile: Profile::Worker,
            family: "media".into(),
            program: Program::Bundled("fin-workers".into()),
            args: vec!["--helper".into(), "test:ok".into()],
            env: vec![(OsString::from("TMPDIR"), OsString::from(tmp))],
            cwd: dir.into(),
            grants,
            qos: Qos::Normal,
            label: "t".into(),
            limits: Default::default(),
        }
    }

    fn files(job: &str) -> Vec<PathGrant> {
        vec![
            g(&format!("{job}/in/a.bin"), FileMode::Read),
            g(&format!("{job}/out/b.bin"), FileMode::Write),
            g(&format!("{job}/out/c/d.bin"), FileMode::ReadWrite),
        ]
    }

    #[test]
    fn a_helper_of_a_cold_or_a_warm_job_maps_onto_its_files() {
        let sd = Path::new(SD);
        for job in ["/srv/fin/jobs/j1", "/srv/fin/jobs/warm-ab12-1/jobs/j1"] {
            let i = worker_input(&req(job, "h1", files(job)), sd).unwrap();
            assert_eq!(i.tmp, PathBuf::from(format!("{job}/helpers/h1/tmp")));
            // The media family's GPU rows are not a helper's.
            assert!(i.caches.is_empty() && i.devices.is_empty(), "{job}");
            assert_eq!(
                i.scope,
                WorkerScope::Helper {
                    job_dir: job.into(),
                    helper_dir: format!("{job}/helpers/h1").into(),
                    read: vec![format!("{job}/in/a.bin").into()],
                    write: vec![
                        format!("{job}/out/b.bin").into(),
                        format!("{job}/out/c/d.bin").into()
                    ],
                },
                "{job}"
            );
            // The profile (Landlock's: macOS refuses a helper, `profile/worker.rs`, #632): its tmp
            // and write files written, its read files read, nothing else of the job; server data
            // denied; one process.
            let p = crate::profile::for_os::worker(crate::policy::Os::Linux, &i).unwrap();
            assert_eq!(
                p.write,
                [
                    PathBuf::from(format!("{job}/helpers/h1/tmp")),
                    format!("{job}/out/b.bin").into(),
                    format!("{job}/out/c/d.bin").into(),
                ]
            );
            assert_eq!(p.read_roots(), [PathBuf::from(format!("{job}/in/a.bin"))]);
            assert_eq!(p.deny_read, [PathBuf::from(SD)]);
            assert_eq!(p.limits.processes, Some(1));
            // No files at all: its tmp only.
            let bare = worker_input(&req(job, "h1", vec![]), sd).unwrap();
            assert!(crate::profile::for_os::worker(crate::policy::Os::Linux, &bare).is_ok());
        }
    }

    #[test]
    fn a_codec_helper_reads_its_own_request_ring_and_writes_none() {
        let sd = Path::new(SD);
        let job = "/srv/fin/jobs/j1";
        let requests = format!("{job}/out/codec-h1.requests");
        let replies = format!("{job}/out/codec-h1.replies");
        let rings = vec![
            g(&requests, FileMode::Read),
            g(&replies, FileMode::ReadWrite),
            g(&format!("{job}/in/source.mp4"), FileMode::Read),
        ];
        let i = worker_input(&req(job, "h1", rings), sd).unwrap();
        let WorkerScope::Helper { read, write, .. } = &i.scope else {
            panic!("{:?}", i.scope)
        };
        assert_eq!(
            read,
            &[
                PathBuf::from(&requests),
                format!("{job}/in/source.mp4").into()
            ]
        );
        assert_eq!(write, &[PathBuf::from(&replies)]);
        let p = crate::profile::for_os::worker(crate::policy::Os::Linux, &i).unwrap();
        assert!(!p.write.contains(&PathBuf::from(&requests)));
        assert!(p.read_roots().contains(&PathBuf::from(&requests)));
        for (bad, why) in [
            (
                g(&requests, FileMode::ReadWrite),
                "its request ring written",
            ),
            (g(&requests, FileMode::Write), "its request ring written"),
            (
                g(&format!("{job}/out/codec-h2.requests"), FileMode::Read),
                "another helper's request ring",
            ),
            (
                g(&format!("{job}/out/codec-h1.replies"), FileMode::Read),
                "a read of any other out/ file",
            ),
        ] {
            let e = worker_input(&req(job, "h1", vec![bad]), sd).unwrap_err();
            assert!(e.contains("grant"), "{why}: {e}");
        }
        // A plugin helper has no request ring to read.
        let mut r = req(job, "h1", vec![g(&requests, FileMode::Read)]);
        r.role = Role::Helper {
            kind: HelperKind::Plugin,
            id: "h1".into(),
        };
        assert!(worker_input(&r, sd).unwrap_err().contains("in/"));
    }

    #[test]
    fn a_plugin_codec_helper_maps_its_rings_one_by_one_on_linux() {
        use crate::policy::Os;
        let sd = Path::new(SD);
        let home = Path::new("/home/u");
        let job = "/srv/fin/jobs/j1";
        let requests = format!("{job}/out/codec-h1.requests");
        let replies = format!("{job}/out/codec-h1.replies");
        let source = format!("{job}/in/source.mp4");
        let plugin_req = |files: Vec<PathGrant>| {
            let mut r = req(job, "h1", files);
            r.profile = Profile::Plugin;
            r.program = Program::Path("/srv/fin/plugins/store/acme.codec@1/codec".into());
            r.grants
                .push(g("/srv/fin/plugins/store/acme.codec@1", FileMode::Read));
            r
        };
        let rings = vec![
            g(&requests, FileMode::Read),
            g(&replies, FileMode::ReadWrite),
            g(&source, FileMode::Read),
        ];
        let i = super::super::plugin_input(&plugin_req(rings), sd, home, &[]).unwrap();
        assert_eq!(
            i.job_read,
            [PathBuf::from(&requests), PathBuf::from(&source)]
        );
        assert_eq!(i.job_write, [PathBuf::from(&replies)]);
        let p = crate::profile::for_os::plugin(Os::Linux, &i).unwrap();
        assert!(p.write.contains(&PathBuf::from(&replies)));
        assert!(!p.write.contains(&PathBuf::from(&requests)));
        assert!(p.read_roots().contains(&PathBuf::from(&requests)));
        assert!(
            !p.read_roots()
                .contains(&PathBuf::from(&format!("{job}/out")))
        );
        // Seatbelt and Windows map no helper's file.
        for os in [Os::Macos, Os::Windows] {
            let e = crate::profile::for_os::plugin(os, &i).unwrap_err();
            assert!(e.to_string().contains("Linux only"), "{os:?}: {e}");
        }
        // The worker's ring written, another job's file, out/ wholesale: refused.
        for bad in [
            g(&requests, FileMode::ReadWrite),
            g("/srv/fin/jobs/j2/in/a.bin", FileMode::Read),
            g(&format!("{job}/out"), FileMode::ReadWrite),
            g(&format!("{job}/helpers/h2/tmp/x"), FileMode::ReadWrite),
        ] {
            let r = plugin_req(vec![bad.clone()]);
            assert!(
                super::super::plugin_input(&r, sd, home, &[]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_helper_request_outside_its_own_files_is_refused() {
        let sd = Path::new(SD);
        let job = "/srv/fin/jobs/j1";
        for (bad, why) in [
            (
                g("/srv/fin/jobs/j1/helpers/h2/tmp", FileMode::ReadWrite),
                "another helper's tmp",
            ),
            (
                g("/srv/fin/jobs/j1/helpers/h2", FileMode::Read),
                "another helper's directory",
            ),
            (
                g("/srv/fin/jobs/j1/helpers", FileMode::Read),
                "helpers/ itself",
            ),
            (
                g("/srv/fin/jobs/j1/helpers/h1", FileMode::ReadWrite),
                "its own directory",
            ),
            (
                g("/srv/fin/jobs/j1", FileMode::Read),
                "the job directory itself",
            ),
            (g("/srv/fin/jobs/j1/in", FileMode::Read), "in/ itself"),
            (g("/srv/fin/jobs/j1/out", FileMode::Write), "out/ itself"),
            (
                g("/srv/fin/jobs/j1/out", FileMode::ReadWrite),
                "out/ itself",
            ),
            (
                g("/srv/fin/jobs/j1/in/a.bin", FileMode::Write),
                "a write outside out/",
            ),
            (
                g("/srv/fin/jobs/j1/x.bin", FileMode::ReadWrite),
                "a write at the job root",
            ),
            (
                g("/srv/fin/jobs/j1/out/b.bin", FileMode::Read),
                "a read outside in/",
            ),
            (
                g("/srv/fin/jobs/j1/x.bin", FileMode::Read),
                "a read at the job root",
            ),
            (
                g("/srv/fin/jobs/j1/tmp/x", FileMode::ReadWrite),
                "the job's own tmp/",
            ),
            (
                g("/srv/fin/jobs/j2/in/a.bin", FileMode::Read),
                "another job",
            ),
            (
                g("/srv/fin/jobs/j1/in/../../j2/in/a", FileMode::Read),
                "a `..` way out",
            ),
            (g("/srv/fin/fonts", FileMode::Read), "a cache"),
            (g("/home/u/p/sources/a.mp4", FileMode::Read), "a source"),
            (g("/dev/dri/renderD128", FileMode::ReadWrite), "a device"),
        ] {
            let mut gs = files(job);
            gs.push(bad);
            let e = worker_input(&req(job, "h1", gs), sd).unwrap_err();
            assert!(e.contains("grant"), "{why}: {e}");
        }
        // Not `<job>/helpers/<id>`: the job directory, another layout, another id, the jobs
        // root, a warm worker's own directory, outside server data, a `..` component.
        for (cwd, id) in [
            ("/srv/fin/jobs/j1", "j1"),
            ("/srv/fin/jobs/j1/helpers/h2", "h1"),
            ("/srv/fin/jobs/j1/other/h1", "h1"),
            ("/srv/fin/jobs/helpers/h1", "h1"),
            ("/srv/fin/jobs/warm-ab12-1/helpers/h1", "h1"),
            ("/srv/fin/jobs/warm-ab12-1/x/j1/helpers/h1", "h1"),
            ("/srv/fin/jobs/a/b/helpers/h1", "h1"),
            ("/srv/fin/elsewhere/j1/helpers/h1", "h1"),
            ("/srv/fin/jobs/j1/../j2/helpers/h1", "h1"),
            ("/srv/fin/jobs/j1/helpers/..", ".."),
        ] {
            let mut r = req(job, id, vec![]);
            r.cwd = cwd.into();
            let tmp = format!("{cwd}/tmp");
            r.env = vec![(OsString::from("TMPDIR"), OsString::from(&tmp))];
            r.grants = vec![g(&tmp, FileMode::ReadWrite)];
            let e = worker_input(&r, sd).unwrap_err();
            assert!(e.contains("helper's directory"), "{cwd}: {e}");
        }
        // A TMPDIR other than its own `tmp/`, even when granted read-write.
        let mut r = req(job, "h1", files(job));
        let other = "/srv/fin/jobs/j1/helpers/h1/scratch";
        r.env = vec![(OsString::from("TMPDIR"), OsString::from(other))];
        r.grants.push(g(other, FileMode::ReadWrite));
        assert!(worker_input(&r, sd).unwrap_err().contains("TMPDIR"));
        // A helper that is not a bundled program does not take the worker profile.
        let mut r = req(job, "h1", files(job));
        r.program = Program::Path("/opt/helper".into());
        assert!(worker_input(&r, sd).unwrap_err().contains("bundled"));
    }
}
