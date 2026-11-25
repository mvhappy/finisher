//! No raw server id in the folder (U2 stage 2, spec 4 §4.9.2 "Privacy"): segment, snapshot,
//! pack and manifest writers are the per-project device hash, and so is the `<dev8>` of a
//! `recovered-*` name. Import's "exported by this server" test compares device hashes, of
//! every server id this database has known (`meta serverIds`), so a renewal keeps its own.

mod integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_core::{Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, MAIN, RecoverReq, RecoverSel, Store, db_path};
use integration_support::{asset, insert};
use rusqlite::Connection;
use tempfile::TempDir;

struct Env {
    _tmp: TempDir,
    root: PathBuf,
    dir: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    Env {
        dir: root.join("P"),
        root,
        _tmp: tmp,
    }
}

impl Env {
    fn data(&self, s: &str) -> PathBuf {
        self.root.join(format!("server-{s}"))
    }
}

fn copy_of(e: &Env, a: &Store, name: &str, epoch: u64) -> Store {
    let to = db_path(&e.data(name), a.project_id());
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    Connection::open(a.db_path())
        .unwrap()
        .execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .unwrap();
    let mut s = Store::open(&e.data(name), &e.dir).unwrap();
    s.set_test_lease(epoch, true);
    s
}

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) {
    let t = Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    };
    s.commit(t).unwrap();
}

fn a1(s: &Store) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets.keys().next().unwrap().clone()
}

fn ins(s: &mut Store, id: &str, branch: &str, at: i64) {
    let a = a1(s);
    on(s, id, branch, vec![insert(at, &a)]);
}

fn export(s: &mut Store) -> u32 {
    let t = Instant::now();
    s.tick_report(t).unwrap();
    let r = s.tick_report(t + Duration::from_secs(3)).unwrap().export;
    assert_eq!(r.error, None);
    r.segments_written
}

/// Every file under `dir`, recursively.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// The `SegmentStore` files: segments, snapshots, compaction manifests (lease and device
/// files are stage 3's and §4.9.1's).
fn store_files(e: &Env) -> Vec<PathBuf> {
    let dot = e.dir.join(".finisher");
    ["segments", "snapshots", "compaction"]
        .iter()
        .flat_map(|d| files(&dot.join(d)))
        .collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn no_raw_server_id_in_the_folder() {
    let e = env();
    let mut a = Store::create(&e.data("a"), &e.dir, "Demo", Rational::from_int(30), None).unwrap();
    a.set_test_lease(2, true);
    on(&mut a, "t0", MAIN, vec![asset("/m/0.mov")]);
    export(&mut a);
    let mut c = copy_of(&e, &a, "c", 1);
    // A: commits, a branch, enough records to compact.
    let side = a
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "test".into(),
            name: Some("side".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    for i in 0..12 {
        ins(&mut a, &format!("m{i}"), MAIN, 0);
        export(&mut a);
    }
    ins(&mut a, "s1", &side, 0);
    export(&mut a);
    // C's late line (epoch 1) is set aside on A; A recovers it.
    ins(&mut c, "late", MAIN, 1);
    let (c_id, hc) = (c.server_id().to_string(), c.device_hash_for_test());
    c.close().unwrap();
    a.import().unwrap();
    let rep = a
        .recover(RecoverReq {
            tx_id: "rec".into(),
            author: "rec".into(),
            create: Some(RecoverSel::All),
            import_dir: None,
            dismiss: None,
            dry_run: false,
        })
        .unwrap();
    export(&mut a);
    a.compact(true).unwrap();
    export(&mut a);

    let ids = [a.server_id().to_string(), c_id];
    let all = store_files(&e);
    assert!(all.len() > 3, "{all:?}");
    for f in &all {
        let bytes = fs::read(f).unwrap();
        for id in &ids {
            assert!(
                !contains(&bytes, id.as_bytes()),
                "{f:?} holds server id {id}"
            );
            let name = f.file_name().unwrap().to_string_lossy().to_lowercase();
            assert!(!name.contains(&id.to_lowercase()), "{f:?}");
        }
    }
    // Every segment's writer is a device hash.
    let ha = a.device_hash_for_test();
    for f in files(&e.dir.join(".finisher/segments")) {
        let seg = fin_store::segment::decode(&fs::read(&f).unwrap()).unwrap();
        assert!(
            [&ha, &hc].contains(&&seg.header.writer_id),
            "{f:?}: {}",
            seg.header.writer_id
        );
    }
    // The recovered branch is named after C's device hash.
    let names: Vec<String> = a
        .branches(true)
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    for n in &names {
        for id in &ids {
            assert!(!n.contains(&id[..8].to_lowercase()), "{n}");
        }
    }
    let rec: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("recovered-"))
        .collect();
    assert_eq!(rec.len(), 1, "{names:?} {rep:?}");
    assert!(
        rec[0].starts_with(&format!("recovered-{}-", &hc[..8])),
        "{}",
        rec[0]
    );
}

/// A renewed server id keeps the segments it wrote before as its own (`meta serverIds` →
/// their device hashes): after a rebuild, the segments the old id wrote are `exported`, not
/// `imported`.
#[test]
fn own_segments_survive_a_server_id_renewal() {
    let e = env();
    let mut a = Store::create(&e.data("a"), &e.dir, "Demo", Rational::from_int(30), None).unwrap();
    a.set_test_lease(2, true);
    on(&mut a, "t0", MAIN, vec![asset("/m/0.mov")]);
    ins(&mut a, "t1", MAIN, 0);
    export(&mut a);
    let old = a.server_id().to_string();
    a.close().unwrap();
    // The id is renewed at the next open (found shared).
    fs::write(e.data("a").join("server-id.shared"), format!("{old}\n")).unwrap();
    let mut a = Store::open(&e.data("a"), &e.dir).unwrap();
    assert_ne!(a.server_id(), old, "renewed");
    a.set_test_lease(3, true);
    a.rebuild().unwrap();
    let states: Vec<String> = Connection::open(a.db_path())
        .unwrap()
        .prepare("SELECT state FROM segments")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(!states.is_empty());
    assert!(states.iter().all(|s| s == "exported"), "{states:?}");
}
