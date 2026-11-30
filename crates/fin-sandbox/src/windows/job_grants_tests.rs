use std::io;
use std::path::{Path, PathBuf};

use super::*;
use crate::enumerate::Kind;
use crate::inputs::PluginData;
use crate::windows::capability::{TOOLCHAIN, capability_sid};

/// Every directory is empty (nothing to expand around).
struct Empty;

impl Tree for Empty {
    fn children(&self, _dir: &Path) -> io::Result<Vec<(PathBuf, Kind)>> {
        Ok(vec![])
    }
}

fn root() -> PathBuf {
    PathBuf::from(if cfg!(windows) { r"C:\r" } else { "/r" })
}

fn g(path: PathBuf, trustee: Trustee, mask: u32, scope: Scope) -> AclGrant {
    AclGrant {
        path,
        trustee,
        mask,
        scope,
        inherit: true,
    }
}

fn sid(name: &str) -> Trustee {
    Trustee::Sid(capability_sid(name))
}

fn sorted(mut v: Vec<AclGrant>) -> Vec<AclGrant> {
    v.sort_by(|a, b| a.path.cmp(&b.path).then(a.mask.cmp(&b.mask)));
    v
}

#[test]
fn a_cold_worker_gets_its_jobs_roots_and_the_family_its_program_and_caches() {
    let r = root();
    let data = r.join("data");
    let job = data.join("jobs").join("j1");
    let i = WorkerInput {
        tmp: job.join("tmp"),
        caches: vec![data.join("fonts")],
        devices: vec![],
        gpu_caches: vec![],
        server_data: data.clone(),
        scope: WorkerScope::Cold {
            job_dir: job.clone(),
            sources: vec![r.join("p").join("sources")],
        },
    };
    let exe = r.join("bin").join("fin-workers.exe");
    let own = sid("finisher-job-j1");
    let family = Trustee::Container(capability::worker_container("media").unwrap());
    let got = worker_in(&i, "media", &exe, &Empty).unwrap();
    assert_eq!(
        sorted(got),
        sorted(vec![
            g(job.join("tmp"), own.clone(), MODIFY, Scope::Owner),
            g(job.join("out"), own.clone(), MODIFY, Scope::Owner),
            g(job.join("in"), own.clone(), READ, Scope::Owner),
            g(r.join("p").join("sources"), own.clone(), READ, Scope::Owner),
            g(data.join("fonts"), family.clone(), READ, Scope::Static),
            g(exe, family, READ_EXECUTE, Scope::Static),
            // Where `fin-shm`'s walk starts (#870): the directory alone.
            AclGrant {
                inherit: false,
                ..g(job, own, TRAVERSE, Scope::Owner)
            },
        ])
    );
}

#[test]
fn a_cold_job_directory_is_granted_traverse_alone_and_not_inherited() {
    // #870: the container may open none of server data's ancestors, so `fin-shm` starts its
    // walk at the job directory. Its entry grants no data, no listing and no write, and no
    // file or folder below it inherits it (`helpers/` stays out of reach).
    let r = root();
    let job = r.join("data").join("jobs").join("j1");
    let i = WorkerInput {
        tmp: job.join("tmp"),
        caches: vec![],
        gpu_caches: vec![],
        devices: vec![],
        server_data: r.join("data"),
        scope: WorkerScope::Cold {
            job_dir: job.clone(),
            sources: vec![],
        },
    };
    let got = worker_in(&i, "media", &r.join("w.exe"), &Empty).unwrap();
    let on_dir = on(&got, &job);
    assert_eq!(on_dir.len(), 1, "{got:?}");
    let a = &on_dir[0];
    assert!(!a.inherit);
    assert_eq!(a.scope, Scope::Owner);
    assert_eq!(a.trustee, sid("finisher-job-j1"));
    // FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, nothing else.
    assert_eq!(a.mask, 0x20 | 0x80 | 0x0010_0000);
    // No FILE_READ_DATA/LIST_DIRECTORY, FILE_WRITE_DATA/ADD_FILE, APPEND/ADD_SUBDIRECTORY,
    // FILE_READ_EA, FILE_WRITE_EA, FILE_DELETE_CHILD, FILE_WRITE_ATTRIBUTES, DELETE, READ_CONTROL.
    assert_eq!(a.mask & (0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x40 | 0x100), 0);
    assert_eq!(a.mask & (0x1_0000 | 0x2_0000), 0);
    assert_eq!(a.mask & !MODIFY, 0, "within what the broker accepts");
    // Every other entry is inherited, as before.
    assert!(got.iter().filter(|a| a.path != job).all(|a| a.inherit));
}

#[test]
fn a_grant_is_inherited_unless_it_says_otherwise_on_the_wire() {
    // Older tables (and TS literals) carry no `inherit`: inherited. Only `false` is written.
    let mut a = g(root().join("x"), sid("s"), READ, Scope::Owner);
    let v = serde_json::to_value(&a).unwrap();
    assert!(v.get("inherit").is_none(), "{v}");
    assert_eq!(serde_json::from_value::<AclGrant>(v).unwrap(), a);
    a.inherit = false;
    let v = serde_json::to_value(&a).unwrap();
    assert_eq!(v["inherit"], false);
    assert_eq!(serde_json::from_value::<AclGrant>(v).unwrap(), a);
}

#[test]
fn a_warm_worker_gets_its_own_directory_never_the_jobs_root() {
    let r = root();
    let data = r.join("data");
    let w = data.join("jobs").join("warm-1-2");
    let i = WorkerInput {
        tmp: w.join("tmp"),
        caches: vec![],
        devices: vec![],
        gpu_caches: vec![],
        server_data: data.clone(),
        scope: WorkerScope::Warm {
            worker_dir: w.clone(),
            library_roots: vec![r.join("p").join("sources")],
        },
    };
    let exe = r.join("bin").join("fin-workers.exe");
    let own = sid("finisher-worker-warm-1-2");
    let got = worker_in(&i, "test", &exe, &Empty).unwrap();
    let family = Trustee::Container(capability::worker_container("test").unwrap());
    assert_eq!(
        sorted(got),
        sorted(vec![
            // Not its `jobs/`: each visiting job is granted alone (`visit`).
            g(w.join("tmp"), own.clone(), MODIFY, Scope::Owner),
            // Nor its visiting job's directory: that has its `visit` grant.
            g(r.join("p").join("sources"), own, READ, Scope::Owner),
            g(exe, family, READ_EXECUTE, Scope::Static),
        ])
    );
}

#[test]
fn a_worker_input_the_profile_refuses_grants_nothing() {
    let r = root();
    let data = r.join("data");
    // A job directory outside the jobs root.
    let i = WorkerInput {
        tmp: data.join("x").join("tmp"),
        caches: vec![],
        devices: vec![],
        gpu_caches: vec![],
        server_data: data.clone(),
        scope: WorkerScope::Cold {
            job_dir: data.join("x"),
            sources: vec![],
        },
    };
    assert!(worker_in(&i, "test", &r.join("w.exe"), &Empty).is_err());
}

#[test]
fn a_helper_is_not_mapped_on_windows() {
    // Never the worker's job capability (it would grant the whole job): refused, in the plan
    // and in the grants (plan 7C Task 19, decision A).
    let r = root();
    let data = r.join("data");
    let job = data.join("jobs").join("j1");
    let dir = job.join("helpers").join("h1");
    let i = WorkerInput {
        tmp: dir.join("tmp"),
        caches: vec![],
        devices: vec![],
        gpu_caches: vec![],
        server_data: data.clone(),
        scope: WorkerScope::Helper {
            job_dir: job.clone(),
            helper_dir: dir,
            read: vec![job.join("in").join("a.bin")],
            write: vec![job.join("out").join("b.bin")],
        },
    };
    let e = plan::worker(&i, "media").unwrap_err();
    assert_eq!(e, plan::HELPER_NOT_MAPPED);
    let e = worker_in(&i, "media", &r.join("w.exe"), &Empty).unwrap_err();
    // `worker_in` builds the host's profile first (which maps a helper on Linux and macOS,
    // #189), then the Windows plan, which refuses it.
    assert!(e.contains("not mapped on Windows"), "{e}");
}

#[test]
fn a_plugin_gets_its_call_its_program_and_package_and_the_toolchain_only_its_runtime() {
    let r = root();
    let data = r.join("data");
    let store = data.join("plugins").join("store").join("acme-1");
    let call = data.join("jobs").join("c1");
    let i = PluginInput {
        store_dir: store.clone(),
        runtime: vec![r.join("node")],
        system: vec![r.join("sys")],
        onnx_runtime: None,
        models: vec![data.join("plugins").join("models").join("m1")],
        call_dir: call.clone(),
        tmp: call.join("tmp"),
        plugin_data: Some(PluginData {
            dir: r.join("pdata").join("acme"),
            write: true,
        }),
        gpu: vec![],
        memory_bytes: None,
        server_data: data.clone(),
        home: r.join("home"),
    };
    let exe = r.join("bin").join("plugin.exe");
    let own = sid("finisher-call-c1");
    let tools = sid(TOOLCHAIN);
    let container = Trustee::Container(capability::plugin_container(
        &store,
        Some((&r.join("pdata").join("acme"), true)),
    ));
    let got = plugin_in(&i, &exe, None, &Empty).unwrap();
    assert_eq!(
        sorted(got),
        sorted(vec![
            // The shared toolchain capability: the runtime alone.
            g(r.join("node"), tools, READ_EXECUTE, Scope::Static),
            // A program neither the host's runtime nor in the package: its container's.
            g(exe, container.clone(), READ_EXECUTE, Scope::Static),
            // What else it reads is the call's own.
            g(r.join("sys"), own.clone(), READ_EXECUTE, Scope::Owner),
            g(call.join("in"), own.clone(), READ, Scope::Owner),
            g(call.join("out"), own.clone(), MODIFY, Scope::Owner),
            g(call.join("tmp"), own, MODIFY, Scope::Owner),
            g(store, container.clone(), READ_EXECUTE, Scope::Static),
            g(
                data.join("plugins").join("models").join("m1"),
                container.clone(),
                READ,
                Scope::Static
            ),
            g(
                r.join("pdata").join("acme"),
                container,
                MODIFY,
                Scope::Static
            ),
        ])
    );
}

#[test]
fn a_visiting_job_is_granted_to_its_warm_worker_only_inside_its_jobs() {
    let w = root().join("data").join("jobs").join("warm-1-2");
    let job = w.join("jobs").join("01J");
    assert_eq!(
        visit(&w, &job).unwrap(),
        g(
            job.clone(),
            sid("finisher-worker-warm-1-2"),
            MODIFY,
            Scope::Owner
        )
    );
    // Not inside the worker's `jobs/`: the worker's own directory, another worker's, deeper.
    for bad in [
        w.clone(),
        w.join("tmp").join("01J"),
        w.join("jobs").join("01J").join("in"),
        root()
            .join("data")
            .join("jobs")
            .join("warm-9")
            .join("jobs")
            .join("01J"),
    ] {
        assert!(visit(&w, &bad).is_err(), "{}", bad.display());
    }
}

fn node_plugin(r: &Path) -> PluginInput {
    let data = r.join("data");
    let call = data.join("jobs").join("c1");
    PluginInput {
        store_dir: data.join("plugins").join("store").join("acme-1"),
        runtime: vec![],
        system: vec![],
        onnx_runtime: None,
        models: vec![],
        call_dir: call.clone(),
        tmp: call.join("tmp"),
        plugin_data: None,
        gpu: vec![],
        memory_bytes: None,
        server_data: data,
        home: r.join("home"),
    }
}

/// The entries of `got` on `path`.
fn on(got: &[AclGrant], path: &Path) -> Vec<AclGrant> {
    got.iter().filter(|a| a.path == path).cloned().collect()
}

#[test]
fn the_hosts_runtime_goes_to_the_shared_toolchain_never_a_container() {
    // #454: one ACE on the runtime however many containers run it (a DACL holds ~1,300).
    let r = root();
    let i = node_plugin(&r);
    let node = r.join("app").join("node.exe");
    let got = plugin_in(&i, &node, Some(&node), &Empty).unwrap();
    assert_eq!(
        on(&got, &node),
        vec![g(node.clone(), sid(TOOLCHAIN), READ_EXECUTE, Scope::Static)]
    );
    // Another spelling is not the runtime: on a case-sensitive folder it can be another file,
    // so it keeps its container's grant and nothing becomes readable by every toolchain holder.
    let upper = PathBuf::from(node.to_string_lossy().to_uppercase());
    let container = Trustee::Container(capability::plugin_container(&i.store_dir, None));
    let got = plugin_in(&i, &upper, Some(&node), &Empty).unwrap();
    assert_eq!(
        on(&got, &upper),
        vec![g(upper.clone(), container, READ_EXECUTE, Scope::Static)]
    );
}

#[test]
fn a_program_in_the_package_keeps_its_containers_own_grant() {
    // Its DACL may be protected from the package's inherited entry (#454 review), so the
    // container is granted the program itself, as before.
    let r = root();
    let i = node_plugin(&r);
    let exe = i.store_dir.join("bin").join("tool.exe");
    let container = Trustee::Container(capability::plugin_container(&i.store_dir, None));
    let got = plugin_in(&i, &exe, Some(&r.join("app").join("node.exe")), &Empty).unwrap();
    assert_eq!(
        on(&got, &exe),
        vec![g(exe.clone(), container, READ_EXECUTE, Scope::Static)]
    );
}
