//! Devices property (spec 4 §4.6 item 7, stage 1: ids alone; §4.9.1): 2–4 devices (stores
//! with their own server data, so their own random server ids and tags) take turns on one
//! project folder. Each makes branches and items, and merges and cherry-picks in every
//! direction, with undo, redo and reverts of the copies, through the `props_replay` script.
//! Checks:
//! - every id an edit mints carries the tag of a namespace of the device that wrote it, and
//!   no `MemIds` id reaches a record;
//! - merge, cherry-pick and revert keep literal ids: every id their ops name, and every id a
//!   non-edit record binds, was minted by an edit of the log (or is a genesis id), so no
//!   remap happened; and each merge copy and pick names and binds the ids of the record it
//!   copies, not some other minted id;
//! - no `ID_COLLISION` or `DUPLICATE_ID` (refused or quarantined) anywhere;
//! - a follower importing the folder converges (heads, index, quarantine, undo stacks);
//! - every store verifies.
//!
//! Stage 2 (§4.9.2, §4.9.4): branches are on their own logs, and devices hand branches to each
//! other with transfers (`branchSet {appender, from, at}`, through the test hook: sub-project
//! 12 writes them). Checks:
//! - no `branch` or `branchSet` record on any log but its own branch's;
//! - each branch's effective appender, as the writer and the follower keep it (`meta`
//!   `authority:<branch>`, which verify checks against the log), is its creator's device or
//!   its latest transfer's;
//! - the follower gets the folder one branch directory at a time, in a generated order (a
//!   child's before its parent's, too), and still converges.
//!
//! The forced tag collision (two devices sharing one server id) is the collision machinery's
//! case (`branch_collide`).
//!
//! Stage 3 (§4.9.3, §4.9.6): servers open at once, each holding different branches' leases,
//! in `concurrent` (`props_devices_concurrent`).
//! 32 cases by default (24 for `concurrent`); `PROPTEST_CASES` overrides.

#[path = "props_devices/concurrent.rs"]
mod concurrent;
use crate::integration_support;
use crate::props_common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::Link;
use fin_core::record::LogPos;
use fin_store::{MAIN, Store};
use integration_support as is;
use props_common::*;
use proptest::prelude::*;
use rusqlite::Connection;

#[derive(Debug, Clone)]
enum Step {
    Act(Act),
    /// Device `d` takes over the folder.
    Turn(usize),
    /// The writer hands branch `b` (an index) to device `to`'s hash.
    Transfer {
        b: usize,
        to: usize,
    },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => act().prop_map(Step::Act),
        2 => (0usize..4).prop_map(Step::Turn),
        2 => (1usize..5, 0usize..4).prop_map(|(b, to)| Step::Transfer { b, to }),
    ]
}

/// `(seq, txHash)` of `branch`'s head.
fn head_pos(s: &Store, branch: &str) -> LogPos {
    let c = Connection::open(s.db_path()).unwrap();
    let (seq, hash): (i64, String) = c
        .query_row(
            "SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            [branch],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    LogPos {
        seq: u64::try_from(seq).unwrap(),
        hash,
    }
}

/// Each branch's kept appender (`meta` `authority:<branch>`), where there is one.
fn appenders(s: &Store) -> BTreeMap<String, String> {
    let c = Connection::open(s.db_path()).unwrap();
    let mut st = c
        .prepare("SELECT key, value FROM meta WHERE key LIKE 'authority:%'")
        .unwrap();
    st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .filter_map(|(k, v)| {
            let v: serde_json::Value = serde_json::from_str(&v).unwrap();
            let a = v["appender"].as_str()?.to_string();
            Some((k["authority:".len()..].to_string(), a))
        })
        .collect()
}

/// A follower's folder `to`, made from `from` one branch directory at a time, in an order drawn
/// from `seed` (a child's directory may come before its parent's); `poll` runs after each.
fn arrive(from: &Path, to: &Path, seed: u64, mut poll: impl FnMut()) {
    fs::create_dir_all(to.join(".finisher/segments")).unwrap();
    fs::copy(
        from.join("finisher.project.json"),
        to.join("finisher.project.json"),
    )
    .unwrap();
    if from.join(".finisher/devices").exists() {
        is::copy_dir(
            &from.join(".finisher/devices"),
            &to.join(".finisher/devices"),
        );
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(from.join(".finisher/segments"))
        .unwrap()
        .map(|d| d.unwrap().path())
        .collect();
    dirs.sort();
    // Fisher–Yates with a fixed LCG: the order is the seed's.
    let mut x = seed | 1;
    for i in (1..dirs.len()).rev() {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        dirs.swap(i, usize::try_from(x >> 33).unwrap() % (i + 1));
    }
    for d in dirs {
        is::copy_dir(
            &d,
            &to.join(".finisher/segments").join(d.file_name().unwrap()),
        );
        poll();
    }
}

/// Ids of a kind (`a1_7kq3`, `c2`), not placeholders, names or keys.
fn is_id(id: &str) -> bool {
    fin_core::ID_KINDS
        .iter()
        .any(|k| fin_core::ids::parse_id(id, k.prefix()).is_some())
}

/// `(txId, kind, bindings, the ids its resolved ops name, the copied record's txId)`.
type Rec = (
    String,
    String,
    BTreeMap<String, String>,
    Vec<String>,
    Option<String>,
);

/// Every record of `s`.
fn records(s: &Store) -> Vec<Rec> {
    let conn = Connection::open(s.db_path()).unwrap();
    let mut st = conn.prepare("SELECT record_bytes FROM txs").unwrap();
    let rows: Vec<Vec<u8>> = st
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.into_iter()
        .map(|b| {
            let r = fin_core::upcast_record(serde_json::from_slice(&b).unwrap()).unwrap();
            let kind = serde_json::to_value(r.kind)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string();
            let named = r
                .resolved
                .iter()
                .flat_map(|op| op.ids())
                .filter(|id| is_id(id))
                .map(String::from)
                .collect();
            (r.tx_id, kind, r.bindings, named, r.origin)
        })
        .collect()
}

/// Waits out the ordering rule after the writer's last acquisition (U2 stage 3 Task 6: a write
/// to another device's branch takes its lease, and until Task 7 the block holds every export
/// back), so what it wrote can be exported.
fn settle(e: &is::Env, s: &mut Store) {
    for _ in 0..8 {
        if s.read_only_for(MAIN).is_none() {
            return;
        }
        e.advance(10);
        e.poll(s);
    }
}

fn quarantine(s: &Store) -> BTreeMap<String, u32> {
    s.status().quarantine.reasons
}

proptest! {
    #![proptest_config(config(32))]
    #[test]
    fn props_devices(
        devices in 2usize..5,
        mut steps in prop::collection::vec(step(), 4..16),
        order in any::<u64>(),
    ) {
        REFUSED.with(|v| v.borrow_mut().clear());
        // Every device makes a branch of its own early on, and the last one merges back.
        for d in 0..devices {
            steps.insert(2 * d, Step::Turn(d));
            steps.insert(2 * d + 1, Step::Act(Act::Branch { from: 0, at: 0 }));
        }
        // Then the first device's branch goes to the second device (both have claimed).
        steps.insert(2 * devices, Step::Transfer { b: 1, to: 1 });
        steps.push(Step::Act(Act::Merge { from: 1, into: 0, skip: true }));
        let e = is::env();
        let name = |d: usize| format!("d{d}");
        let s = setup(&e);
        // `setup` ran on server "a": it is device 0's peer, the first writer.
        let mut tags: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut writer = "a".to_string();
        let mut run = Script {
            s,
            branches: vec![MAIN.to_string()],
            n: 0,
            merges: vec![],
            kinds: Default::default(),
        };
        // txId → the server that wrote it.
        let mut by: BTreeMap<String, String> = BTreeMap::new();
        // Each device's hash once it has claimed (so it may append here), and each branch's
        // effective appender as the transfers left it.
        let mut hashes: BTreeMap<String, String> = BTreeMap::new();
        let mut owner: BTreeMap<String, String> = BTreeMap::new();
        let mut transfers = 0;
        let seen = |run: &Script, by: &mut BTreeMap<String, String>, writer: &str| {
            for (tx, ..) in records(&run.s) {
                by.entry(tx).or_insert_with(|| writer.to_string());
            }
        };
        for st in &steps {
            if run.s.namespace().is_some() {
                hashes.insert(writer.clone(), run.s.device_hash_for_test());
            }
            match st {
                Step::Act(a) => {
                    let known = run.branches.len();
                    run.step(a)?;
                    for b in &run.branches[known..] {
                        owner.insert(b.clone(), run.s.device_hash_for_test());
                    }
                }
                Step::Transfer { b, to } => {
                    let branch = run.branch(*b);
                    let Some(to) = hashes.get(&name(*to % devices)).cloned() else {
                        continue;
                    };
                    let archived = (run.s.branches(true).unwrap().into_iter())
                        .any(|v| v.id == branch && v.state == fin_core::branch::BranchState::Archived);
                    let Some(from) = owner.get(&branch).cloned() else {
                        continue;
                    };
                    if branch == MAIN || from == to || archived {
                        continue;
                    }
                    let at = head_pos(&run.s, &branch);
                    transfers += 1;
                    let link = Link::BranchSet {
                        branch_id: branch.clone(),
                        name: None,
                        archived: None,
                        recovers: None,
                        appender: Some(to.clone()),
                        from: Some(from),
                        at: Some(at),
                    };
                    // The branch's lease is taken on demand (U2 stage 3 Task 6).
                    is::write_retrying(&mut run.s, |s| {
                        s.append_link_for_test(&format!("x{transfers}"), &branch, link.clone())
                            .map_err(fin_core::CoreError::from)
                    });
                    owner.insert(branch, to);
                }
                Step::Turn(d) => {
                    let next = name(*d % devices);
                    if next == writer {
                        continue;
                    }
                    seen(&run, &mut by, &writer);
                    if let Some((_, t)) = run.s.namespace() {
                        tags.entry(writer.clone()).or_default().insert(t);
                    }
                    settle(&e, &mut run.s);
                    e.flush(&mut run.s);
                    let old = std::mem::replace(&mut run.s, e.open(&next));
                    old.close().unwrap();
                    // The new writer takes `main` as its first write would (U2 stage 3 Task 6).
                    run.s.acquire_for_test(MAIN);
                    for _ in 0..8 {
                        if run.s.read_only_for(MAIN).is_none() {
                            break;
                        }
                        e.advance(10);
                        e.poll_try(&mut run.s);
                    }
                    prop_assert_eq!(run.s.read_only(), None);
                    writer = next;
                }
            }
        }
        seen(&run, &mut by, &writer);
        if let Some((_, t)) = run.s.namespace() {
            tags.entry(writer.clone()).or_default().insert(t);
        }
        let mut s = run.s;
        settle(&e, &mut s);
        e.flush(&mut s);

        // Each record mints only under its writer's tags; no bare minted id.
        let recs = records(&s);
        // The ids edits minted (and the genesis ids), found apart from the copies: a copy
        // that remapped an id and bound the new one must not vouch for it (review, #430).
        let mut minted: BTreeSet<String> = ["t1", "t2", "tl1"].map(String::from).into();
        for (tx, kind, bindings, ..) in &recs {
            if kind != "edit" {
                continue;
            }
            let mine = tags.get(&by[tx]).cloned().unwrap_or_default();
            for id in bindings.values() {
                let t = fin_core::ids::tag_of(id);
                prop_assert!(
                    t.is_some_and(|t| mine.contains(t)),
                    "{tx} by {} minted {id}, tags {mine:?}", by[tx]
                );
                minted.insert(id.clone());
            }
        }
        prop_assert_eq!(is::bare_minted_id(&s), None);
        // Merge copies, picks, undos, redos and reverts bind and name only ids an edit minted:
        // literal ids, no remap.
        for (tx, kind, bindings, named, _) in &recs {
            if kind == "edit" {
                continue;
            }
            for id in bindings.values() {
                prop_assert!(minted.contains(id), "{kind} {tx} binds {id}, minted by no edit");
            }
            if ["merge", "cherryPick", "revert"].contains(&kind.as_str()) {
                for id in named {
                    prop_assert!(minted.contains(id), "{kind} {tx} names {id}, minted by no edit");
                }
            }
        }
        // Each merge copy and pick keeps its source's ids (#524): it names only ids the copied
        // record (`origin`) names, and binds each placeholder to the id the source bound it to,
        // so a copy that substituted another minted id fails.
        let by_tx: BTreeMap<&str, &Rec> = recs.iter().map(|r| (r.0.as_str(), r)).collect();
        for (tx, kind, bindings, named, origin) in &recs {
            if !["merge", "cherryPick"].contains(&kind.as_str()) {
                continue;
            }
            let Some(src) = origin.as_deref().and_then(|o| by_tx.get(o)) else {
                prop_assert!(false, "{kind} {tx} copies {origin:?}, not in the log");
                continue;
            };
            for id in named {
                prop_assert!(
                    src.3.contains(id),
                    "{kind} {tx} names {id}, which its source {} does not", src.0
                );
            }
            for (k, id) in bindings {
                prop_assert_eq!(
                    src.2.get(k), Some(id),
                    "{} {} binds {} to {}, its source {} to {:?}", kind, tx, k, id, src.0, src.2.get(k)
                );
            }
        }
        // No id collision anywhere.
        let refused = REFUSED.with(|v| v.borrow().clone());
        for code in ["DUPLICATE_ID", "ID_COLLISION"] {
            prop_assert!(!refused.iter().any(|c| c == code), "{code} refused: {refused:?}");
            prop_assert!(!quarantine(&s).contains_key(code), "{:?}", quarantine(&s));
        }
        assert_replays(&s)?;
        assert_own_logs(&s, &e.dir)?;
        let v = s.verify();
        prop_assert!(v.ok, "{v:?}");
        prop_assert!(transfers > 0, "a transfer was written");
        let kept = appenders(&s);
        for (b, a) in &owner {
            prop_assert_eq!(kept.get(b), Some(a), "the appender of {}", b);
        }

        // A follower converges, its folder arriving one branch directory at a time.
        let staged = e.root.join("staged");
        let mut f: Option<Store> = None;
        arrive(&e.dir, &staged, order, || {
            let f = f.get_or_insert_with(|| e.try_open_at("f", &staged).unwrap());
            e.poll(f);
        });
        let mut f = f.unwrap();
        for _ in 0..3 {
            e.advance(10);
            e.poll(&mut f);
        }
        prop_assert!(f.status().waiting.is_empty(), "{:?}", f.status().waiting);
        assert_own_logs(&f, &staged)?;
        prop_assert_eq!(appenders(&f), kept);
        prop_assert_eq!(heads(&f), heads(&s));
        prop_assert_eq!(quarantine(&f), quarantine(&s));
        for b in s.branches(true).unwrap() {
            for a in AUTHORS {
                prop_assert_eq!(
                    f.undo_stacks(&b.id, &fin_core::history::stack_key(a)).unwrap(),
                    s.undo_stacks(&b.id, &fin_core::history::stack_key(a)).unwrap(),
                    "stacks of {} on {}", a, b.id
                );
            }
        }
        assert_replays(&f)?;
        let v = f.verify();
        prop_assert!(v.ok, "{v:?}");
        prop_assert!(tags.len() >= 2, "at least two devices wrote: {tags:?}");
    }
}
