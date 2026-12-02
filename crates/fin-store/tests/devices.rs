//! Devices, claims and namespaced counters (spec 4 §4.9.1, stage 1): the first claim, the
//! namespace rebuilt from the folder, the collision rule, twins, and counters per namespace.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::ids::device_tag;
use fin_store::devices::{Claim, device_hash};
use fin_store::names::ClaimName;
use fin_store::{BranchCreate, MAIN, Store};
use integration_support::*;

fn devices(dir: &Path) -> PathBuf {
    dir.join(".finisher").join("devices")
}

fn claim_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(devices(dir))
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Writes a claim file as another device would.
fn plant(dir: &Path, claim: &Claim) {
    fs::create_dir_all(devices(dir)).unwrap();
    let name = ClaimName::new(&claim.device[..12], claim.n).unwrap();
    fs::write(
        devices(dir).join(name.to_string()),
        serde_json::to_vec(claim).unwrap(),
    )
    .unwrap();
}

fn tag(s: &Store, n: u32) -> String {
    device_tag(s.project_id(), s.server_id(), n)
}

fn me(s: &Store) -> String {
    device_hash(s.project_id(), s.server_id())
}

/// A device hash above or below `of` (hex compare).
fn other_hash(of: &str, above: bool) -> String {
    let c = if above { 'f' } else { '0' };
    let h: String = std::iter::repeat_n(c, 64).collect();
    assert_ne!(h, of);
    h
}

#[test]
fn claim_names_are_strict() {
    let n = ClaimName::new("0123456789ab", 3).unwrap();
    assert_eq!(n.to_string(), "0123456789ab-0003.json");
    assert_eq!(ClaimName::parse("0123456789ab-0003.json"), Some(n));
    assert_eq!(
        ClaimName::parse("0123456789ab-12345.json").map(|c| c.n()),
        Some(12345)
    );
    for bad in [
        "0123456789ab-003.json",
        "0123456789ab-00003.json",
        "0123456789AB-0003.json",
        "0123456789ab-0003 2.json",
        "0123456789a-0003.json",
        "0123456789ab-0003.json.tmp",
    ] {
        assert_eq!(ClaimName::parse(bad), None, "{bad}");
    }
}

/// Readers never claim; the first write claims namespace 0, and every minted id carries its
/// tag. Counters start past the genesis ids.
#[test]
fn the_first_write_claims_and_ids_carry_the_tag() {
    let e = env();
    let mut a = e.create("a");
    assert!(claim_files(&e.dir).is_empty(), "creating claims nothing");
    let t = tag(&a, 0);
    let c = commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    assert_eq!(c.bindings["$a"], format!("a1_{t}"));
    let c = commit(&mut a, "x2", vec![insert(0, &format!("a1_{t}"))]);
    assert_eq!(c.bindings["$c"], format!("c1_{t}"));
    assert_eq!(
        claim_files(&e.dir),
        [ClaimName::new(&me(&a)[..12], 0).unwrap().to_string()]
    );
    let claim: Claim =
        serde_json::from_slice(&fs::read(devices(&e.dir).join(&claim_files(&e.dir)[0])).unwrap())
            .unwrap();
    assert_eq!(
        (claim.device.as_str(), claim.n, claim.tag.as_str()),
        (me(&a).as_str(), 0, t.as_str())
    );
    assert_eq!(a.namespace(), Some((0, t.clone())));
    // A track starts past the genesis ids `t1` and `t2`.
    let c = commit(
        &mut a,
        "x3",
        vec![
            fin_core::TrackAdd {
                id: "$t".into(),
                timeline: "tl1".into(),
                kind: fin_core::TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
        ],
    );
    assert_eq!(c.bindings["$t"], format!("t3_{t}"));
}

/// The smallest `n` whose tag no listed claim holds.
#[test]
fn the_first_claim_takes_the_smallest_free_n() {
    let e = env();
    let mut a = e.create("a");
    let held = Claim {
        device: other_hash(&me(&a), false),
        n: 7,
        tag: tag(&a, 0),
        nonce: "n1".into(),
    };
    plant(&e.dir, &held);
    let c = commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    assert_eq!(c.bindings["$a"], format!("a1_{}", tag(&a, 1)));
    assert_eq!(a.namespace(), Some((1, tag(&a, 1))));
    assert!(claim_files(&e.dir).contains(&ClaimName::new(&me(&a)[..12], 1).unwrap().to_string()));
}

/// The namespace and its counters come back from the folder alone: after a reopen (with
/// `meta`), and after the database is deleted and rebuilt (without).
#[test]
fn the_namespace_is_rebuilt_from_the_folder_with_and_without_meta() {
    let e = env();
    let mut a = e.create("a");
    plant(
        &e.dir,
        &Claim {
            device: other_hash(&me(&a), false),
            n: 0,
            tag: tag(&a, 0),
            nonce: "n1".into(),
        },
    );
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let t = tag(&a, 1);
    a.close().unwrap();
    // With meta.
    let mut a = e.open("a");
    let c = commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    assert_eq!(c.bindings["$a"], format!("a2_{t}"));
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    // Without: a rebuild from the folder. The planted claim now holds nothing of ours, but our
    // own claim of 1 is listed, so 1 stays current and its counters come from the log.
    fs::remove_dir_all(db.parent().unwrap()).unwrap();
    let mut a = e.open("a");
    let c = commit(&mut a, "x3", vec![asset("/m/c.mov")]);
    assert_eq!(c.bindings["$a"], format!("a3_{t}"));
    assert_eq!(a.namespace(), Some((1, t)));
}

/// `meta` ahead of the listing (a directory cache that does not show the claim yet): the
/// claim is written again by name.
#[test]
fn a_missing_claim_is_written_again_by_name() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let name = claim_files(&e.dir)[0].clone();
    a.close().unwrap();
    fs::remove_file(devices(&e.dir).join(&name)).unwrap();
    let mut a = e.open("a");
    commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    assert_eq!(claim_files(&e.dir), [name]);
}

fn collide(above: bool) {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let theirs = other_hash(&me(&a), above);
    plant(
        &e.dir,
        &Claim {
            device: theirs.clone(),
            n: 3,
            tag: tag(&a, 0),
            nonce: "n1".into(),
        },
    );
    a.close().unwrap();
    let mut a = e.open("a");
    // A plan after reopening takes the namespace the write will move to (review, 2026-11-21).
    let plan = |id: &str| fin_core::Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: 1,
        schema_version: fin_core::SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![asset("/m/b.mov")],
    };
    let planned = a.plan_commit_at_generation(plan("x2"), None).unwrap();
    let c = commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    assert_eq!(planned.bindings, c.bindings);
    // The greater device hash moves to the smallest n' > n whose tag nothing holds.
    let want = if above { 0 } else { 1 };
    assert_eq!(a.namespace().unwrap().0, want);
    assert_eq!(
        c.bindings["$a"],
        format!("a{}_{}", if above { 2 } else { 1 }, tag(&a, want))
    );
    let w = a
        .status()
        .warnings
        .into_iter()
        .find(|w| w.code == "DEVICE_TAG_COLLISION")
        .expect("DEVICE_TAG_COLLISION");
    let mut hashes = vec![me(&a), theirs];
    hashes.sort();
    assert_eq!(w.details.unwrap()["devices"], serde_json::json!(hashes));
}

#[test]
fn a_collision_moves_the_greater_device_hash() {
    collide(false);
}

#[test]
fn a_collision_leaves_the_smaller_device_hash() {
    collide(true);
}

/// Polls `s` (the clock moving) until it holds the lease.
fn take_lease(e: &Env, s: &mut Store) {
    for _ in 0..60 {
        if held_epoch(s).is_some() && s.read_only_for(MAIN).is_none() {
            return;
        }
        e.advance(2);
        e.poll(s);
        // Leases are acquired on demand (U2 stage 3 Task 6): try as a write would.
        s.acquire_for_test(fin_store::MAIN);
    }
    panic!("never took the lease: {:?}", s.lease_state());
}

/// A twin found in one project holds for every project of that server id, and for its own
/// database rebuilt: each drops its lease and refuses writes until the next open renews the
/// id (#429 review).
#[test]
fn a_twin_found_in_one_project_stops_the_others_and_a_rebuild() {
    let e = env();
    let other = e.root.join("Other");
    let mut p = Store::create_with(
        &e.data("a"),
        &other,
        "Other",
        fin_core::Rational::from_int(30),
        None,
        e.opts(),
    )
    .unwrap();
    commit(&mut p, "o1", vec![asset("/m/o.mov")]);
    // The first poll starts the export delay: o1 is due once the clock moves (review).
    e.poll(&mut p);
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let path = devices(&e.dir).join(&claim_files(&e.dir)[0]);
    let mut claim: Claim = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    claim.nonce = "twin".into();
    fs::write(&path, serde_json::to_vec(&claim).unwrap()).unwrap();
    a.close().unwrap();
    let mut a = e.open("a");
    assert_eq!(
        try_commit(&mut a, "x2", vec![asset("/m/b.mov")])
            .unwrap_err()
            .code,
        "SERVER_ID_SHARED"
    );
    // Another open under this server data renews its id before the other project, open all
    // along under the old id, looked: it still refuses (the marker is kept).
    let q = Store::create_with(
        &e.data("a"),
        &e.root.join("Third"),
        "Third",
        fin_core::Rational::from_int(30),
        None,
        e.opts(),
    )
    .unwrap();
    assert_ne!(q.server_id(), p.server_id());
    assert!(held_epoch(&p).is_some());
    // An unexported write of the other project is not exported once the marker is seen.
    let before = segments(&other).len();
    assert_eq!(
        try_commit(&mut p, "o2", vec![asset("/m/o2.mov")])
            .unwrap_err()
            .code,
        "SERVER_ID_SHARED"
    );
    e.advance(5);
    e.poll(&mut p);
    assert_eq!(held_epoch(&p), None, "{:?}", p.lease_state());
    assert_eq!(
        segments(&other).len(),
        before,
        "nothing exported after detection"
    );
    assert_eq!(
        fin_core::CoreError::from(p.set_collect(fin_store::CollectPolicy::Never).unwrap_err()).code,
        "SERVER_ID_SHARED"
    );
    // A rebuild replaces the database that recorded it: still refused.
    a.rebuild().unwrap();
    e.advance(30);
    e.poll(&mut a);
    assert_eq!(held_epoch(&a), None, "{:?}", a.lease_state());
    assert_eq!(
        try_commit(&mut a, "x3", vec![asset("/m/c.mov")])
            .unwrap_err()
            .code,
        "SERVER_ID_SHARED"
    );
}

/// A claim read back with a foreign `nonce`: two live servers share one id. The server
/// refuses every write (a retry, another commit, another kind of write) with
/// `SERVER_ID_SHARED` until the next open renews the id, and status says so.
#[test]
fn a_twin_refuses_every_write_until_reopened() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let name = claim_files(&e.dir)[0].clone();
    let path = devices(&e.dir).join(&name);
    let mut claim: Claim = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    claim.nonce = "twin".into();
    fs::write(&path, serde_json::to_vec(&claim).unwrap()).unwrap();
    a.close().unwrap();
    let mut a = e.open("a");
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    a.acquire_for_test(MAIN);
    assert!(
        held_epoch(&a).is_some(),
        "the reopened server holds the lease"
    );
    let err = try_commit(&mut a, "x2", vec![asset("/m/b.mov")]).unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
    // The server drops its lease at detection (spec 4 §4.9.1), and no poll takes it back.
    assert_eq!(held_epoch(&a), None, "{:?}", a.lease_state());
    e.advance(30);
    e.poll(&mut a);
    assert_eq!(held_epoch(&a), None, "{:?}", a.lease_state());
    let err = a
        .takeover(true)
        .map_err(fin_core::CoreError::from)
        .unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
    // Every later write is refused too, not only the one that found the twin.
    let err = try_commit(&mut a, "x2b", vec![asset("/m/b2.mov")]).unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
    let err = a
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "test".into(),
            name: Some("side".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .map_err(fin_core::CoreError::from)
        .unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
    // Nor does compaction change the folder (review, 2026-11-21).
    let skipped = a.compact(true).unwrap().skipped.unwrap_or_default();
    assert!(skipped.contains("SERVER_ID_SHARED"), "{skipped}");
    assert!(
        a.status()
            .warnings
            .iter()
            .any(|w| w.code == "SERVER_ID_SHARED")
    );
    // Another server takes the project over before the twin's next open, once the dropped
    // lease is stale (it is not released: an export past its fence must not land after).
    let mut b = e.open("b");
    take_lease(&e, &mut b);
    b.close().unwrap();
    // The next open renews the server id: a new device, with its own namespace.
    let old = a.server_id().to_string();
    a.close().unwrap();
    let mut a = e.open("a");
    assert_ne!(a.server_id(), old);
    // A new server id takes the lease like any other server: it reads the folder first.
    e.advance(10);
    e.poll(&mut a);
    let c = commit(&mut a, "x3", vec![asset("/m/c.mov")]);
    assert_eq!(c.bindings["$a"], format!("a1_{}", tag(&a, 0)));
    assert!(
        !a.status()
            .warnings
            .iter()
            .any(|w| w.code == "SERVER_ID_SHARED")
    );
}

/// More than 64 files in `devices/`: compaction folds them into one claim set, and after the
/// grace period deletes the folded claims. A device whose claim was folded still finds its
/// namespace in the set.
#[test]
fn claim_sets_fold_and_a_returning_device_finds_its_namespace() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let t = tag(&a, 0);
    for i in 0..70u32 {
        let device = format!("{:012x}{}", u64::from(i) + 1, "0".repeat(52));
        plant(
            &e.dir,
            &Claim {
                device,
                n: 0,
                tag: format!("{i:04}"),
                nonce: format!("n{i}"),
            },
        );
    }
    a.set_compaction_grace_for_test(std::time::Duration::from_secs(5));
    a.compact(false).unwrap();
    let sets = |dir: &Path| {
        claim_files(dir)
            .into_iter()
            .filter(|n| n.starts_with("set-"))
            .count()
    };
    assert_eq!(sets(&e.dir), 1, "{:?}", claim_files(&e.dir));
    assert_eq!(claim_files(&e.dir).len(), 72);
    // The grace period starts when a run sees the set; after it, the claims go.
    a.compact(false).unwrap();
    e.advance(6);
    a.compact(false).unwrap();
    assert_eq!(claim_files(&e.dir).len(), 1, "{:?}", claim_files(&e.dir));
    // The device's own claim was folded: it still mints under its namespace after a rebuild.
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    fs::remove_dir_all(db.parent().unwrap()).unwrap();
    let mut a = e.open("a");
    let c = commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    assert_eq!(c.bindings["$a"], format!("a2_{t}"));
    assert_eq!(a.namespace(), Some((0, t)));
    // The rebuilt database adopted the folded claim's nonce: no claim file beside the set
    // (review, 2026-11-21).
    assert_eq!(claim_files(&e.dir).len(), 1, "{:?}", claim_files(&e.dir));
    // A folded claim with another nonce than the database's is a twin, as a claim file is.
    let set = devices(&e.dir).join(&claim_files(&e.dir)[0]);
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&set).unwrap()).unwrap();
    for c in v["claims"].as_array_mut().unwrap() {
        if c["device"] == me(&a) {
            c["nonce"] = "twin".into();
        }
    }
    fs::write(&set, serde_json::to_vec(&v).unwrap()).unwrap();
    a.close().unwrap();
    let mut a = e.open("a");
    let err = try_commit(&mut a, "x3", vec![asset("/m/c.mov")]).unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
}

/// Writes claim set `claims` (or `raw` bytes) as compaction would, and returns its path.
fn plant_set(dir: &Path, claims: &[Claim], raw: Option<&[u8]>) -> PathBuf {
    fs::create_dir_all(devices(dir)).unwrap();
    let path = devices(dir).join(fin_store::names::ClaimSetName::new().to_string());
    let bytes = match raw {
        Some(b) => b.to_vec(),
        None => serde_json::to_vec(&fin_store::devices::ClaimSet {
            claims: claims.to_vec(),
        })
        .unwrap(),
    };
    fs::write(&path, bytes).unwrap();
    path
}

/// A claim set that cannot be read may hold this device's folded claim with a twin's nonce:
/// with the claim file gone, the claim fails (`IO_ERROR`, nothing written) rather than
/// write the claim again with the cached nonce (#431). Once readable, the twin is found.
#[cfg(unix)]
#[test]
fn a_folded_claim_in_an_unreadable_set_fails_the_claim() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    let name = claim_files(&e.dir)[0].clone();
    let file = devices(&e.dir).join(&name);
    let mut claim: Claim = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    claim.nonce = "twin".into();
    let set = plant_set(&e.dir, &[claim], None);
    fs::remove_file(&file).unwrap();
    fs::set_permissions(&set, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&set).is_ok() {
        return; // run as root: permissions do not stop a read
    }
    a.close().unwrap();
    let mut a = e.open("a");
    let err = try_commit(&mut a, "x2", vec![asset("/m/b.mov")]).unwrap_err();
    assert_eq!(err.code, "IO_ERROR", "{err:?}");
    assert!(!claim_files(&e.dir).contains(&name), "no claim written");
    fs::set_permissions(&set, fs::Permissions::from_mode(0o644)).unwrap();
    let err = try_commit(&mut a, "x2", vec![asset("/m/b.mov")]).unwrap_err();
    assert_eq!(err.code, "SERVER_ID_SHARED", "{err:?}");
}

/// A first claim picks the smallest free `n` from every claim set: a set that does not
/// decode fails it (`IO_ERROR`) rather than risk a tag a folded claim holds (#431).
#[test]
fn a_corrupt_set_fails_a_first_claim() {
    let e = env();
    let mut a = e.create("a");
    let set = plant_set(&e.dir, &[], Some(b"{\"claims\": [tor"));
    let err = try_commit(&mut a, "x1", vec![asset("/m/a.mov")]).unwrap_err();
    assert_eq!(err.code, "IO_ERROR", "{err:?}");
    assert!(claim_files(&e.dir).iter().all(|n| n.starts_with("set-")));
    fs::remove_file(&set).unwrap();
    let c = commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    assert_eq!(c.bindings["$a"], format!("a1_{}", tag(&a, 0)));
}

/// A device keeping its namespace, with its claim file in place, does not depend on the
/// sets: a corrupt one does not stop it.
#[test]
fn a_device_with_its_claim_file_ignores_a_corrupt_set() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    plant_set(&e.dir, &[], Some(b"not json"));
    a.close().unwrap();
    let mut a = e.open("a");
    let c = commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    assert_eq!(c.bindings["$a"], format!("a2_{}", tag(&a, 0)));
}

/// A claim set that has failed to decode for a full grace period is retired (#522, owner
/// decision 2026-11-23): compaction writes a fresh set of every readable claim, then renames
/// the corrupt one to `set-<ulid>.json.corrupt`, so first claims work again. A set that
/// decodes again before the period ends is kept.
#[test]
fn a_corrupt_set_is_retired_after_a_grace_period() {
    let e = env();
    let mut a = e.create("a");
    let other = Claim {
        device: other_hash(&me(&a), true),
        n: 0,
        tag: "zzzz".into(),
        nonce: "o".into(),
    };
    let readable = plant_set(&e.dir, std::slice::from_ref(&other), None);
    let bad = plant_set(&e.dir, &[], Some(b"{\"claims\": [tor"));
    let bad_name = bad.file_name().unwrap().to_string_lossy().into_owned();
    a.set_compaction_grace_for_test(std::time::Duration::from_secs(5));
    a.compact(false).unwrap();
    e.advance(3);
    // Repaired inside the period: its clock starts again when it is corrupt again.
    fs::write(&bad, b"{\"claims\": []}").unwrap();
    a.compact(false).unwrap();
    fs::write(&bad, b"{\"claims\": [tor").unwrap();
    a.compact(false).unwrap();
    e.advance(3);
    a.compact(false).unwrap();
    assert!(
        bad.exists(),
        "kept before a full period: {:?}",
        claim_files(&e.dir)
    );
    let err = try_commit(&mut a, "x1", vec![asset("/m/a.mov")]).unwrap_err();
    assert_eq!(err.code, "IO_ERROR", "{err:?}");
    e.advance(3);
    a.compact(false).unwrap();
    let files = claim_files(&e.dir);
    assert!(!bad.exists(), "{files:?}");
    assert!(files.contains(&format!("{bad_name}.corrupt")), "{files:?}");
    // The fresh set is the newest and holds every readable claim.
    let sets: Vec<&String> = files
        .iter()
        .filter(|n| n.starts_with("set-") && n.ends_with(".json"))
        .collect();
    assert_eq!(sets.len(), 2, "{files:?}");
    let newest = sets.iter().max().unwrap();
    assert_ne!(**newest, readable.file_name().unwrap().to_string_lossy());
    let fresh: fin_store::devices::ClaimSet =
        serde_json::from_slice(&fs::read(devices(&e.dir).join(newest)).unwrap()).unwrap();
    assert_eq!(fresh.claims, vec![other]);
    let c = commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    assert_eq!(c.bindings["$a"], format!("a1_{}", tag(&a, 0)));
    // Later runs leave the retired file alone.
    e.advance(6);
    a.compact(false).unwrap();
    a.compact(false).unwrap();
    assert!(claim_files(&e.dir).contains(&format!("{bad_name}.corrupt")));
}

/// The trade the retirement makes (#522): a device whose claim was only in the retired set
/// is unknown, so its tag can be claimed again; when it comes back, the collision rule moves
/// one of the two and both see `DEVICE_TAG_COLLISION`.
#[test]
fn a_tag_only_in_a_retired_set_falls_to_the_collision_rule() {
    let e = env();
    let mut a = e.create("a");
    plant_set(&e.dir, &[], Some(b"not json"));
    a.set_compaction_grace_for_test(std::time::Duration::from_secs(5));
    a.compact(false).unwrap();
    e.advance(6);
    a.compact(false).unwrap();
    // The returning device held `a`'s first tag in the retired set.
    let t = tag(&a, 0);
    let c = commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    assert_eq!(c.bindings["$a"], format!("a1_{t}"));
    plant(
        &e.dir,
        &Claim {
            device: other_hash(&me(&a), true),
            n: 0,
            tag: t,
            nonce: "back".into(),
        },
    );
    a.close().unwrap();
    let mut a = e.open("a");
    commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    assert!(
        a.status()
            .warnings
            .iter()
            .any(|w| w.code == "DEVICE_TAG_COLLISION"),
        "{:?}",
        a.status().warnings
    );
}

/// A recovery listing plans without claiming: on a device that has written nothing it works
/// and leaves `devices/` empty.
#[test]
fn a_recovery_listing_claims_nothing() {
    let e = env();
    let mut a = e.create("a");
    let r = a
        .recover(fin_store::RecoverReq {
            tx_id: "r1".into(),
            author: "test".into(),
            create: None,
            import_dir: None,
            dismiss: None,
            dry_run: false,
        })
        .unwrap();
    assert!(r.groups.is_empty());
    assert!(claim_files(&e.dir).is_empty());
}

/// A stale commit naming a bare id also gets the `didYouMean` hint (spec 4 §4.9.1).
#[test]
fn a_stale_commit_naming_a_bare_id_gets_the_hint() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "x1", vec![asset("/m/a.mov")]);
    commit(&mut a, "x2", vec![asset("/m/b.mov")]);
    let err = fin_core::CoreError::from(
        a.commit(fin_core::Tx {
            tx_id: "x3".into(),
            author: "test".into(),
            branch: fin_store::MAIN.into(),
            base_rev: 1,
            schema_version: fin_core::SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![insert(0, "a1")],
        })
        .unwrap_err(),
    );
    assert_eq!(err.code, "NOT_FOUND", "{err:?}");
    assert_eq!(err.details["didYouMean"], serde_json::json!([tg(&a, "a1")]));
}

/// A plan on a device that has not claimed mints under the namespace its claim would take,
/// so a dry run shows the ids the write then mints, also when `tag(0)` is held.
#[test]
fn a_dry_run_plans_under_the_namespace_the_claim_will_take() {
    let e = env();
    let mut a = e.create("a");
    plant(
        &e.dir,
        &Claim {
            device: other_hash(&me(&a), false),
            n: 0,
            tag: tag(&a, 0),
            nonce: "n1".into(),
        },
    );
    let req = |dry_run| fin_store::BranchCreate {
        tx_id: "b1".into(),
        author: "test".into(),
        name: Some("x".into()),
        from: fin_store::MAIN.into(),
        at: None,
        dry_run,
        args_hash: None,
    };
    let planned = a.create_branch(req(true)).unwrap().branch.id;
    assert!(claim_files(&e.dir).len() == 1, "a plan claims nothing");
    let made = a.create_branch(req(false)).unwrap().branch.id;
    assert_eq!(planned, made);
    assert_eq!(made, format!("br1_{}", tag(&a, 1)));
}

/// `plan_commit_at_generation` (`tx.commit {dryRun}`, spec 4 §4.9.7 question 10): the commit
/// as it would be made, under the namespace the claim will take, with nothing kept or claimed.
#[test]
fn a_planned_commit_names_the_ids_the_commit_mints() {
    let e = env();
    let mut a = e.create("a");
    let tx = |id: &str| fin_core::Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: fin_store::MAIN.into(),
        base_rev: 0,
        schema_version: fin_core::SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![asset("/m/a.mov")],
    };
    let planned = a.plan_commit_at_generation(tx("p1"), None).unwrap();
    assert!(claim_files(&e.dir).is_empty(), "a plan claims nothing");
    assert_eq!(a.head(MAIN), 0, "a plan commits nothing");
    assert!(
        !matches!(
            a.tx_status("p1").unwrap(),
            fin_store::TxStatus::Committed(_)
        ),
        "nor keeps its txId"
    );
    let made = a.commit(tx("p1")).unwrap();
    assert_eq!(planned.bindings, made.bindings);
    assert_eq!(planned.diff, made.diff);
    assert_eq!(made.bindings["$a"], format!("a1_{}", tag(&a, 0)));
}

/// The plan of a txId already committed answers that commit, noted `Deduped` (fin-node marks
/// the answer `deduped: true` from the note, #617); a fresh plan is noted `Planned`.
#[test]
fn a_plan_of_a_committed_tx_id_is_noted_deduped() {
    let e = env();
    let mut a = e.create("a");
    let tx = |id: &str| fin_core::Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: fin_store::MAIN.into(),
        base_rev: 0,
        schema_version: fin_core::SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![asset("/m/a.mov")],
    };
    let _ = a.plan_commit_at_generation(tx("p1"), None).unwrap();
    assert_eq!(
        a.take_write_outcome(),
        Some(fin_store::WriteOutcome::Planned)
    );
    let made = a.commit(tx("p1")).unwrap();
    let _ = a.take_write_outcome();
    let again = a.plan_commit_at_generation(tx("p1"), None).unwrap();
    assert_eq!(
        a.take_write_outcome(),
        Some(fin_store::WriteOutcome::Deduped)
    );
    assert_eq!(again.rev, made.rev);
    assert_eq!(again.bindings, made.bindings);
    // The answer fin-node sends: the commit's fields, `deduped` only when true.
    let answer = |committed, deduped| {
        serde_json::to_value(fin_store::CommitAnswer {
            committed,
            deduped,
            seen_through: None,
        })
        .unwrap()
    };
    let marked = answer(again, true);
    assert_eq!(marked["deduped"], true);
    assert_eq!(marked["rev"], made.rev);
    assert_eq!(marked["tx"]["txId"], "p1");
    let plain = answer(made.clone(), false);
    assert!(plain.get("deduped").is_none(), "{plain}");
    assert_eq!(plain, serde_json::to_value(&made).unwrap());
}
