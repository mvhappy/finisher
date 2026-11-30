//! Stage 3 (spec 4 §4.6 item 7, §4.9.3, §4.9.6): two or three servers are open on one folder
//! at once, each holding the leases of the branches it writes. Generated interleavings of
//! acquisitions (a write takes its branch's lease on demand), commits, exports, idle releases
//! (the clock runs past the window with nothing bound), a lost lease (another holder writes the
//! branch's record over at the next epoch: `take_over_branch_record_for_test`) and a stalled beat
//! (every beat of a server's table fails for a while, then a write tries). Checks:
//! - no branch ever has two holders at one epoch: every `Held` a server reports, every accepted
//!   commit's `txs.epoch`, every claim in `leases/` and every segment header of the branch name
//!   one server per `(branch, epoch)`, and never the epoch the foreign takeover wrote;
//! - no commit is accepted at an epoch below one another server already committed at on that
//!   branch (a stale write);
//! - a write is accepted or refused only for its lease (`LEASE_HELD`, `CATCHING_UP`,
//!   `LEASE_LOST`), and `LEASE_HELD` only while the branch's own record (or a claim above it)
//!   names another holder: after the opening writes every server holds its own branch at once;
//! - a forced idle release lets every exported, unbound lease go;
//! - after a foreign takeover, the old holder's next write (past the fence's trust window) is
//!   refused (`LEASE_LOST`, or `LEASE_HELD` once its beat saw the loss first), and it exports
//!   nothing more at the old epoch;
//! - a server whose beats failed past the self-fence (20 s) never writes at the epoch it held,
//!   before anyone took its branch or after another server did (it may acquire it again);
//! - once every server has exported what it can, every server and a fresh follower converge
//!   (heads, and the quarantine of records from the folder; a server's own unexported records it
//!   set aside are its alone, each one of its acknowledged writes), and every acknowledged write
//!   is on the follower's history or set aside in its writer's quarantine, never gone;
//! - every store verifies.
//!
//! The steps run one after another on one thread (the servers' beat threads run beside them):
//! this property covers the orders of whole operations, not interleavings inside one
//! acquisition or fence pass, which the cross-host harness (`tests/storage-xhost/`, the
//! `branch-*` rows) runs between real processes.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fin_core::{CoreError, SCHEMA_VERSION, Tx};
use fin_store::lease::names::{self, LeaseFile};
use fin_store::lease::scheduler::Handle;
use fin_store::lease::{LeaseState, record, take_over_branch_record_for_test};
use fin_store::{BranchCreate, MAIN, Store, TxStatus};
use proptest::prelude::*;

use crate::integration_support as is;
use crate::props_common::{config, heads};

/// The holder `take_over_branch_record_for_test` writes: no server of the test.
const FOREIGN: usize = usize::MAX;

#[derive(Debug, Clone)]
enum Step {
    /// Server `s` commits to branch `b` (`b` ≥ 3: its own branch, `s % 3`).
    Commit { s: usize, b: usize },
    /// Server `s` exports what it has (a poll starts the delay, 3 s later a poll writes).
    Export { s: usize },
    /// Server `s` polls.
    Poll { s: usize },
    /// The clock runs past the idle window (30 s) with nothing bound, every server's table
    /// judging each second ([`Run::advance_stepped`]); then everyone polls.
    Idle,
    /// Another holder takes branch `b`'s record over at the next epoch, in place.
    Lose { b: usize },
    /// Every beat of server `s`'s table fails for `secs` s; then it tries a write.
    Stall { s: usize, secs: u64 },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => (0usize..3, 0usize..6).prop_map(|(s, b)| Step::Commit { s, b }),
        3 => (0usize..3).prop_map(|s| Step::Export { s }),
        2 => (0usize..3).prop_map(|s| Step::Poll { s }),
        1 => Just(Step::Idle),
        1 => (0usize..3).prop_map(|b| Step::Lose { b }),
        1 => (0usize..3, prop::sample::select(vec![6u64, 25, 50]))
            .prop_map(|(s, secs)| Step::Stall { s, secs }),
    ]
}

/// What the run saw.
#[derive(Default)]
struct Seen {
    /// `(branch, epoch)` → the server that held it (or [`FOREIGN`]).
    holders: BTreeMap<(String, u64), usize>,
    /// Accepted commits: `(txId, server, branch, epoch)`.
    accepted: Vec<(String, usize, String, u64)>,
    /// Per branch, the highest epoch a commit was accepted at, and by whom.
    newest: BTreeMap<String, (u64, usize)>,
    /// Refusals by `code/reason`.
    refused: BTreeMap<String, u32>,
}

impl Seen {
    fn hold(
        &mut self,
        branch: &str,
        epoch: u64,
        who: usize,
        why: &str,
    ) -> Result<(), TestCaseError> {
        let was = *self
            .holders
            .entry((branch.to_string(), epoch))
            .or_insert(who);
        prop_assert_eq!(
            was,
            who,
            "{} at epoch {} has two holders ({})",
            branch,
            epoch,
            why
        );
        Ok(())
    }
}

fn try_once(s: &mut Store, id: &str, branch: &str) -> Result<(), CoreError> {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![is::asset(&format!("/m/{id}.mov"))],
    })
    .map(|_| ())
    .map_err(CoreError::from)
}

/// A refusal a write may meet for its lease, by `code/reason`; `None` for any other.
fn lease_refusal(e: &CoreError) -> Option<String> {
    let reason = e.details["reason"].as_str().unwrap_or("");
    let ok = match e.code.as_str() {
        "LEASE_LOST" => true,
        "PROJECT_READ_ONLY" => ["LEASE_HELD", "CATCHING_UP", "LEASE_LOST"].contains(&reason),
        _ => false,
    };
    ok.then(|| format!("{}/{reason}", e.code))
}

fn tx_epoch(s: &Store, tx_id: &str) -> u64 {
    rusqlite::Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT epoch FROM txs WHERE tx_id = ?1", [tx_id], |r| {
            r.get(0)
        })
        .unwrap()
}

struct Run<'a> {
    e: &'a is::Env,
    stores: Vec<Store>,
    /// Each server's device hash (the record's and claims' `serverId`).
    hashes: Vec<String>,
    branches: Vec<String>,
    seen: Seen,
    n: usize,
}

impl Run<'_> {
    /// Every server's held leases, into [`Seen::holders`]. No I/O.
    fn observe(&mut self) -> Result<(), TestCaseError> {
        for (i, s) in self.stores.iter().enumerate() {
            for b in &self.branches {
                if let LeaseState::Held { epoch } = s.lease_state_of(b) {
                    self.seen.hold(b, epoch, i, "a held lease")?;
                }
            }
        }
        Ok(())
    }

    /// Whether `branch`'s record in the folder, or a claim above it, names a holder other than
    /// server `i` (a live, unreleased record): what a `LEASE_HELD` refusal must rest on.
    fn held_by_another(&self, i: usize, branch: &str) -> bool {
        let dir = self.e.dir.join(".finisher").join(names::LEASES_DIR);
        let rec = fs::read(dir.join(names::branch_record(branch)))
            .ok()
            .and_then(|x| record::decode_branch(&x));
        let floor = rec.as_ref().map_or(0, |r| r.epoch);
        let me = &self.hashes[i];
        if rec
            .as_ref()
            .is_some_and(|r| !r.released && &r.server_id != me)
        {
            return true;
        }
        (fs::read_dir(&dir).into_iter().flatten().flatten()).any(|f| {
            let name = f.file_name().to_string_lossy().into_owned();
            matches!(names::parse_leases_entry(&name), Some(LeaseFile::Claim(b, e)) if b == branch && e > floor)
                && fs::read_to_string(f.path()).is_ok_and(|w| !w.is_empty() && w.trim() != me)
        })
    }

    /// The segments of `branch` whose header carries `epoch`.
    fn segments_at(&self, branch: &str, epoch: u64) -> usize {
        let dot = self.e.dir.join(".finisher");
        folder_epochs(&dot)
            .into_iter()
            .filter(|((b, e), _, what)| b == branch && *e == epoch && *what == "segment")
            .count()
    }

    fn poll_all(&mut self) {
        for s in &mut self.stores {
            self.e.poll(s);
        }
    }

    /// One write of server `i` to `branch`; a `CATCHING_UP` after its acquisition is retried
    /// once the directory-cache wait is over, as a client retries.
    fn commit(&mut self, i: usize, branch: &str) -> Result<(), TestCaseError> {
        self.write(i, branch).map(|_| ())
    }

    /// [`Run::commit`], answering the refusal's `code/reason` (`None`: accepted).
    fn write(&mut self, i: usize, branch: &str) -> Result<Option<String>, TestCaseError> {
        self.n += 1;
        let id = format!("w{}s{i}", self.n);
        let mut r = try_once(&mut self.stores[i], &id, branch);
        if let Err(err) = &r
            && is::waits_out(err)
        {
            self.e.advance(11);
            self.e.poll(&mut self.stores[i]);
            r = try_once(&mut self.stores[i], &id, branch);
        }
        match r {
            Ok(()) => {
                let epoch = tx_epoch(&self.stores[i], &id);
                self.seen.hold(branch, epoch, i, "an accepted commit")?;
                if let Some(&(newest, by)) = self.seen.newest.get(branch) {
                    prop_assert!(
                        epoch >= newest,
                        "{id} by server {i} accepted on {branch} at epoch {epoch}, after server \
                         {by}'s commit at {newest}"
                    );
                }
                self.seen.newest.insert(branch.to_string(), (epoch, i));
                self.seen.accepted.push((id, i, branch.to_string(), epoch));
                Ok(None)
            }
            Err(err) => {
                let Some(k) = lease_refusal(&err) else {
                    prop_assert!(false, "{id} on {branch} refused for no lease: {err:?}");
                    unreachable!()
                };
                if err.details["reason"] == "LEASE_HELD" {
                    prop_assert!(
                        self.held_by_another(i, branch),
                        "{id} by server {i} refused LEASE_HELD on {branch}, which no other holder \
                         has: {err:?}"
                    );
                }
                *self.seen.refused.entry(k.clone()).or_default() += 1;
                Ok(Some(k))
            }
        }
    }

    fn step(&mut self, st: &Step) -> Result<(), TestCaseError> {
        let dot = self.e.dir.join(".finisher");
        match *st {
            Step::Commit { s, b } => {
                let s = s % self.n_servers();
                let branch = self.branches[if b >= 3 { s % 3 } else { b }].clone();
                self.commit(s, &branch)?;
            }
            Step::Export { s } => {
                let s = s % self.n_servers();
                self.e.flush(&mut self.stores[s]);
            }
            Step::Poll { s } => {
                let s = s % self.n_servers();
                self.e.poll(&mut self.stores[s]);
            }
            Step::Idle => {
                self.advance_stepped(35);
                self.poll_all();
            }
            Step::Lose { b } => {
                let branch = &self.branches[b];
                let path = dot
                    .join(names::LEASES_DIR)
                    .join(names::branch_record(branch));
                let Some(r) = fs::read(&path).ok().and_then(|x| record::decode_branch(&x)) else {
                    return Ok(());
                };
                let branch = branch.clone();
                let old = (0..self.n_servers()).find(|&i| {
                    self.stores[i].lease_state_of(&branch) == LeaseState::Held { epoch: r.epoch }
                });
                take_over_branch_record_for_test(&dot, &branch);
                self.seen
                    .hold(&branch, r.epoch + 1, FOREIGN, "the foreign takeover")?;
                self.seen
                    .newest
                    .insert(branch.clone(), (r.epoch + 1, FOREIGN));
                if let Some(i) = old {
                    // Past the 1 s a write trusts its lease's last fence pass (`TRUSTS_CHECK`;
                    // its phase trusts half that): the next write's fence reads the record and
                    // finds it taken.
                    self.e.advance(2);
                    let before = self.segments_at(&branch, r.epoch);
                    let refused = self.write(i, &branch)?;
                    // `LEASE_LOST` from the write's own fence; `LEASE_HELD` (naming the new
                    // holder, checked in `write`) when the beat found the loss first and the write
                    // tried to acquire the branch again.
                    prop_assert!(
                        refused.as_deref().is_some_and(|k| k.ends_with("LEASE_LOST") || k.ends_with("LEASE_HELD")),
                        "server {i}'s write on {branch} after the takeover: {refused:?}"
                    );
                    self.e.flush(&mut self.stores[i]);
                    prop_assert_eq!(
                        self.segments_at(&branch, r.epoch),
                        before,
                        "server {} exported at epoch {} of {} after losing it",
                        i,
                        r.epoch,
                        &branch
                    );
                }
            }
            Step::Stall { s, secs } => {
                let s = s % self.n_servers();
                let table: Option<Arc<Handle>> = (self.branches.iter())
                    .find_map(|b| self.stores[s].lease_of(b))
                    .map(|l| l.scheduler().clone());
                let Some(table) = table else {
                    return Ok(());
                };
                let own = self.branches[s % 3].clone();
                let held = match self.stores[s].lease_state_of(&own) {
                    LeaseState::Held { epoch } => Some(epoch),
                    _ => None,
                };
                table.fail_beats(u32::MAX);
                self.e.advance(secs);
                self.observe()?;
                // Past the self-fence (20 s): another server tries the stalled server's branch
                // (refused while its record looks live, taken once stale), then the stalled
                // server writes while its beats still fail: never at the epoch it held (it may
                // acquire the branch again, its claim and record writes not being beats).
                if secs >= 25 && self.n_servers() > 1 {
                    let other = (s + 1) % self.n_servers();
                    self.commit(other, &own)?;
                }
                let r = self.write(s, &own)?;
                if let (Some(old), None, true) = (held, &r, secs >= 25) {
                    let (_, _, _, epoch) = self.seen.accepted.last().unwrap();
                    prop_assert!(
                        *epoch > old,
                        "server {s} wrote {own} at epoch {epoch} {secs} s into a stall, past its \
                         self-fence"
                    );
                }
                table.fail_beats(0);
            }
        }
        self.observe()
    }

    /// Every server's lease tables, each once.
    fn tables(&self) -> Vec<Arc<Handle>> {
        let mut out: Vec<Arc<Handle>> = vec![];
        for s in &self.stores {
            for b in &self.branches {
                if let Some(l) = s.lease_of(b)
                    && !out.iter().any(|t| Arc::ptr_eq(t, l.scheduler()))
                {
                    out.push(l.scheduler().clone());
                }
            }
        }
        out
    }

    /// The fake clock runs `secs` s a second at a time, and after each second every server's
    /// table runs step 5 twice (the second poll reads the clock after the move) before the next:
    /// its beats, and the idle window it starts on the activity a poll saw and ends at a poll
    /// past it, follow the fake clock, not when its thread gets the CPU. With [`is::Env::advance`]
    /// a thread starved on a loaded host first saw an export's activity late in the 35 s, or
    /// never polled past the window, and kept the lease (#990).
    fn advance_stepped(&self, secs: u64) {
        for _ in 0..secs {
            self.e.clock.advance(Duration::from_secs(1));
            for t in self.tables() {
                t.wait_idle_steps_while_held(2);
            }
        }
    }

    fn n_servers(&self) -> usize {
        self.stores.len()
    }

    /// Every server exports what it can: a branch with rows unexported is taken again (after the
    /// foreign holder's and the stalled servers' records go stale), until nothing is left.
    fn drain(&mut self) -> Result<(), TestCaseError> {
        self.e.advance(50);
        for _ in 0..16 {
            let mut left = vec![];
            for (i, s) in self.stores.iter_mut().enumerate() {
                for b in s.status().branches {
                    if b.exported_through < b.head {
                        left.push((i, b.branch));
                    }
                }
            }
            if left.is_empty() {
                return Ok(());
            }
            for (i, b) in &left {
                self.stores[*i].acquire_for_test(b);
            }
            self.observe()?;
            self.e.advance(12);
            self.poll_all();
            self.e.advance(3);
            self.poll_all();
            self.observe()?;
        }
        let left: Vec<_> = (self.stores.iter().enumerate())
            .flat_map(|(i, s)| {
                (s.status().branches.into_iter())
                    .filter(|b| b.exported_through < b.head)
                    .map(move |b| (i, b.branch, b.exported_through, b.head))
            })
            .collect();
        prop_assert!(false, "rows left unexported: {left:?}");
        Ok(())
    }
}

/// `(branch, epoch)` → device hash, from the claims in `leases/` and the segment headers.
fn folder_epochs(dot: &Path) -> Vec<((String, u64), String, &'static str)> {
    let mut out = vec![];
    for f in fs::read_dir(dot.join(names::LEASES_DIR))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = f.file_name().to_string_lossy().into_owned();
        if let Some(LeaseFile::Claim(b, epoch)) = names::parse_leases_entry(&name)
            && let Ok(who) = fs::read_to_string(f.path())
            && !who.is_empty()
        {
            out.push(((b, epoch), who.trim().to_string(), "claim"));
        }
    }
    for d in fs::read_dir(dot.join("segments"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let b = d.file_name().to_string_lossy().into_owned();
        for f in fs::read_dir(d.path()).into_iter().flatten().flatten() {
            if let Some(seg) = fs::read(f.path())
                .ok()
                .and_then(|x| fin_store::segment::decode(&x).ok())
            {
                out.push((
                    (b.clone(), seg.header.epoch),
                    seg.header.writer_id,
                    "segment",
                ));
            }
        }
    }
    out
}

/// The quarantine every server shares: `(txHash, reason)` of each record set aside from the
/// folder. A server's own records it set aside before exporting them (origin `local`: an
/// acknowledged write a stalled or overtaken holder never exported, e.g. `DIVERGED_TAIL`) exist
/// only in its own database, so a follower never has them; they are left out here and checked
/// against that server's acknowledged writes instead.
fn shared_quarantine(s: &Store) -> Vec<(String, String)> {
    (s.quarantined_for_test().into_iter())
        .filter(|(_, _, origin)| origin != "local")
        .map(|(h, reason, _)| (h, reason))
        .collect()
}

/// How many of `s`'s own unexported records it set aside (origin `local`).
fn local_set_aside(s: &Store) -> usize {
    (s.quarantined_for_test().into_iter())
        .filter(|(_, _, origin)| origin == "local")
        .count()
}

proptest! {
    #![proptest_config(config(24))]
    #[test]
    fn props_devices_concurrent(
        servers in 2usize..4,
        steps in prop::collection::vec(step(), 6..24),
    ) {
        let e = is::env();
        // Server `a` makes the project and branches `x` and `y`, exports, and lets go.
        let mut a = e.create("a");
        is::commit(&mut a, "t0", vec![is::asset("/m/0.mov")]);
        let mut branches = vec![MAIN.to_string()];
        for (k, name) in ["x", "y"].into_iter().enumerate() {
            let id = is::write_retrying(&mut a, |s| {
                s.create_branch(BranchCreate {
                    tx_id: format!("mk{k}"),
                    author: "test".into(),
                    name: Some(name.into()),
                    from: MAIN.into(),
                    at: None,
                    dry_run: false,
                    args_hash: None,
                })
                .map(|c| c.branch.id)
                .map_err(CoreError::from)
            });
            branches.push(id);
        }
        e.flush(&mut a);
        a.close().unwrap();
        let names = ["a", "b", "c"];
        let stores: Vec<Store> = names[..servers].iter().map(|n| e.open(n)).collect();
        let hashes: Vec<String> = stores.iter().map(Store::device_hash_for_test).collect();
        let mut run = Run { e: &e, stores, hashes: hashes.clone(), branches, seen: Seen::default(), n: 0 };
        // Each server writes its own branch first: different branches held at once.
        for i in 0..servers {
            let own = run.branches[i % 3].clone();
            run.commit(i, &own)?;
        }
        run.observe()?;
        for i in 0..servers {
            let own = &run.branches[i % 3];
            prop_assert!(
                matches!(run.stores[i].lease_state_of(own), LeaseState::Held { .. }),
                "server {} does not hold its own branch beside the others: {:?}",
                i,
                run.stores[i].lease_state_of(own)
            );
        }
        // A forced idle release: everything exported and nothing bound, every lease goes.
        for s in &mut run.stores {
            e.flush(s);
        }
        run.step(&Step::Idle)?;
        for (i, s) in run.stores.iter().enumerate() {
            for b in &run.branches {
                prop_assert!(
                    !matches!(s.lease_state_of(b), LeaseState::Held { .. }),
                    "server {} still holds {} past the idle window", i, b
                );
            }
        }
        // A forced loss: server 0 takes `main` again, and a foreign holder takes it over.
        run.commit(0, MAIN)?;
        run.step(&Step::Lose { b: 0 })?;
        for st in &steps {
            run.step(st)?;
        }
        run.drain()?;
        for _ in 0..3 {
            e.advance(3);
            run.poll_all();
        }
        run.observe()?;

        // The folder names one writer per `(branch, epoch)`, the one that held it.
        let dot = e.dir.join(".finisher");
        let mut by_hash: BTreeMap<(String, u64), String> = BTreeMap::new();
        for (k, who, what) in folder_epochs(&dot) {
            let was = by_hash.entry(k.clone()).or_insert_with(|| who.clone()).clone();
            prop_assert_eq!(&was, &who, "{:?}: two writers in the folder ({})", k, what);
            if let Some(&i) = run.seen.holders.get(&k) {
                let held_by = if i == FOREIGN { "b".repeat(64) } else { hashes[i].clone() };
                prop_assert_eq!(&who, &held_by, "{:?}: the {} is not its holder's", k, what);
            }
        }

        // A fresh follower; every server and it converge.
        let mut f = e.open("f");
        for _ in 0..3 {
            e.advance(3);
            e.poll(&mut f);
        }
        prop_assert!(f.status().waiting.is_empty(), "{:?}", f.status().waiting);
        let want = heads(&f);
        for (i, s) in run.stores.iter().enumerate() {
            prop_assert_eq!(heads(s), want.clone(), "server {} against the follower", i);
            prop_assert_eq!(shared_quarantine(s), shared_quarantine(&f), "the quarantine of server {}", i);
            // Each record it set aside alone is one of its acknowledged writes, set aside.
            let own = (run.seen.accepted.iter())
                .filter(|(id, w, ..)| *w == i && matches!(s.tx_status(id).unwrap(), TxStatus::SetAside { .. }))
                .count();
            prop_assert_eq!(local_set_aside(s), own, "server {}'s own set-aside records", i);
            let v = s.verify();
            prop_assert!(v.ok, "server {i}: {v:?}");
        }
        let v = f.verify();
        prop_assert!(v.ok, "{v:?}");
        // Every acknowledged write is on the history, or set aside in its writer's quarantine.
        for (id, i, b, epoch) in &run.seen.accepted {
            match run.stores[*i].tx_status(id).unwrap() {
                TxStatus::Committed(_) => prop_assert!(
                    matches!(f.tx_status(id).unwrap(), TxStatus::Committed(_)),
                    "{id} (server {i}, {b} at {epoch}) is not on the follower's history"
                ),
                TxStatus::SetAside { .. } => {}
                TxStatus::Unknown => prop_assert!(false, "{id} (server {i}, {b} at {epoch}) is gone"),
            }
        }
        prop_assert!(!run.seen.accepted.is_empty(), "nothing was accepted");
        for s in run.stores {
            s.close().unwrap();
        }
    }
}
