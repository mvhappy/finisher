//! The user's Metal shader caches in the macOS `worker` profile (owner option (b), 2026-11-29,
//! #189; `macos::gpu_cache`): a media worker reads and writes exactly Metal's three cache folders
//! under one parent, on macOS only; any other path, or one in server data, is refused. Only the
//! media family gets them from the job host's spawner (`grants::worker_input`).

use std::path::PathBuf;

use fin_sandbox::macos::gpu_cache::metal_caches_in;
use fin_sandbox::profile::for_os;
use fin_sandbox::{Os, WorkerInput, WorkerScope};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn input(gpu_caches: Vec<PathBuf>) -> WorkerInput {
    WorkerInput {
        tmp: p("/srv/jobs/j1/tmp"),
        caches: vec![],
        devices: vec![],
        gpu_caches,
        server_data: p("/srv"),
        scope: WorkerScope::Cold {
            job_dir: p("/srv/jobs/j1"),
            sources: vec![],
        },
    }
}

/// Unix only: the paths are POSIX ones, which a Windows host does not take as absolute (#228).
#[cfg(unix)]
#[test]
fn macos_grants_metals_three_cache_folders_read_write() {
    let caches = metal_caches_in(&p("/u/C"));
    assert_eq!(
        caches.len(),
        fin_sandbox::macos::gpu_cache::METAL_CACHE_DIRS.len()
    );
    let policy = for_os::worker(Os::Macos, &input(caches.clone())).unwrap();
    for c in &caches {
        assert!(policy.write.contains(c), "{c:?}");
        assert!(
            policy.writable(&c.join("16777235_403/functions.list")),
            "{c:?}"
        );
    }
    // Not the user's other caches beside them.
    assert!(!policy.readable(&p("/u/C/com.apple.Safari/x")));
    assert!(!policy.writable(&p("/u/C/x")));
}

#[test]
fn only_metals_folders_on_macos_and_none_elsewhere() {
    for (bad, why) in [
        (vec![p("/u/C")], "the cache directory itself"),
        (vec![p("/u/C/com.apple.Safari")], "another app's cache"),
        (
            vec![p("/u/C/com.apple.metal"), p("/v/C/com.apple.metalfe")],
            "two parents",
        ),
        (vec![p("/srv/com.apple.metal")], "server data"),
        (vec![p("rel/com.apple.metal")], "a relative path"),
    ] {
        assert!(for_os::worker(Os::Macos, &input(bad)).is_err(), "{why}");
    }
    for os in [Os::Linux, Os::Windows] {
        assert!(
            for_os::worker(os, &input(metal_caches_in(&p("/u/C")))).is_err(),
            "{os:?}"
        );
    }
}
