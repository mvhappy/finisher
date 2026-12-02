//! No raw server id in the folder (U2 stage 2, spec 4 §4.9.2 "Privacy"): segment, snapshot,
//! pack and manifest writers are the per-project device hash, and so is the `<dev8>` of a
//! `recovered-*` name. Import's "exported by this server" test compares device hashes, of
//! every server id this database has known (`meta serverIds`), so a renewal keeps its own.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_core::{Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::lease::LeaseState;
use fin_store::{BranchCreate, MAIN, RecoverReq, RecoverSel, Store, db_path};
use integration_support::{asset, insert, settle, tables};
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

/// A server id renewed in place (`fin server reset-id`; `otherInstance` likewise) keeps the
/// segments it wrote before as its own (`meta serverIds` → their device hashes): after a
/// rebuild, the segments the old id wrote are `exported`, not `imported`. A copy's renewal
/// does not ([`a_copy_starts_as_a_new_device`]).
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
    // The id is renewed at the next open (reset in place).
    fin_store::server_id::mark_reset(&e.data("a")).unwrap();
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

/// How server data `a`'s id is renewed (spec 4 §4.9.2 "Privacy", as built): `Copy`, the whole
/// server data copied to `b` and opened there (`otherDirectory`, a copy-class renewal), or
/// `Reset` in place (`fin server reset-id`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Renewal {
    Copy,
    Reset,
}

/// Renews closed server data `data("a")`'s id `how`; the server data to open next.
fn renew(data: impl Fn(&str) -> PathBuf, how: Renewal) -> PathBuf {
    match how {
        Renewal::Copy => {
            integration_support::copy_dir(&data("a"), &data("b"));
            data("b")
        }
        Renewal::Reset => {
            fin_store::server_id::mark_reset(&data("a")).unwrap();
            data("a")
        }
    }
}

fn meta(s: &Store, key: &str) -> Option<String> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

fn segment_states(s: &Store) -> Vec<String> {
    Connection::open(s.db_path())
        .unwrap()
        .prepare("SELECT state FROM segments")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// Model-owner review of U2 stage 2, change 3 (§4.9.1 option B): a copy-class renewal drops
/// the past server ids, so the copy starts as a new device. Its `meta serverIds` holds only
/// the new id, a rebuild takes the segments from before the copy as `imported`, and when the
/// line its old id exported is set aside, the rewind names the writer `folder`, not `local`.
/// A reset keeps them (`exported`, `local`) as before.
#[test]
fn a_copy_starts_as_a_new_device() {
    for how in [Renewal::Copy, Renewal::Reset] {
        let e = env();
        let mut a =
            Store::create(&e.data("a"), &e.dir, "Demo", Rational::from_int(30), None).unwrap();
        a.set_test_lease(2, true);
        on(&mut a, "t0", MAIN, vec![asset("/m/0.mov")]);
        export(&mut a);
        // W, a winner that never sees t1: its seq 2 (epoch 5) beats t1's (epoch 2).
        let mut w = copy_of(&e, &a, "w", 5);
        ins(&mut a, "t1", MAIN, 0);
        export(&mut a);
        let old = a.server_id().to_string();
        a.close().unwrap();

        let mut b = Store::open(&renew(|n| e.data(n), how), &e.dir).unwrap();
        let new = b.server_id().to_string();
        assert_ne!(new, old, "{how:?}: renewed");
        let ids: Vec<String> = serde_json::from_str(&meta(&b, "serverIds").unwrap()).unwrap();
        let want = match how {
            Renewal::Copy => vec![new.clone()],
            Renewal::Reset => vec![old.clone(), new.clone()],
        };
        assert_eq!(ids, want, "{how:?}");
        b.set_test_lease(3, true);
        b.rebuild().unwrap();
        b.set_test_lease(3, true);
        let states = segment_states(&b);
        let mine = match how {
            Renewal::Copy => "imported",
            Renewal::Reset => "exported",
        };
        assert!(
            states.len() >= 2 && states.iter().all(|s| s == mine),
            "{how:?}: t0 and t1 {mine}: {states:?}"
        );

        // W's line wins (its epoch backed by a claim): t1, which the old id exported, is
        // rewound (rewind.rs (c)).
        ins(&mut w, "win", MAIN, 1);
        export(&mut w);
        let claim = e
            .dir
            .join(".finisher")
            .join("leases")
            .join("main.claim-00000005");
        fs::write(&claim, w.device_hash_for_test()).unwrap();
        w.close().unwrap();
        b.import().unwrap();
        let (origin, reason): (String, String) = Connection::open(b.db_path())
            .unwrap()
            .query_row(
                "SELECT origin, reason FROM quarantine WHERE current = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(reason, "SUPERSEDED", "{how:?}");
        let rewinds: serde_json::Value =
            serde_json::from_str(&meta(&b, "rewinds.main").unwrap()).unwrap();
        let own = rewinds[0]["own"].as_u64().unwrap();
        match how {
            Renewal::Copy => assert_eq!((origin.as_str(), own), ("folder", 0)),
            Renewal::Reset => assert_eq!((origin.as_str(), own), ("local", 1)),
        }
    }
}

/// Change 3, the ordering wait: with the lease files gone (`leases/`, the probes), a copy opened on the folder takes
/// the segments its source wrote as another writer's, so it waits out the directory-cache
/// window (`CATCHING_UP`) before writing; a reset server data takes them as its own and does
/// not wait.
#[test]
fn a_copy_waits_for_its_sources_files() {
    use fin_store::ReadOnlyReason;
    use integration_support::commit;
    for how in [Renewal::Copy, Renewal::Reset] {
        let e = integration_support::env();
        let mut a = e.create("a");
        commit(&mut a, "t1", vec![asset("/m/a.mov")]);
        e.flush(&mut a);
        a.close().unwrap();
        fs::remove_dir_all(e.dir.join(".finisher").join("leases")).unwrap();
        for f in fs::read_dir(e.dir.join(".finisher")).unwrap() {
            let p = f.unwrap().path();
            if p.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("lease.")
            {
                fs::remove_file(p).unwrap();
            }
        }
        renew(|n| e.data(n), how);
        let mut b = e.open(if how == Renewal::Copy { "b" } else { "a" });
        // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
        b.acquire_for_test(fin_store::MAIN);
        let wait = match how {
            Renewal::Copy => Some(ReadOnlyReason::CatchingUp),
            Renewal::Reset => None,
        };
        assert_eq!(b.read_only_for(fin_store::MAIN), wait, "{how:?}");
        e.advance(10);
        e.poll(&mut b);
        assert_eq!(b.read_only_for(fin_store::MAIN), None, "{how:?}: caught up");
    }
}

/// The whole-folder scan (U2 stage 3 Task 14, spec 4 §4.9.2 "Privacy", deferred from stage 2):
/// after a session with real leases (no test lease), branches, a stale takeover, compaction
/// and a clean close, no raw server id is in any byte or any name under the folder: lease
/// records, claims, beats, probes, devices, segments, snapshots and manifests. Every lease
/// record and beat names its writer by device hash.
#[test]
fn no_raw_server_id_in_any_folder_byte_or_name_after_a_leased_session() {
    use integration_support::{commit, held_epoch};
    let e = integration_support::env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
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
    for i in 0..6 {
        ins(&mut a, &format!("m{i}"), MAIN, 0);
    }
    ins(&mut a, "s1", &side, 0);
    e.flush(&mut a);
    let (id_a, hash_a) = (a.server_id().to_string(), a.device_hash_for_test());

    // B follows, then takes over once A stops without a clean close.
    let mut b = e.open("b");
    // B's first attempt (a write's) starts its observations of A's beat (Task 6: on demand).
    b.acquire_for_test(MAIN);
    drop(a);
    e.advance(46);
    e.poll_try(&mut b);
    e.advance(5);
    e.poll_try(&mut b);
    assert_eq!(held_epoch(&b), Some(2), "taken over");
    // Stepped from here on (#990): B's table beats and idle-releases on the fake clock, not
    // whenever its thread runs.
    e.advance_stepped(&tables(&[&b]), 10);
    e.poll(&mut b);
    assert_eq!(b.read_only(), None, "caught up");
    for i in 0..6 {
        ins(&mut b, &format!("n{i}"), MAIN, 0);
    }
    // A's lease on `side` is its own (Task 6): B takes it over too.
    e.take_branch(&mut b, &side);
    ins(&mut b, "s2", &side, 0);
    e.flush(&mut b);
    // An idle release due now (`main`'s, idle while B took `side`) has run before the
    // compaction looks at its leases: one still pending would release `main` under the run,
    // which then skips (#990).
    settle(&tables(&[&b]));
    b.compact(true).unwrap();
    e.flush(&mut b);
    let compaction = files(&e.dir.join(".finisher/compaction"));
    assert!(!compaction.is_empty(), "the compaction wrote nothing");
    let (id_b, hash_b) = (b.server_id().to_string(), b.device_hash_for_test());
    b.close().unwrap();

    let n = assert_whole_folder_private(&e.dir, &[&id_a, &id_b], &[&hash_a, &hash_b]);
    assert!(
        n.records >= 1 && n.beats >= 1 && n.claims >= 1 && n.probes >= 1,
        "{n:?}"
    );
}

/// Every directory under `dir`, recursively (empty ones included).
fn dirs(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(dirs(&p));
            out.push(p);
        }
    }
    out
}

/// What [`assert_whole_folder_private`] read.
#[derive(Debug, Default)]
struct LeaseFiles {
    records: usize,
    released: usize,
    beats: usize,
    claims: usize,
    probes: usize,
}

/// No server id of `ids` (whole, or its random part, in either case) in any byte or name of
/// any file under `dir` (`.finisher/` and the user's own files alike), lease files included,
/// nor in the name of any directory (an empty one included);
/// every lease record (its `serverId`, `holder` and `relayFor`), beat, claim and probe names one
/// of `hashes`.
fn assert_whole_folder_private(dir: &Path, ids: &[&str], hashes: &[&str]) -> LeaseFiles {
    use fin_store::lease::{beat, names, record};
    let dot = dir.join(".finisher");
    let all = files(dir);
    let leases = dot.join(names::LEASES_DIR);
    assert!(
        all.iter().any(|p| p.starts_with(&leases)),
        "the session wrote lease files: {all:?}"
    );
    for f in &all {
        let bytes = fs::read(f).unwrap();
        let rel = f
            .strip_prefix(dir)
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        // A ULID's last 16 characters are its random part: a truncated id is caught too.
        for id in ids {
            for part in [*id, &id[id.len() - 16..]] {
                for form in [part.to_lowercase(), part.to_uppercase()] {
                    assert!(
                        !contains(&bytes, form.as_bytes()),
                        "{rel} holds server id {id} ({form})"
                    );
                }
                assert!(
                    !rel.contains(&part.to_lowercase()),
                    "{rel} names server id {id}"
                );
            }
        }
    }
    for d in dirs(dir) {
        let rel = d
            .strip_prefix(dir)
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        for id in ids {
            for part in [*id, &id[id.len() - 16..]] {
                assert!(
                    !rel.contains(&part.to_lowercase()),
                    "{rel}/ names server id {id}"
                );
            }
        }
    }
    let mut n = LeaseFiles::default();
    for f in fs::read_dir(&leases).unwrap() {
        let p = f.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(&p).unwrap();
        if name.ends_with(".json") {
            let rec = record::decode_branch(&bytes).expect("a v4 record");
            for who in [
                Some(&rec.server_id),
                Some(&rec.holder),
                rec.relay_for.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                assert!(hashes.contains(&who.as_str()), "{name}: {who}");
            }
            n.records += 1;
            n.released += usize::from(rec.released);
        } else if name.ends_with(".beat") {
            let bt = beat::decode(&bytes).expect("a v1 beat");
            assert!(
                hashes.contains(&bt.server_id.as_str()),
                "{name}: {}",
                bt.server_id
            );
            assert!(hashes.iter().any(|h| name.starts_with(h)), "{name}");
            n.beats += 1;
        } else if name.contains(".claim-") {
            let who = String::from_utf8(bytes).unwrap();
            assert!(hashes.contains(&who.as_str()), "{name}: {who}");
            n.claims += 1;
        }
    }
    for f in fs::read_dir(&dot).unwrap() {
        let name = f.unwrap().file_name().to_string_lossy().into_owned();
        if let Some(who) = names::parse_probe(&name) {
            assert!(hashes.contains(&who), "{name}");
            n.probes += 1;
        }
    }
    n
}

/// The whole-folder scan with stage 3's per-branch leases (U2 stage 3 Task 14, spec 4 §4.9.2
/// "Privacy", §4.9.3): two servers hold different branches at once, each with its own record,
/// claims and beat; a branch is idle-released (its record left released); a stopped server's
/// branch is taken over; the taker compacts and closes cleanly. No raw server id is in any byte
/// or name under the folder, and every record, beat, claim and probe names a device hash.
#[test]
fn no_raw_server_id_in_any_folder_byte_or_name_after_idle_releases_and_branch_leases() {
    use integration_support::{bind_main, commit};
    let e = integration_support::env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    let branch = |s: &mut Store, tx: &str, name: &str| {
        s.create_branch(BranchCreate {
            tx_id: tx.into(),
            author: "test".into(),
            name: Some(name.into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id
    };
    let side = branch(&mut a, "b1", "side");
    for i in 0..4 {
        ins(&mut a, &format!("m{i}"), MAIN, 0);
    }
    ins(&mut a, "s1", &side, 0);
    e.flush(&mut a);
    let (id_a, hash_a) = (a.server_id().to_string(), a.device_hash_for_test());

    // B opens beside A and writes a branch of its own: two holders of different branches.
    let mut b = e.open("b");
    e.poll(&mut b);
    let own = branch(&mut b, "c1", "own");
    ins(&mut b, "o1", &own, 0);
    e.flush(&mut b);
    e.flush(&mut a);
    let held = |s: &Store, br: &str| matches!(s.lease_state_of(br), LeaseState::Held { .. });
    assert!(
        held(&a, MAIN) && held(&a, &side) && held(&b, &own),
        "both hold"
    );
    assert!(!held(&b, MAIN) && !held(&a, &own));

    // Idle release: past the window with everything exported, A lets `side` go (its record
    // stays, released) while `main` is bound; B lets its own branch go.
    let bound = bind_main(&a);
    e.advance_stepped(&tables(&[&a, &b]), 35);
    e.poll(&mut a);
    e.poll(&mut b);
    assert!(!held(&a, &side) && !held(&b, &own), "idle-released");
    assert!(held(&a, MAIN), "bound");
    // The idle release left `side`'s record in place, released, naming A by its device hash.
    let rec = |br: &str| {
        let p = e
            .dir
            .join(".finisher")
            .join(fin_store::lease::names::LEASES_DIR);
        let bytes = fs::read(p.join(fin_store::lease::names::branch_record(br))).unwrap();
        fin_store::lease::record::decode_branch(&bytes).expect("a v4 record")
    };
    let side_rec = rec(&side);
    assert!(side_rec.released, "{side_rec:?}");
    assert_eq!(
        (side_rec.server_id.as_str(), side_rec.holder.as_str()),
        (hash_a.as_str(), hash_a.as_str())
    );
    assert!(rec(&own).released);
    drop(bound);

    // A stops without a clean close; B takes `main` over once A's lease is stale, writes,
    // takes `side` (released) on demand, compacts and closes.
    drop(a);
    e.advance(46);
    // The first look starts the confirmation; one 5 s on confirms A stopped.
    let mut waited = 0;
    while b.takeover_branch(MAIN, true).is_err() {
        assert!(waited < 120, "{:?}", b.lease_state_of(MAIN));
        e.advance(2);
        waited += 2;
    }
    for _ in 0..3 {
        // Stepped (#990): B's new lease beats on the fake clock through the waits.
        e.advance_stepped(&tables(&[&b]), 5);
        e.poll(&mut b);
        if b.read_only_for(MAIN).is_none() {
            break;
        }
    }
    assert!(held(&b, MAIN), "taken over: {:?}", b.lease_state_of(MAIN));
    integration_support::catch_up(&mut b);
    ins(&mut b, "n1", MAIN, 0);
    e.take_branch(&mut b, &side);
    ins(&mut b, "s2", &side, 0);
    e.flush(&mut b);
    // An idle release due now (`main`'s, idle while B took `side`) has run before the
    // compaction looks at its leases: one still pending would release `main` under the run,
    // which then skips (#990).
    settle(&tables(&[&b]));
    b.compact(true).unwrap();
    e.flush(&mut b);
    assert!(
        !files(&e.dir.join(".finisher/compaction")).is_empty(),
        "the compaction wrote nothing"
    );
    let (id_b, hash_b) = (b.server_id().to_string(), b.device_hash_for_test());
    b.close().unwrap();

    let n = assert_whole_folder_private(&e.dir, &[&id_a, &id_b], &[&hash_a, &hash_b]);
    assert!(
        n.records >= 3 && n.released >= 1 && n.beats >= 2 && n.claims >= 2 && n.probes >= 2,
        "{n:?}"
    );
}
