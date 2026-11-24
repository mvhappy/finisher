//! The storage seam (#326, arch D55; plan `2026-11-23-arch-store-seam.md` Tasks 3–5): the
//! store reaches the project folder only through the `SegmentStore` it is given
//! (`OpenOptions::backends`).

mod integration_support;
mod seam_support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_core::{CoreError, Rational};
use fin_store::{CollectPolicy, OpenOptions, Store};
use integration_support::*;
use seam_support::Recording;

/// Every file under `dir`, by its path relative to it (`/`-separated), with its bytes.
fn walk(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn go(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = fs::read_dir(at) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                go(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap();
                let key: Vec<_> = rel.iter().map(|s| s.to_string_lossy()).collect();
                out.insert(key.join("/"), fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    go(dir, dir, &mut out);
    out
}

/// The lease's own files, which are not the folder seam's (`LeaseAuthority`, Tasks 6–7).
fn lease_file(key: &str) -> bool {
    key.strip_prefix(".finisher/")
        .is_some_and(|n| !n.contains('/') && n.starts_with("lease."))
}

fn with_folder(e: &Env, folder: Arc<dyn fin_store::folder::SegmentStore>) -> OpenOptions {
    let mut opts = e.opts();
    opts.backends.folder = Some(folder);
    opts
}

fn create(e: &Env, server: &str, opts: OpenOptions) -> Result<Store, CoreError> {
    Store::create_with(
        &e.data(server),
        &e.dir,
        "Demo",
        Rational::from_int(30),
        None,
        opts,
    )
    .map_err(CoreError::from)
}

/// Create, commit, export, compact (both phases), set the collect flag: every file that
/// appeared, changed or went under the project folder (the lease's own files aside) was
/// written, replaced or removed through the folder the store was given.
#[test]
fn writes_reach_the_folder_only_through_the_trait() {
    let e = env();
    let rec = Arc::new(Recording::local(&e.dir));
    let mut a = create(&e, "a", with_folder(&e, rec.clone())).unwrap();
    let first_write = rec
        .calls()
        .into_iter()
        .find(|c| matches!(c.0, "put_once" | "publish_replacing"));
    assert_eq!(
        first_write,
        Some(("put_once", "finisher.project.json".to_owned())),
        "the project file is the first write"
    );
    a.set_compaction_grace_for_test(Duration::from_secs(5));
    for i in 0..4 {
        let id = format!("t{i}");
        commit(&mut a, &id, vec![asset(&format!("/m/{id}.mov"))]);
        assert_eq!(e.flush(&mut a), 1, "one segment for {id}");
    }
    let mid = walk(&e.dir);
    let r = a.compact(true).unwrap();
    assert_eq!(r.manifests.len(), 1, "{r:?}");
    e.advance(6);
    let r = e.poll(&mut a).compact;
    assert_eq!((r.finished.len(), r.deleted), (1, 4), "{r:?}");
    a.set_collect(CollectPolicy::Never).unwrap();
    let after = walk(&e.dir);

    let written: Vec<String> = rec
        .calls()
        .into_iter()
        .filter_map(|(m, k)| match m {
            "put_once" | "publish_replacing" => Some(k),
            "rename_noreplace" => k.split(" -> ").nth(1).map(str::to_owned),
            _ => None,
        })
        .collect();
    let removed = rec.keys("remove");
    let mut checked = 0;
    for key in after.keys() {
        // The folder started empty: everything in it was written in this test.
        if lease_file(key) {
            continue;
        }
        assert!(written.contains(key), "{key} written around the folder");
        checked += 1;
    }
    for key in mid
        .keys()
        .filter(|k| !after.contains_key(*k) && !lease_file(k))
    {
        assert!(removed.contains(key), "{key} removed around the folder");
        checked += 1;
    }
    // The project file, a device claim, a pack and the four segments it replaced.
    assert!(
        checked >= 7,
        "{checked}: {:?}",
        after.keys().collect::<Vec<_>>()
    );
}

/// Until the lease has its own seam, a folder that is not the directory the store is given
/// is refused at once (`DB_ERROR`), and nothing is written anywhere.
#[test]
fn a_folder_elsewhere_is_refused_until_the_lease_has_a_seam() {
    let e = env();
    let elsewhere: PathBuf = e.root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let rec = Arc::new(Recording::local(&elsewhere));
    let err = create(&e, "a", with_folder(&e, rec.clone())).unwrap_err();
    assert_eq!(err.code, "DB_ERROR", "{err:?}");
    assert!(err.message.contains("lease authority"), "{err:?}");
    assert!(!e.dir.exists(), "the sentinel folder was never made");
    assert!(walk(&elsewhere).is_empty());
    assert!(rec.calls().is_empty(), "{:?}", rec.calls());
    assert!(!e.data("a").join("projects").exists(), "no database");
    let err = Store::open_with(&e.data("a"), &e.dir, with_folder(&e, rec.clone()))
        .map(|_| ())
        .map_err(CoreError::from)
        .unwrap_err();
    assert_eq!(err.code, "DB_ERROR", "{err:?}");
}

/// `set_collect` checks the lease between staging the project file and publishing it: a
/// lease lost in between leaves the old file, no staged file, and the same
/// `PROJECT_READ_ONLY`/`LEASE_LOST` as a lease lost before.
#[test]
fn set_collect_refuses_when_the_lease_changes_after_staging() {
    use fin_store::lease::record;
    let e = env();
    let rec = Arc::new(Recording::local(&e.dir));
    let mut a = create(&e, "a", with_folder(&e, rec.clone())).unwrap();
    let before = fs::read(e.dir.join("finisher.project.json")).unwrap();
    let dot = e.dir.join(".finisher");
    let clock = e.clock.clone();
    rec.before_next_publish(Box::new(move || {
        // Another server takes the record over; the heartbeat notices.
        let mut r = record::decode(&fs::read(dot.join("lease.json")).unwrap()).unwrap();
        (r.server_id, r.epoch) = ("serverb".into(), r.epoch + 1);
        fin_store::fsio::write_in_place(&dot.join("lease.json"), &record::encode(&r)).unwrap();
        for _ in 0..30 {
            clock.advance(Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(10));
        }
    }));
    let err = CoreError::from(a.set_collect(CollectPolicy::Never).unwrap_err());
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "LEASE_LOST", "{err:?}");
    assert_eq!(rec.keys("publish_replacing"), ["finisher.project.json"]);
    assert_eq!(
        fs::read(e.dir.join("finisher.project.json")).unwrap(),
        before
    );
    assert_eq!(a.collect_policy(), CollectPolicy::Default);
    let staged: Vec<_> = fs::read_dir(&e.dir)
        .unwrap()
        .map(|d| d.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(staged.is_empty(), "{staged:?}");
}
