//! The `worker` profile (spec §8.10, sp6 §3.5; plan 7C Decisions 8 and 19).
//!
//! Cold: the manifest's sources, the caches and the job's `in/` read-only; the job's `out/` and
//! a private temp writable. Warm: the `jobs/` of the worker's own directory (each job it serves
//! visits it), never the directory itself (its `tmp/` and `jobs/` could otherwise be replaced by
//! links `finisherd` then follows) nor the jobs root, and one project's sources and library
//! roots. Helper (plan 7C Task 19): its own `tmp/` and its own files, one rule per file, nothing
//! else of the job; not mapped on macOS (Seatbelt's subpath is wider than a file). No network,
//! one process (creation denied by the OS layers), no pathname socket. GPU rows come from
//! sub-project 6.

use std::path::PathBuf;

#[cfg(feature = "test-hooks")]
use super::not_over;
use super::{exactly, finish, inside, not_under, path, paths};
use crate::error::PolicyError;
use crate::inputs::{WorkerInput, WorkerScope};
use crate::policy::{Limits, Net, Os, Profile, ReadPolicy, SandboxPolicy, under};
use crate::spawner::grants::{HELPERS_DIR, is_job_dir};

/// The test hook that adds one directory to a cold or warm worker's writes (`test-hooks`
/// builds only; Linux, the Landlock layer: Windows' AppContainer plan and ACL grants ignore it):
/// `FIN_TEST_SANDBOX_WORKER_WRITE=<absolute dir>`, neither inside server data nor holding it (so
/// never `/`). A missing directory is skipped by Landlock, so the caller makes it first. The e2e
/// `library` scenario points it at the directory of the test overlay's open log
/// (`fin_library::overlay`), which lies outside the library root, where a confined probe can
/// write nothing (#850). The sandbox spawner passes it on to the worker, which builds the same
/// policy for itself ([`crate::self_apply`]).
pub const TEST_WORKER_WRITE_ENV: &str = "FIN_TEST_SANDBOX_WORKER_WRITE";

pub fn worker(i: &WorkerInput) -> Result<SandboxPolicy, PolicyError> {
    let p = worker_on(Os::current(), i)?;
    #[cfg(feature = "test-hooks")]
    let p = with_test_write(
        p,
        i,
        std::env::var_os(TEST_WORKER_WRITE_ENV).map(PathBuf::from),
    )?;
    Ok(p)
}

/// [`TEST_WORKER_WRITE_ENV`]'s directory added to `p` (a helper gets none: its grants are its
/// own files).
#[cfg(feature = "test-hooks")]
fn with_test_write(
    mut p: SandboxPolicy,
    i: &WorkerInput,
    dir: Option<PathBuf>,
) -> Result<SandboxPolicy, PolicyError> {
    let Some(dir) = dir else {
        return Ok(p);
    };
    if matches!(i.scope, WorkerScope::Helper { .. }) {
        return Ok(p);
    }
    path(TEST_WORKER_WRITE_ENV, &dir)?;
    let data = std::slice::from_ref(&i.server_data);
    not_under(TEST_WORKER_WRITE_ENV, [&dir], data)?;
    not_over(TEST_WORKER_WRITE_ENV, [&dir], data)?;
    p.write.push(dir);
    finish(p)
}

pub fn worker_on(os: Os, i: &WorkerInput) -> Result<SandboxPolicy, PolicyError> {
    path("tmp", &i.tmp)?;
    path("serverData", &i.server_data)?;
    paths("caches", &i.caches)?;
    paths("devices", i.devices.iter().map(|d| &d.path))?;
    let jobs = under(&i.server_data, "jobs");
    let deny = vec![i.server_data.clone()];

    let mut read: Vec<PathBuf> = i.caches.clone();
    let mut write = vec![i.tmp.clone()];
    let mut files = Vec::new();
    let mut one_link = Vec::new();
    match &i.scope {
        WorkerScope::Cold { job_dir, sources } => {
            path("scope.jobDir", job_dir)?;
            paths("scope.sources", sources)?;
            inside("scope.jobDir", job_dir, &jobs)?;
            not_under("scope.sources", sources, &deny)?;
            read.extend(sources.iter().cloned());
            read.push(job_dir.join("in"));
            write.push(job_dir.join("out"));
        }
        WorkerScope::Warm {
            worker_dir,
            library_roots,
        } => {
            path("scope.workerDir", worker_dir)?;
            paths("scope.libraryRoots", library_roots)?;
            // Never the jobs root itself (Decision 19, 5C-1 Task 11 review H3).
            inside("scope.workerDir", worker_dir, &jobs)?;
            not_under("scope.libraryRoots", library_roots, &deny)?;
            read.extend(library_roots.iter().cloned());
            write.push(worker_dir.join("jobs"));
        }
        WorkerScope::Helper {
            job_dir,
            helper_dir,
            read: files_read,
            write: files_write,
        } => {
            path("scope.jobDir", job_dir)?;
            path("scope.helperDir", helper_dir)?;
            paths("scope.read", files_read)?;
            paths("scope.write", files_write)?;
            // The mapper's layouts (`grants/helper.rs`), not any directory below jobs/.
            if !is_job_dir(job_dir, &jobs) {
                return Err(PolicyError::input(
                    "scope.jobDir",
                    format!(
                        "{} is not <jobs>/<id> nor <jobs>/warm-…/jobs/<id> of {}",
                        job_dir.display(),
                        jobs.display()
                    ),
                ));
            }
            // The mapper gives a helper no cache and no device row.
            for (field, empty) in [
                ("caches", i.caches.is_empty()),
                ("devices", i.devices.is_empty()),
            ] {
                if !empty {
                    return Err(PolicyError::input(field, "a helper is granted none"));
                }
            }
            let helpers = job_dir.join(HELPERS_DIR);
            if helper_dir.parent() != Some(helpers.as_path()) {
                return Err(PolicyError::input(
                    "scope.helperDir",
                    format!("{} is not in {}", helper_dir.display(), helpers.display()),
                ));
            }
            exactly("tmp", &i.tmp, &helper_dir.join("tmp"))?;
            // Each file strictly inside `in/` (read) or `out/` (write); `..` is refused as a
            // path component by `path`. One read in `out/`: a codec helper's own request ring,
            // which the worker writes (`HelperKind::worker_ring`; the mapper grants it to a
            // codec helper only).
            let ring = helper_dir
                .file_name()
                .and_then(|id| id.to_str())
                .and_then(|id| fin_jobs::HelperKind::Codec.worker_ring(id))
                .map(|n| n.split('/').fold(job_dir.clone(), |p, s| p.join(s)));
            for (field, list, dir) in [
                ("scope.read", files_read, "in"),
                ("scope.write", files_write, "out"),
            ] {
                let dir = job_dir.join(dir);
                list.iter()
                    .filter(|f| field != "scope.read" || ring.as_ref() != Some(*f))
                    .try_for_each(|f| inside(field, f, &dir))?;
            }
            // No request ring is ever a helper's to write (one writer: the worker).
            let out = job_dir.join("out");
            if let Some(f) = files_write.iter().find(|f| {
                f.strip_prefix(&out)
                    .ok()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| {
                        fin_jobs::HelperKind::worker_ring_owner(&format!("out/{n}")).is_some()
                    })
            }) {
                return Err(PolicyError::input(
                    "scope.write",
                    format!("{} is a codec request ring (the worker's)", f.display()),
                ));
            }
            read.extend(files_read.iter().cloned());
            write.extend(files_write.iter().cloned());
            // One regular file per rule, never a directory beneath (Landlock's file rule,
            // Seatbelt's `literal`).
            files.extend(files_read.iter().chain(files_write).cloned());
            // Its files in `out/` (the rings among them) have one link each: a written file
            // that is another name of the request ring would let it write that ring.
            one_link.extend(files.iter().filter(|f| f.starts_with(&out)).cloned());
        }
    }

    finish(SandboxPolicy {
        profile: Profile::Worker,
        write,
        read: ReadPolicy::Only(read),
        files,
        one_link,
        protect: vec![],
        deny_read: deny,
        unix_sockets: vec![],
        net: Net::None,
        // macOS: VideoToolbox and Metal (spike S9 B6); empty elsewhere.
        mach: crate::data::mach(os, Profile::Worker),
        devices: i.devices.clone(),
        limits: Limits {
            processes: Some(1),
            ..Limits::default()
        },
    })
}

/// Unix paths (the profile refuses them as relative on Windows).
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const JOB: &str = "/srv/fin/jobs/warm-a-1/jobs/j1";

    fn helper(read: &[&str], write: &[&str]) -> WorkerInput {
        helper_of(JOB, read, write)
    }

    fn helper_of(job: &str, read: &[&str], write: &[&str]) -> WorkerInput {
        let p = |s: &&str| PathBuf::from(format!("{job}/{s}"));
        WorkerInput {
            tmp: format!("{job}/helpers/h1/tmp").into(),
            caches: vec![],
            devices: vec![],
            server_data: "/srv/fin".into(),
            scope: WorkerScope::Helper {
                job_dir: job.into(),
                helper_dir: format!("{job}/helpers/h1").into(),
                read: read.iter().map(p).collect(),
                write: write.iter().map(p).collect(),
            },
        }
    }

    #[test]
    fn seatbelt_grants_a_helpers_files_as_single_paths() {
        // A file root is a `literal`, never a `subpath` that a directory there would widen
        // (#424 review; the macOS `worker` row, #189); its `tmp/` stays a subpath.
        let p = worker_on(Os::Macos, &helper(&["in/a"], &["out/b"])).unwrap();
        assert!(!p.files.is_empty());
        let resolve = |p: &std::path::Path, _| Ok(p.to_path_buf());
        let sb = crate::macos::sbpl::render_for(&p, &resolve, None).unwrap();
        let key = |f: &str| {
            let path = format!("{JOB}/{f}");
            let (k, _) = sb.params.iter().find(|(_, v)| *v == path).expect(f);
            format!("(param \"{k}\")")
        };
        for f in ["in/a", "out/b"] {
            let k = key(f);
            assert!(
                sb.text.contains(&format!("(literal {k})")),
                "{f}: {}",
                sb.text
            );
            assert!(
                !sb.text.contains(&format!("(subpath {k})")),
                "{f}: {}",
                sb.text
            );
        }
        let tmp = key("helpers/h1/tmp");
        assert!(sb.text.contains(&format!("(subpath {tmp})")), "{}", sb.text);
    }

    #[test]
    fn a_helper_reads_and_writes_only_its_files() {
        let p = worker_on(Os::Linux, &helper(&["in/a"], &["out/b", "out/c/d"])).unwrap();
        let j = |s: &str| PathBuf::from(format!("{JOB}/{s}"));
        assert_eq!(p.write, [j("helpers/h1/tmp"), j("out/b"), j("out/c/d")]);
        assert_eq!(p.read, ReadPolicy::Only(vec![j("in/a")]));
        // Each file must be a regular file when the rule is built; its tmp/ stays a directory.
        assert_eq!(p.files, [j("in/a"), j("out/b"), j("out/c/d")]);
        assert_eq!(p.deny_read, [PathBuf::from("/srv/fin")]);
        assert_eq!((p.net, p.limits.processes), (Net::None, Some(1)));
        // The same policy on macOS (Seatbelt grants each file as a `literal`).
        assert_eq!(
            worker_on(Os::Macos, &helper(&["in/a"], &[])).unwrap().files,
            [j("in/a")]
        );
    }

    #[test]
    fn a_helper_input_outside_its_layout_is_refused() {
        for (read, write, why) in [
            (&["in"][..], &[][..], "in/ itself"),
            (&[], &["out"], "out/ itself"),
            (&["out/b"], &[], "a read outside in/"),
            (&[], &["in/a"], "a write outside out/"),
            (&[], &["x"], "a write at the job root"),
            (&["helpers/h2/tmp/x"], &[], "another helper's tmp"),
            (&[], &["helpers/h2/tmp"], "another helper's tmp"),
            (&["../j2/in/a"], &[], "another job"),
        ] {
            assert!(worker_on(Os::Linux, &helper(read, write)).is_err(), "{why}");
        }
        let base = helper(&["in/a"], &["out/b"]);
        let with = |f: &dyn Fn(&mut WorkerInput)| {
            let mut i = base.clone();
            f(&mut i);
            worker_on(Os::Linux, &i)
        };
        // A TMPDIR other than its own `tmp/`.
        assert!(with(&|i| i.tmp = format!("{JOB}/tmp").into()).is_err());
        // Its directory not `<jobDir>/helpers/<id>` (its `tmp/` moved with it).
        for dir in ["other/h1", "helpers", "in/h1", "helpers/h1/x"] {
            let moved = |i: &mut WorkerInput| {
                let d = PathBuf::from(format!("{JOB}/{dir}"));
                i.tmp = d.join("tmp");
                if let WorkerScope::Helper { helper_dir, .. } = &mut i.scope {
                    *helper_dir = d;
                }
            };
            assert!(with(&moved).is_err(), "{dir}");
        }
        // The job directory outside the jobs root, or the jobs root itself.
        for job in ["/srv/fin/jobs", "/srv/fin/other/j1"] {
            assert!(
                worker_on(Os::Linux, &helper_of(job, &["in/a"], &[])).is_err(),
                "{job}"
            );
        }
        assert!(worker_on(Os::Linux, &helper_of("/srv/fin/jobs/j1", &["in/a"], &[])).is_ok());
        // The mapper's layouts only: a cold `<jobs>/<id>` (not a warm worker's own directory)
        // or a warm worker's visiting `<jobs>/warm-…/jobs/<id>`.
        for job in [
            "/srv/fin/jobs/warm-a-1",
            "/srv/fin/jobs/a/b",
            "/srv/fin/jobs/warm-a-1/x/j1",
            "/srv/fin/jobs/warm-a-1/jobs/j1/x",
        ] {
            let e = worker_on(Os::Linux, &helper_of(job, &["in/a"], &[])).unwrap_err();
            assert!(e.to_string().contains("scope.jobDir"), "{job}: {e}");
        }
        // No caches and no devices (the mapper gives a helper neither).
        let e = with(&|i| i.caches = vec!["/srv/cache/fonts".into()]).unwrap_err();
        assert!(e.to_string().contains("caches"), "{e}");
        let e = with(&|i| {
            i.devices = vec![crate::policy::DeviceRule {
                path: "/dev/dri/renderD128".into(),
                access: crate::policy::DeviceAccess::ReadWrite,
            }]
        })
        .unwrap_err();
        assert!(e.to_string().contains("devices"), "{e}");
        // A relative path.
        assert!(
            with(&|i| {
                if let WorkerScope::Helper { read, .. } = &mut i.scope {
                    read.push("in/rel".into());
                }
            })
            .is_err()
        );
        assert!(with(&|_| {}).is_ok());
    }

    /// The test hook's directory (#850): added to a cold or warm worker's writes, refused
    /// when relative, inside server data or over it, never given to a helper.
    #[cfg(feature = "test-hooks")]
    #[test]
    fn the_test_write_hook_adds_one_directory() {
        let cold = WorkerInput {
            tmp: "/srv/fin/jobs/j1/tmp".into(),
            caches: vec![],
            devices: vec![],
            server_data: "/srv/fin".into(),
            scope: WorkerScope::Cold {
                job_dir: "/srv/fin/jobs/j1".into(),
                sources: vec![],
            },
        };
        let base = worker_on(Os::Linux, &cold).unwrap();
        let log = PathBuf::from("/tmp/e2e/overlay-log");
        let p = with_test_write(base.clone(), &cold, Some(log.clone())).unwrap();
        assert!(p.write.contains(&log), "{:?}", p.write);
        assert_eq!(p.write.len(), base.write.len() + 1);
        assert_eq!(with_test_write(base.clone(), &cold, None).unwrap(), base);
        // Relative, inside server data, server data itself, or holding it (`/` among them).
        for bad in ["rel/log", "/srv/fin/agents", "/srv/fin", "/srv", "/"] {
            assert!(
                with_test_write(base.clone(), &cold, Some(bad.into())).is_err(),
                "{bad}"
            );
        }
        let h = helper(&["in/a"], &[]);
        let hp = worker_on(Os::Linux, &h).unwrap();
        assert_eq!(with_test_write(hp.clone(), &h, Some(log)).unwrap(), hp);
    }
}
