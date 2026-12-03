//! Subtree scope (U2 stage 2, spec 4 §4.9.2 "Fork and conflict-copy scope", §4.9.3): a
//! `CHAIN_FORK` on a branch, or a conflict copy of one of its `SegmentStore` files, makes that
//! branch and its descendants read-only; `main` and the siblings commit and export.
//! `project.status` lists `branches[].readOnly` for exactly that subtree. A write's reason is
//! the project's, else its subtree's, else the lease's. Lease files keep the project-wide
//! `CONFLICT_COPY`, and so does a Finisher file under a name not its own.
//!
//! Setup: C (test lease, epoch 1) makes `one` (`br1`) and `two` (`br2`) off `main` and
//! `three` (`br3`) off `one`, exports; D and F follow. C writes `x` on `one` and exports; D,
//! at the same epoch, writes `z` on `one` without importing first: F sees two lines of `one`
//! at one epoch (`CHAIN_FORK` on `one`).

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{
    BranchCreate, BranchReadOnly, BranchSet, MAIN, ReadOnlyReason, Store, StoreEvent, db_path,
};
use integration_support::{asset, insert, tg};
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
        dir: root.join("My Project"),
        root,
        _tmp: tmp,
    }
}

impl Env {
    fn data(&self, server: &str) -> PathBuf {
        self.root.join(format!("server-{server}"))
    }
}

fn create(e: &Env) -> Store {
    Store::create(&e.data("a"), &e.dir, "Demo", Rational::from_int(30), None).unwrap()
}

/// A server whose DB is a copy of `a`'s, on the test lease at `epoch`.
fn server(e: &Env, a: &Store, name: &str, epoch: u64) -> Store {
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

fn tx(s: &Store, id: &str, branch: &str, ops: Vec<Op>) -> Tx {
    Tx {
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
    }
}

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) {
    let t = tx(s, id, branch, ops);
    s.commit(t).unwrap();
}

fn refused(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CoreError {
    let t = tx(s, id, branch, ops);
    s.commit(t).unwrap_err().into()
}

fn branch(s: &mut Store, tx_id: &str, name: &str, from: &str) -> Result<String, CoreError> {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .map(|c| c.branch.id)
    .map_err(Into::into)
}

/// Exports everything pending now (the 2 s delay passed).
fn export(s: &mut Store) -> u32 {
    let t = Instant::now();
    s.tick_report(t).unwrap();
    let r = s.tick_report(t + Duration::from_secs(3)).unwrap().export;
    assert_eq!(r.error, None);
    r.segments_written
}

fn a1(s: &Store) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets.keys().next().unwrap().clone()
}

/// `branches[].readOnly` of `s`'s status, by branch id.
fn scoped(s: &Store) -> Vec<(String, Option<BranchReadOnly>)> {
    s.status()
        .branches
        .into_iter()
        .map(|b| (b.branch, b.read_only))
        .collect()
}

fn ro(reason: ReadOnlyReason, scope: &str) -> Option<BranchReadOnly> {
    Some(BranchReadOnly {
        reason,
        scope: scope.into(),
    })
}

struct Setup {
    e: Env,
    c: Store,
    f: Store,
    br: [String; 3],
}

/// Module docs; with `fork`, the two lines of `one` (else C and D stop after the branches).
fn setup(fork: bool) -> Setup {
    let e = env();
    let a = create(&e);
    let mut c = server(&e, &a, "c", 1);
    let br = ["br1", "br2", "br3"].map(|k| tg(&c, k));
    on(&mut c, "t0", MAIN, vec![asset("/m/0.mov")]);
    assert_eq!(branch(&mut c, "b1", "one", MAIN).unwrap(), br[0]);
    assert_eq!(branch(&mut c, "b2", "two", MAIN).unwrap(), br[1]);
    assert_eq!(branch(&mut c, "b3", "three", &br[0]).unwrap(), br[2]);
    export(&mut c);
    let mut d = server(&e, &a, "d", 1);
    let mut f = server(&e, &a, "f", 1);
    d.import().unwrap();
    f.import().unwrap();
    assert_eq!(f.branches(true).unwrap().len(), 4);
    if fork {
        let a1 = a1(&c);
        on(&mut c, "x", &br[0], vec![insert(0, &a1)]);
        export(&mut c);
        on(&mut d, "z", &br[0], vec![insert(0, &a1)]);
        // D exports without importing first (`close` flushes without a poll).
        d.close().unwrap();
    }
    Setup { e, c, f, br }
}

#[test]
fn a_fork_on_a_branch_makes_only_its_subtree_read_only() {
    let Setup { e, mut f, br, .. } = setup(true);
    let [one, two, three] = &br;
    // One tick polls: the fork is found, and a status event names the subtree.
    let r = f.tick_report(Instant::now()).unwrap();
    let status = r
        .events
        .iter()
        .find_map(|ev| match ev {
            StoreEvent::Status(s) => Some(s.clone()),
            _ => None,
        })
        .expect("a status event");
    let named: Vec<&str> = status
        .branches
        .iter()
        .filter(|b| b.read_only.is_some())
        .map(|b| b.branch.as_str())
        .collect();
    assert_eq!(named, [one.as_str(), three.as_str()]);
    // No rewind: the branch's streams keep running.
    assert!(
        !r.events
            .iter()
            .any(|ev| matches!(ev, StoreEvent::Rewound { .. })),
        "{:?}",
        r.events
    );
    assert!(f.ops_since_at(one, 0).is_ok());

    assert_eq!(f.read_only(), None, "no project reason");
    assert_eq!(f.status().read_only, None);
    let fork = ReadOnlyReason::ChainFork;
    assert_eq!(
        scoped(&f),
        [
            (MAIN.to_string(), None),
            (one.clone(), ro(fork, one)),
            (two.clone(), None),
            (three.clone(), ro(fork, one)),
        ]
    );
    for (b, want) in [
        (MAIN, None),
        (one, Some(fork)),
        (two, None),
        (three, Some(fork)),
    ] {
        assert_eq!(f.read_only_for(b), want, "{b}");
    }

    // The subtree refuses every write: commits, a child, a rename.
    let a1 = a1(&f);
    for b in [one, three] {
        let err = refused(&mut f, &format!("w-{b}"), b, vec![insert(1, &a1)]);
        assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
        assert_eq!(err.details["reason"], "CHAIN_FORK");
        assert_eq!(err.details["branch"], b.as_str());
        assert_eq!(err.details["scope"], one.as_str());
    }
    let err = branch(&mut f, "kid", "kid", one).unwrap_err();
    assert_eq!(
        (err.code.as_str(), &err.details["scope"]),
        ("PROJECT_READ_ONLY", &serde_json::json!(one))
    );
    let err: CoreError = f
        .set_branch(BranchSet {
            tx_id: "ren".into(),
            author: "test".into(),
            branch: one.clone(),
            name: Some("renamed".into()),
            archived: None,
            dry_run: false,
            args_hash: None,
            expect_head: None,
        })
        .unwrap_err()
        .into();
    assert_eq!(err.details["reason"], "CHAIN_FORK", "{err:?}");
    // A dry run is never refused.
    let t = tx(&f, "dry", one, vec![insert(1, &a1)]);
    assert!(f.plan_commit_at_generation(t, None).is_ok());

    // Recovery's manual procedure names the forked branch, and only its files.
    let rep = f
        .recover(fin_store::RecoverReq {
            tx_id: "rec".into(),
            author: "rec".into(),
            create: None,
            import_dir: None,
            dismiss: None,
            dry_run: true,
        })
        .unwrap();
    let manual = rep.manual.expect("a manual procedure");
    assert!(
        manual.contains(&format!(".finisher/segments/{one}/")),
        "{manual}"
    );
    assert!(
        manual.contains(one.as_str()) && !manual.contains("<branch>"),
        "{manual}"
    );

    // `main` and the sibling commit and export.
    on(&mut f, "m1", MAIN, vec![insert(1, &a1)]);
    on(&mut f, "s1", two, vec![insert(1, &a1)]);
    assert_eq!(export(&mut f), 2, "main and two");
    drop(e);
}

/// Precedence (spec 4 §4.9.3): the project's reason, else the subtree's, else the lease's. The
/// lease's reason is a branch's (U2 stage 3 Task 8): never the project's, and in
/// `branches[].readOnly` under the subtree's.
#[test]
fn a_writes_reason_is_the_projects_then_its_subtrees_then_the_leases() {
    let Setup { e, mut f, br, .. } = setup(true);
    let [one, two, _] = &br;
    f.import().unwrap();
    let a1 = a1(&f);
    // The lease lost: the subtree's reason still outranks it; elsewhere the lease answers.
    f.set_test_lease(1, false);
    assert_eq!(f.read_only(), None, "a lease reason is no project reason");
    let lease = f.read_only_for(MAIN).expect("a lease reason");
    assert_eq!(lease, ReadOnlyReason::LeaseLost);
    assert_eq!(f.read_only_for(one), Some(ReadOnlyReason::ChainFork));
    assert_eq!(f.read_only_for(two), Some(lease));
    let rows: std::collections::BTreeMap<String, Option<BranchReadOnly>> = f
        .status()
        .branches
        .into_iter()
        .map(|b| (b.branch, b.read_only))
        .collect();
    assert_eq!(rows[one.as_str()], ro(ReadOnlyReason::ChainFork, one));
    assert_eq!(rows[two.as_str()], ro(lease, two), "{rows:?}");
    assert_eq!(rows[MAIN], ro(lease, MAIN), "{rows:?}");
    let err = refused(&mut f, "w1", one, vec![insert(1, &a1)]);
    assert_eq!(err.details["reason"], "CHAIN_FORK", "{err:?}");
    let err = refused(&mut f, "w2", two, vec![insert(1, &a1)]);
    assert_eq!(err.details["reason"], serde_json::json!(lease), "{err:?}");
    f.set_test_lease(1, true);

    // A copy of a lease file stays project-wide (owner review fix 5): it outranks the subtree.
    let lease_copy = e
        .dir
        .join(".finisher")
        .join("lease (Bob's conflicted copy).json");
    fs::write(&lease_copy, b"{}").unwrap();
    f.import().unwrap();
    assert_eq!(f.read_only(), Some(ReadOnlyReason::ConflictCopy));
    for b in [MAIN, one, two] {
        assert_eq!(
            f.read_only_for(b),
            Some(ReadOnlyReason::ConflictCopy),
            "{b}"
        );
    }
    let err = refused(&mut f, "w3", one, vec![insert(1, &a1)]);
    assert_eq!(err.details["reason"], "CONFLICT_COPY", "{err:?}");
    assert!(err.details.get("scope").is_none(), "{err:?}");
    fs::remove_file(&lease_copy).unwrap();
    f.import().unwrap();
    assert_eq!(f.read_only(), None);
}

/// A segment of `dir`, the first by name.
fn first_segment(dir: &Path) -> PathBuf {
    let mut all: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    all.sort();
    all.remove(0)
}

/// `name` with a Dropbox marker before its extension.
fn dropbox(name: &str) -> String {
    let (stem, ext) = name.split_once('.').unwrap();
    format!("{stem} (Bob's conflicted copy 2026-11-25).{ext}")
}

#[test]
fn a_conflict_copy_of_a_branch_file_scopes_to_its_subtree() {
    let Setup {
        e,
        mut c,
        mut f,
        br,
    } = setup(false);
    let [one, two, three] = &br;
    let a1 = a1(&c);
    on(&mut c, "y", two, vec![insert(0, &a1)]);
    export(&mut c);
    f.import().unwrap();
    let segs = e.dir.join(".finisher").join("segments");
    let seg = first_segment(&segs.join(two));
    let name = seg.file_name().unwrap().to_str().unwrap().to_string();

    // A copy of a segment of `two`.
    let copy = segs.join(two).join(dropbox(&name));
    fs::copy(&seg, &copy).unwrap();
    f.import().unwrap();
    let cc = ReadOnlyReason::ConflictCopy;
    assert_eq!(f.read_only(), None);
    assert_eq!(
        scoped(&f),
        [
            (MAIN.to_string(), None),
            (one.clone(), None),
            (two.clone(), ro(cc, two)),
            (three.clone(), None),
        ]
    );
    on(&mut f, "m1", MAIN, vec![insert(1, &a1)]);
    on(&mut f, "o1", one, vec![insert(1, &a1)]);
    let err = refused(&mut f, "t1", two, vec![insert(1, &a1)]);
    assert_eq!(err.details["reason"], "CONFLICT_COPY", "{err:?}");
    assert_eq!(err.details["scope"], two.as_str());
    assert_eq!(export(&mut f), 2, "main and one");
    fs::remove_file(&copy).unwrap();

    // A copy of the branch directory of `one`: `one` and `three`.
    let dir_copy = segs.join(format!("{one} (Bob's conflicted copy 2026-11-25)"));
    fs::create_dir(&dir_copy).unwrap();
    fs::copy(&seg, dir_copy.join(&name)).unwrap();
    f.import().unwrap();
    assert_eq!(f.read_only(), None);
    assert_eq!(
        scoped(&f),
        [
            (MAIN.to_string(), None),
            (one.clone(), ro(cc, one)),
            (two.clone(), None),
            (three.clone(), ro(cc, one)),
        ]
    );
    fs::remove_dir_all(&dir_copy).unwrap();

    // A copy of a snapshot of `two` (by its name alone).
    let snaps = e.dir.join(".finisher").join("snapshots").join(two);
    fs::create_dir_all(&snaps).unwrap();
    let snap = fin_store::names::SnapName::new(3, "0123456789ab").unwrap();
    fs::write(snaps.join(dropbox(&snap.to_string())), b"not a snapshot").unwrap();
    f.import().unwrap();
    assert_eq!(f.read_only(), None);
    assert_eq!(f.branch_read_only(two), ro(cc, two));
    assert_eq!(f.branch_read_only(one), None);
    fs::remove_dir_all(&snaps).unwrap();
    f.import().unwrap();
    assert!(scoped(&f).iter().all(|s| s.1.is_none()));

    // A Finisher file under a name not its own stays project-wide.
    let stray = segs.join(two).join("notes.txt");
    fs::copy(&seg, &stray).unwrap();
    f.import().unwrap();
    assert_eq!(f.read_only(), Some(ReadOnlyReason::ConflictCopy));
    assert!(scoped(&f).iter().all(|s| s.1.is_none()));
}

/// Conflict copies of per-device files under `devices/` (claims, claim sets) are listed only
/// (spec 4 §4.9.2): each device writes its own, so nothing goes read-only.
#[test]
fn a_conflict_copy_of_a_device_file_is_listed_only() {
    let Setup { e, mut f, br, .. } = setup(false);
    let a1 = a1(&f);
    let devices = e.dir.join(".finisher").join("devices");
    let claim = first_segment(&devices);
    let name = claim.file_name().unwrap().to_str().unwrap().to_string();
    assert!(
        fin_store::names::ClaimName::parse(&name).is_some(),
        "{name}"
    );
    let set = fin_store::names::ClaimSetName::new().to_string();
    let copies = [devices.join(dropbox(&name)), devices.join(dropbox(&set))];
    fs::copy(&claim, &copies[0]).unwrap();
    fs::write(&copies[1], b"{}").unwrap();
    let r = f.import().unwrap();
    for c in &copies {
        let listed = r
            .foreign
            .iter()
            .any(|x| x.path.file_name() == c.file_name() && x.conflict_copy.is_some());
        assert!(listed, "{c:?} in {:?}", r.foreign);
    }
    assert_eq!(f.read_only(), None);
    assert!(scoped(&f).iter().all(|s| s.1.is_none()));
    on(&mut f, "w", &br[0], vec![insert(1, &a1)]);
}

/// `main`'s subtree is the whole project: a conflict copy of a `main` file is the project's
/// reason too (`read_only`, `status.readOnly`), and the import reports which branches' scope
/// changed.
#[test]
fn mains_subtree_reason_is_the_projects() {
    let Setup { e, mut f, br, .. } = setup(false);
    let segs = e.dir.join(".finisher").join("segments");
    let seg = first_segment(&segs.join(MAIN));
    let name = seg.file_name().unwrap().to_str().unwrap().to_string();
    let copy = segs.join(MAIN).join(dropbox(&name));
    fs::copy(&seg, &copy).unwrap();
    let _ = f.take_events();
    f.import().unwrap();
    let cc = ReadOnlyReason::ConflictCopy;
    assert_eq!(f.read_only(), Some(cc));
    assert_eq!(f.status().read_only.map(|r| r.reason), Some(cc));
    let mut all: Vec<String> = br.to_vec();
    all.push(MAIN.to_string());
    all.sort();
    assert_eq!(scope_events(&mut f), [all.clone()]);
    fs::remove_file(&copy).unwrap();
    f.import().unwrap();
    assert_eq!(f.read_only(), None);
    assert_eq!(f.status().read_only, None);
    assert_eq!(scope_events(&mut f), [all]);
    f.import().unwrap();
    assert!(scope_events(&mut f).is_empty(), "only on a change");
}

/// The `ReadOnlyChanged` events queued since the last call, each its branches (sorted).
fn scope_events(s: &mut Store) -> Vec<Vec<String>> {
    s.take_events()
        .into_iter()
        .filter_map(|e| match e {
            fin_store::StoreEvent::ReadOnlyChanged { branches } => Some(branches),
            _ => None,
        })
        .collect()
}
