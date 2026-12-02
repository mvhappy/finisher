//! A person's `fin` writes judged through a history of her own undos, copies and reverts (arch
//! D41, #746, #760): the e2e history scenario (`scripts/e2e/history.mjs`) through the store
//! API, one author (`fin`; the asset is `setup`'s), each write sending `seenRev` as `fin`
//! does (`fin/src/seen_write.rs`: the file cursor, moved by each answer's `seenThrough` under
//! the ack rule; none yet, the write's own base).

use crate::integration_support;

use fin_core::{
    CommittedTx, CoreError, Edge, InsertMode, ItemBody, ItemInsert, ItemTrim, Link, Op, Rational,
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

/// `item`'s end moved by `by` seconds, rippling.
fn trim(item: &str, by: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(by),
        mode: TrimMode::Ripple,
        alone: false,
    }
    .into()
}

fn opacity(item: &str, v: f64) -> Op {
    fin_core::ParamSet {
        item: item.into(),
        path: "opacity".into(),
        value: Some(fin_core::ParamValue::Number(v)),
    }
    .into()
}

/// A store and `fin`'s file cursors (per branch id), moved as `fin` moves them.
struct Fin {
    _tmp: TempDir,
    s: Store,
    cursor: HashMap<String, u64>,
    n: usize,
    a1: String,
    /// The last judged write's `seenThrough`.
    through: u64,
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
            through: 0,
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
            active_only: false,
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
        self.through = through;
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
        self.write(FIN, branch, vec![trim(item, by)]).unwrap()
    }

    /// `ops` by `author` on `branch` without `seenRev` (unjudged).
    fn plain(&mut self, author: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
        let t = Tx {
            tx_id: self.id("x"),
            author: author.into(),
            branch: branch.into(),
            base_rev: self.s.head(branch),
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops,
        };
        self.s.commit(t).unwrap()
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
        self.history_on(MAIN, to)
    }

    fn history_on(&mut self, branch: &str, to: Option<&str>) -> HistoryReq {
        HistoryReq {
            tx_id: self.id("h"),
            author: FIN.into(),
            stack: None,
            branch: branch.into(),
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

    fn undo_on(&mut self, branch: &str) {
        let r = self.history_on(branch, None);
        self.s.undo(r).unwrap();
    }

    fn redo(&mut self) {
        let r = self.history(None);
        self.s.redo(r).unwrap();
    }

    /// Merges `from` into `into`; the merge group's id.
    fn merge(&mut self, from: &str, into: &str, skip: bool) -> String {
        self.merged(from, into, skip).merge_id
    }

    /// Merges `from` into `into`: the report.
    fn merged(&mut self, from: &str, into: &str, skip: bool) -> fin_store::MergeReport {
        let tx_id = self.id("m");
        self.s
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
            .unwrap()
    }
}

/// Step 14 of the e2e history scenario: after her undo `--to`, a try kept (a merge of her
/// own record), a cherry-pick of her own record, a merge of another of her own and its
/// revert, her next insert at the end of `t1` on main is judged from the cursor her last
/// insert there left, below the first merge copy (step 6). Every record since is hers.
/// Each copy re-ran a judged edit of hers: her own copy, a frame (#760). Before #760 every
/// copy was compared (#746): the step 6 copy held her cursor at rev 6, and her `undo --to`
/// above it refused the write `MOVED_SINCE_SEEN`.
#[test]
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

/// Main `t1`: `c1|c2|c3`, 10 s each, by `fin` (judged): their ids.
fn three(f: &mut Fin) -> [String; 3] {
    [0, 10, 20].map(|at| f.insert(MAIN, "t1", secs(at), 10).unwrap().bindings["$clip"].clone())
}

/// `e`'s first conflict: `(reason, againstTx)`.
fn named(e: &CoreError) -> (String, String) {
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    let c = &e.details["conflicts"][0];
    let s = |k: &str| c[k].as_str().unwrap_or_default().to_string();
    (s("reason"), s("againstTx"))
}

/// Alice (`fin`) merges bob's trim of `c1` into main: the copy is hers, but it re-ran bob's
/// record, so it is compared. Her trim of `c1`, judged from before the merge, is refused
/// naming the copy.
#[test]
fn her_merge_of_another_authors_record_is_compared() {
    let mut f = Fin::new();
    let [c1, ..] = three(&mut f);
    let bob = f.branch("bob", MAIN);
    f.write("bob", &bob, vec![trim(&c1, -2)]).unwrap();
    let report = f.merged(&bob, MAIN, false);
    let e = f.write(FIN, MAIN, vec![trim(&c1, -1)]).unwrap_err();
    assert_eq!(named(&e).1, report.committed[0].tx.tx_id, "{e:?}");
}

/// A copy of hers whose origin is no `edit` of hers carrying `seenRev` is compared: an
/// origin that is itself a copy (a merge of a merge), an undo of hers, or an edit of hers
/// sent without `seenRev`. Her opacity of `c1`, which each copy changed, is refused naming
/// that copy; a copy of her judged edit below it is no hit.
#[test]
fn copies_of_no_judged_edit_of_hers_are_compared() {
    for case in ["copy", "undo", "unjudged"] {
        let mut f = Fin::new();
        let [c1, ..] = three(&mut f);
        let x = f.branch("x", MAIN);
        let from = match case {
            "copy" => {
                f.write(FIN, &x, vec![opacity(&c1, 0.3)]).unwrap();
                let y = f.branch("y", MAIN);
                f.merge(&x, &y, false);
                y
            }
            "undo" => {
                f.write(FIN, &x, vec![opacity(&c1, 0.3)]).unwrap();
                f.undo_on(&x);
                x
            }
            _ => {
                f.plain(FIN, &x, vec![opacity(&c1, 0.3)]);
                x
            }
        };
        let report = f.merged(&from, MAIN, false);
        let last = report.committed.last().unwrap().tx.tx_id.clone();
        let e = f.write(FIN, MAIN, vec![opacity(&c1, 0.5)]).unwrap_err();
        assert_eq!(named(&e).1, last, "{case}: {e:?}");
    }
}

/// The e2e's skip-conflicting merge with bob's change on main inside her window: she appends
/// a clip on her branch `x` and trims `c3`'s end there; bob trims `c3`'s end on main, moving
/// the end her append lands at; she merges `x` with `--skip-conflicting` (her trim skipped,
/// her append copied). Her copy lies above bob's record, so it is compared: her opacity of
/// the clip it brought, judged from before bob's trim, is refused naming the copy. Bob's trim
/// is unjudged: the helper's one cursor stands for hers, so his write must not move it (U2
/// stage 2 writes `x`'s `branch` record to its own log, no longer between them on main).
#[test]
fn her_own_copy_above_another_authors_record_is_compared() {
    let mut f = Fin::new();
    let [_, _, c3] = three(&mut f);
    let x = f.branch("x", MAIN);
    let appended = f.insert_end(&x, 2).unwrap().bindings["$clip"].clone();
    f.trim_end(&x, &c3, -1);
    f.plain("bob", MAIN, vec![trim(&c3, -2)]);
    let report = f.merged(&x, MAIN, true);
    assert_eq!(report.skipped.len(), 1, "{report:?}");
    let copy = report.committed[0].tx.tx_id.clone();
    let e = f
        .write(FIN, MAIN, vec![opacity(&appended, 0.5)])
        .unwrap_err();
    assert_eq!(named(&e).1, copy, "{e:?}");
}

/// `seenThrough` passes her own copies (a merge and a cherry-pick of her judged edits) and
/// stops below a copy of bob's record, whose content she has not read.
#[test]
fn seen_through_passes_her_own_copies_and_stops_below_bobs() {
    let mut f = Fin::new();
    let [c1, c2, c3] = three(&mut f);
    let x = f.branch("x", MAIN);
    f.write(FIN, &x, vec![opacity(&c1, 0.3)]).unwrap();
    f.merge(&x, MAIN, false);
    let pick = f.branch("pick", MAIN);
    let picked = f.write(FIN, &pick, vec![opacity(&c2, 0.3)]).unwrap();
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
    let mine = f.write(FIN, MAIN, vec![opacity(&c3, 0.3)]).unwrap();
    assert_eq!(f.through, mine.rev, "her own copies are seen");
    let bob = f.branch("bob", MAIN);
    f.write("bob", &bob, vec![opacity(&c2, 0.9)]).unwrap();
    let report = f.merged(&bob, MAIN, false);
    let copy = report.committed[0].rev;
    f.write(FIN, MAIN, vec![opacity(&c3, 0.4)]).unwrap();
    assert_eq!(f.through, copy - 1, "a copy of bob's record is not seen");
}

impl Fin {
    /// Cherry-picks `origin` into main by `fin`: the pick's record.
    fn pick(&mut self, origin: &str) -> CommittedTx {
        let tx_id = self.id("p");
        let r = self
            .s
            .cherry_pick(CherryPickReq {
                tx_id,
                author: FIN.into(),
                origin: origin.into(),
                into: MAIN.into(),
                dry_run: false,
                args_hash: None,
            })
            .unwrap();
        r.committed.last().unwrap().clone()
    }
}

/// A pick names the origin root and its hash whatever record was picked, so a pick that
/// could have re-run a copy of her judged edit, not the edit itself, is compared: her pick
/// of her merge copy (the review's probe: her edit on `x`, merged into `y` above bob's edit
/// there, the copy picked into main), and her pick of the edit itself once a copy of it
/// exists. Her opacity of `c1`, which the pick changed, judged from below it, is refused
/// naming the pick; her opacity of `c3` passes, and her cursor stops below the pick.
#[test]
fn a_pick_that_may_have_re_run_a_copy_of_her_edit_is_compared() {
    for case in ["merge copy", "root with a copy"] {
        let mut f = Fin::new();
        let [c1, c2, c3] = three(&mut f);
        let x = f.branch("x", MAIN);
        let edit = f.write(FIN, &x, vec![opacity(&c1, 0.3)]).unwrap();
        let y = f.branch("y", MAIN);
        f.write("bob", &y, vec![opacity(&c2, 0.9)]).unwrap();
        let report = f.merged(&x, &y, false);
        let picked = match case {
            "merge copy" => report.committed[0].tx.tx_id.clone(),
            _ => edit.tx.tx_id.clone(),
        };
        let pick = f.pick(&picked);
        assert!(
            matches!(pick.link.as_deref(), Some(Link::CherryPick { origin, .. }) if *origin == edit.tx.tx_id),
            "{case}: the pick names the root: {:?}",
            pick.link
        );
        let e = f.write(FIN, MAIN, vec![opacity(&c1, 0.5)]).unwrap_err();
        assert_eq!(named(&e).1, pick.tx.tx_id, "{case}: {e:?}");
        f.write(FIN, MAIN, vec![opacity(&c3, 0.3)]).unwrap();
        assert_eq!(f.through, pick.rev - 1, "{case}: the pick is not seen");
    }
}
