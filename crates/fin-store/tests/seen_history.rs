//! A person's `fin` writes judged through a history of her own undos, copies and reverts (arch
//! D41, #746, #760): the e2e history scenario (`scripts/e2e/history.mjs`) through the store
//! API, one author (`fin`; the asset is `setup`'s), each write sending `seenRev` as `fin`
//! does (`fin/src/seen_write.rs`: the file cursor, moved by each answer's `seenThrough` under
//! the ack rule; none yet, the write's own base).

mod integration_support;

use fin_core::{
    CommittedTx, CoreError, Edge, InsertMode, ItemBody, ItemInsert, ItemTrim, Op, Rational,
    SCHEMA_VERSION, TrimMode, Tx,
};
use fin_store::{
    BranchCreate, CheckpointReq, CherryPickReq, CommitOpts, HistoryReq, MAIN, MergeReq, RevertReq,
    Store,
};
use std::collections::HashMap;
use tempfile::TempDir;

const FIN: &str = "fin";

fn secs(s: i64) -> Rational {
    Rational::from_int(s)
}

/// The e2e fixture's asset: video and audio.
fn asset() -> Op {
    let mut op = integration_support::asset("/m/a.mov");
    if let Op::AssetAdd(a) = &mut op {
        a.audio = Some(fin_core::AudioInfo {
            sample_rate: 48_000,
            channels: 2,
        });
    }
    op
}

/// A store and `fin`'s file cursors (per branch id), moved as `fin` moves them.
struct Fin {
    _tmp: TempDir,
    s: Store,
    cursor: HashMap<String, u64>,
    n: usize,
    a1: String,
}

impl Fin {
    fn new() -> Fin {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("server-data");
        let s = Store::create(&data, &tmp.path().join("p"), "History", secs(30), None).unwrap();
        let mut f = Fin {
            _tmp: tmp,
            s,
            cursor: HashMap::new(),
            n: 0,
            a1: String::new(),
        };
        let added = f.write("setup", MAIN, vec![asset()]).unwrap();
        f.a1 = added.bindings["$a"].clone();
        f
    }

    fn id(&mut self, what: &str) -> String {
        self.n += 1;
        format!("{what}-{}", self.n)
    }

    /// `ops` by `author` on `branch`, planned at its head, judged from the cursor.
    fn write(
        &mut self,
        author: &str,
        branch: &str,
        ops: Vec<Op>,
    ) -> Result<CommittedTx, CoreError> {
        let base = self.s.head(branch);
        let seen = self.cursor.get(branch).copied().unwrap_or(base);
        let t = Tx {
            tx_id: self.id("w"),
            author: author.into(),
            branch: branch.into(),
            base_rev: base,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: Some(seen),
            stack: None,
            subject: None,
            ops,
        };
        let opts = CommitOpts {
            expect_rev: None,
            seen_generation: Some(self.s.generation_token(branch)),
        };
        let c = self
            .s
            .commit_expecting(t, None, &opts)
            .map_err(CoreError::from)?;
        let through = self
            .s
            .take_seen_through()
            .expect("a judged write answers seenThrough");
        // The ack rule (`fin::seen::advance`), one generation.
        match self.cursor.get(branch) {
            Some(&c) if !(seen <= c && c < through) => {}
            _ => {
                self.cursor.insert(branch.into(), through);
            }
        }
        Ok(c)
    }

    /// `fin clip insert --no-audio --track t1 --at end --dur <dur>` on `branch`.
    fn insert_end(&mut self, branch: &str, dur: i64) -> Result<CommittedTx, CoreError> {
        let (_, p) = self.s.snapshot(branch).unwrap();
        let end = p.timelines[0]
            .tracks
            .iter()
            .find(|t| t.id == "t1")
            .and_then(|t| {
                t.items
                    .iter()
                    .map(|i| i.start.checked_add(i.duration).unwrap())
                    .max()
            })
            .unwrap_or(secs(0));
        self.insert(branch, "t1", end, dur)
    }

    fn insert(
        &mut self,
        branch: &str,
        track: &str,
        at: Rational,
        dur: i64,
    ) -> Result<CommittedTx, CoreError> {
        let op = ItemInsert {
            id: "$clip".into(),
            track: track.into(),
            at,
            duration: secs(dur),
            mode: InsertMode::Ripple,
            body: ItemBody::Clip {
                asset: self.a1.clone(),
                source_in: secs(0),
                speed: secs(1),
            },
        };
        self.write(FIN, branch, vec![op.into()])
    }

    fn trim_end(&mut self, branch: &str, item: &str, by: i64) -> CommittedTx {
        let op = ItemTrim {
            item: item.into(),
            edge: Edge::End,
            delta: secs(by),
            mode: TrimMode::Ripple,
            alone: false,
        };
        self.write(FIN, branch, vec![op.into()]).unwrap()
    }

    fn branch(&mut self, name: &str, from: &str) -> String {
        let tx_id = self.id("b");
        let made = self
            .s
            .create_branch(BranchCreate {
                tx_id,
                author: FIN.into(),
                name: Some(name.into()),
                from: from.into(),
                at: None,
                dry_run: false,
                args_hash: None,
            })
            .unwrap();
        made.branch.id
    }

    fn history(&mut self, to: Option<&str>) -> HistoryReq {
        HistoryReq {
            tx_id: self.id("h"),
            author: FIN.into(),
            stack: None,
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
            to: to.map(str::to_string),
            after_seq: None,
        }
    }

    fn undo(&mut self, to: Option<&str>) {
        let r = self.history(to);
        self.s.undo(r).unwrap();
    }

    fn redo(&mut self) {
        let r = self.history(None);
        self.s.redo(r).unwrap();
    }

    /// Merges `from` into `into`; the merge group's id.
    fn merge(&mut self, from: &str, into: &str, skip: bool) -> String {
        let tx_id = self.id("m");
        let r = self
            .s
            .merge(MergeReq {
                tx_id: tx_id.clone(),
                author: FIN.into(),
                from: from.into(),
                into: into.into(),
                skip_conflicting: skip,
                include: None,
                source_up_to: None,
                dry_run: false,
                args_hash: None,
                source_generation: None,
            })
            .unwrap();
        r.merge_id
    }
}

/// Step 14 of the e2e history scenario: after her undo `--to`, a try kept (a merge of her
/// own record), a cherry-pick of her own record, a merge of another of her own and its
/// revert, her next insert at the end of `t1` on main is judged from the cursor her last
/// insert there left, below the first merge copy (step 6). Every record since is hers.
/// Refused today (`MOVED_SINCE_SEEN` naming her `undo --to`; with undos refined, her try-keep
/// copy): a copy is never her frame (#746), and its record names the merging author, not its
/// source's. Ignored until the judge rules on copies of her own records (#760).
#[test]
#[ignore = "#760: a copy of her own record is compared; awaiting the judge's ruling"]
fn step_14_her_insert_after_her_own_undos_copies_and_revert_passes() {
    let mut f = Fin::new();
    // Steps 1-3.
    let c1 = f.insert(MAIN, "t1", secs(0), 4).unwrap().bindings["$clip"].clone();
    f.insert_end(MAIN, 3).unwrap();
    let feature = f.branch("feature", MAIN);
    f.insert(&feature, "t2", secs(0), 2).unwrap();
    f.trim_end(&feature, &c1, 1);
    f.trim_end(MAIN, &c1, -1);
    f.insert_end(MAIN, 1).unwrap();
    // Steps 6-9: merge --skip-conflicting, undo, redo, undo.
    f.merge(&feature, MAIN, true);
    f.undo(None);
    f.redo();
    f.undo(None);
    // Step 10: checkpoint, two inserts, undo --to.
    let tx_id = f.id("cp");
    f.s.checkpoint(CheckpointReq {
        tx_id,
        author: FIN.into(),
        branch: MAIN.into(),
        name: "cp1".into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    f.insert_end(MAIN, 2).unwrap();
    f.insert_end(MAIN, 2).unwrap();
    f.undo(Some("cp1"));
    // Step 12: try keep.
    let scratch = f.branch("try-1", MAIN);
    f.insert_end(&scratch, 1).unwrap();
    f.merge(&scratch, MAIN, false);
    // Step 13: cherry-pick, merge rv, revert it.
    let pick = f.branch("pick", MAIN);
    let picked = f.insert_end(&pick, 1).unwrap();
    let tx_id = f.id("p");
    f.s.cherry_pick(CherryPickReq {
        tx_id,
        author: FIN.into(),
        origin: picked.tx.tx_id.clone(),
        into: MAIN.into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    let rv = f.branch("rv", MAIN);
    f.insert_end(&rv, 1).unwrap();
    let merged = f.merge(&rv, MAIN, false);
    let tx_id = f.id("r");
    f.s.revert(RevertReq {
        tx_id,
        author: FIN.into(),
        merge_id: merged,
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    // Step 14.
    let side = f.branch("side", MAIN);
    f.insert_end(&side, 1).unwrap();
    let got = f.insert_end(MAIN, 2);
    assert!(got.is_ok(), "{:#}", got.unwrap_err().details);
}
