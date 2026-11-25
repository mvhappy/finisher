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
//! The forced tag collision (two devices sharing one server id) is the collision machinery's
//! case (`branch_collide`); stage 2 adds per-branch logs here, stage 3 concurrent servers.
//! 32 cases by default; `PROPTEST_CASES` overrides.

mod integration_support;
mod props_common;

use std::collections::{BTreeMap, BTreeSet};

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
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => act().prop_map(Step::Act),
        2 => (0usize..4).prop_map(Step::Turn),
    ]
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

fn quarantine(s: &Store) -> BTreeMap<String, u32> {
    s.status().quarantine.reasons
}

proptest! {
    #![proptest_config(config(32))]
    #[test]
    fn props_devices(
        devices in 2usize..5,
        mut steps in prop::collection::vec(step(), 4..16),
    ) {
        REFUSED.with(|v| v.borrow_mut().clear());
        // Every device makes a branch of its own early on, and the last one merges back.
        for d in 0..devices {
            steps.insert(2 * d, Step::Turn(d));
            steps.insert(2 * d + 1, Step::Act(Act::Branch { from: 0, at: 0 }));
        }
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
        let seen = |run: &Script, by: &mut BTreeMap<String, String>, writer: &str| {
            for (tx, ..) in records(&run.s) {
                by.entry(tx).or_insert_with(|| writer.to_string());
            }
        };
        for st in &steps {
            match st {
                Step::Act(a) => run.step(a)?,
                Step::Turn(d) => {
                    let next = name(*d % devices);
                    if next == writer {
                        continue;
                    }
                    seen(&run, &mut by, &writer);
                    if let Some((_, t)) = run.s.namespace() {
                        tags.entry(writer.clone()).or_default().insert(t);
                    }
                    e.flush(&mut run.s);
                    let old = std::mem::replace(&mut run.s, e.open(&next));
                    old.close().unwrap();
                    for _ in 0..8 {
                        if run.s.read_only().is_none() {
                            break;
                        }
                        e.advance(10);
                        e.poll(&mut run.s);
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
        let v = s.verify();
        prop_assert!(v.ok, "{v:?}");

        // A follower converges.
        let mut f = e.open("f");
        e.poll(&mut f);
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
