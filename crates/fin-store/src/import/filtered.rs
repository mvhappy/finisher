//! D2's inline import pass (spec 4 §4.9.3 "The ordering rule is per branch"; U2 stage 3 Task 7,
//! D2 (a)): a write that has just acquired branch `b` (or finds `b`'s block due to lift) runs the
//! ordinary pass filtered to `b` and its ancestor chain, so it need not wait for the next poll.
//!
//! It is the ordinary pass ([`super::read`], [`super::pass`]) with a branch filter, never a
//! second import path: the plan lists only the chain's `segments/<c>/` directories (one
//! uncached listing each, nothing hydrated, no project file, `devices/` or lease files read),
//! and the branch loop resolves only the chain's branches, against the same skip cache and the
//! same epoch rule. Its bound: it applies nothing (one writing import path, the full pass). Its
//! transaction (deferred: a check takes no write lock it does not need) is always rolled back.
//! `b` counts as caught up when (Fable's ruling on Task 7):
//! 1. resolving `b` itself changes nothing: no record of `b` to apply, `b` not learnt, rewound
//!    or marked (no database change during `b`'s own iteration);
//! 2. every branch of the chain resolves with no error, no fork and nothing newer, and nothing
//!    waiting that could reach `b` (`b`'s own, or an ancestor's below the fork its child in the
//!    chain takes, [`Link`]), and on a sync folder nothing is arriving under `segments/<b>/`;
//! 3. nothing is rewound, and nothing changes outside the branches' iterations.
//!
//! A strict ancestor's harmless append (records past the fork point not imported yet) does not
//! hold `b` back: the next poll imports it. Anything else leaves the block for the next poll's
//! full pass. Nothing it found is kept but the scanner's verified files.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::TransactionBehavior;

use super::{ctx, pass, read};
use crate::folder::FolderKey;
use crate::{Head, Store, StoreError};

/// An inline pass planned ([`Store::inline_plan`]), to read and finish.
pub(crate) struct InlinePlan {
    plan: super::ImportPlan,
    chains: InlineChains,
}

/// The chains an inline pass resolves ([`Store::inline_finish`]).
pub(crate) struct InlineChains {
    all: BTreeSet<String>,
    chains: Vec<(String, Vec<Link>)>,
}

impl InlinePlan {
    /// Its folder I/O (the chain's listings and decodes), without the store.
    pub(crate) fn read(self) -> (read::ImportRead, InlineChains) {
        (self.plan.read(), self.chains)
    }
}

/// How many parent links an ancestor chain follows at most (a corrupt index must not loop).
const MAX_CHAIN: usize = 256;

impl Store {
    /// `branch` and its ancestors in the branch index, `branch` first (its fork points are in
    /// them).
    pub(crate) fn chain_of(&self, branch: &str) -> Vec<Link> {
        let head = |b: &str| crate::db::latest_rev(&self.conn, b).ok().flatten();
        let mut chain = vec![Link {
            branch: branch.to_string(),
            fork: None,
            head: head(branch).unwrap_or(0),
            known: head(branch).is_some(),
        }];
        let mut at = branch.to_string();
        for _ in 0..MAX_CHAIN {
            match crate::branch::index::get(&self.conn, &at) {
                Ok(Some(i)) => match i.parent {
                    Some(p) if !chain.iter().any(|l| l.branch == p) => {
                        chain.push(Link {
                            head: head(&p).unwrap_or(0),
                            known: head(&p).is_some(),
                            branch: p.clone(),
                            fork: Some(i.fork_seq),
                        });
                        at = p;
                    }
                    _ => break,
                },
                _ => break,
            }
        }
        chain
    }

    /// Whether the last import pass resolved every branch of `chain` with nothing waiting that
    /// can reach its first branch ([`Link::waits`]) and no error. A branch it gave no verdict
    /// counts only when the database knows it and its directory showed no segment
    /// ([`Link::unresolved`]).
    pub(crate) fn settled(&self, chain: &[Link]) -> bool {
        chain
            .iter()
            .all(|l| match self.import.cache.get(&l.branch) {
                Some((_, v)) => !l.waits(v) && v.error.is_none(),
                None => {
                    let listed = self.import.segrefs().any(|s| s.header().branch == l.branch);
                    !l.unresolved(listed)
                }
            })
    }

    /// D2's inline pass (module docs) for `branches` (one pass for all of them): the
    /// branches whose chain it found clean.
    pub(crate) fn inline_pass(
        &mut self,
        branches: &[String],
    ) -> Result<BTreeSet<String>, StoreError> {
        let (read, chains) = self.inline_plan(branches)?.read();
        self.inline_finish(chains, read)
    }

    /// The inline pass's plan, under the store; its read ([`InlinePlan::read`]) needs no store
    /// (a write's folder phase runs it without, `crate::write::phase`).
    pub(crate) fn inline_plan(&mut self, branches: &[String]) -> Result<InlinePlan, StoreError> {
        let chains: Vec<(String, Vec<Link>)> = branches
            .iter()
            .map(|b| (b.clone(), self.chain_of(b)))
            .collect();
        let all: BTreeSet<String> = chains
            .iter()
            .flat_map(|(_, c)| c.iter().map(|l| l.branch.clone()))
            .collect();
        let mut plan = self.import_plan()?;
        plan.only = Some(crate::tick::in_id_order(&all));
        plan.fences.retain(|f| all.contains(f.branch()));
        self.import.inline_passes += 1;
        Ok(InlinePlan {
            plan,
            chains: InlineChains { all, chains },
        })
    }

    /// The inline pass's resolution of what its read found, under the store: the branches
    /// whose chain it found clean (none when something changed what it read against since its
    /// plan, `Phase::io_gen`).
    pub(crate) fn inline_finish(
        &mut self,
        c: InlineChains,
        read: read::ImportRead,
    ) -> Result<BTreeSet<String>, StoreError> {
        self.inline_resolve(read, &c.all, &c.chains)
    }

    /// The inline pass's resolution, rolled back (module docs).
    fn inline_resolve(
        &mut self,
        read: read::ImportRead,
        all: &BTreeSet<String>,
        chains: &[(String, Vec<Link>)],
    ) -> Result<BTreeSet<String>, StoreError> {
        let read::ImportRead {
            scanner,
            fences,
            io_gen,
            folder,
            ..
        } = read;
        // Its cache holds verified write-once files, valid whatever the verdict: the chain's
        // entries join the store's cache, never replacing a newer one a tick pass left.
        self.import.scanner.adopt_dirs(scanner);
        let mut clean = BTreeSet::new();
        let Ok(folder) = folder else {
            return Ok(clean);
        };
        if io_gen != self.phase.io_gen || folder.newer || !folder.foreign_genesis.is_empty() {
            return Ok(clean);
        }
        let read::Folder {
            report,
            mut by_branch,
            held,
            ..
        } = folder;
        let held: BTreeMap<String, u64> = held
            .into_iter()
            .filter(|(b, e)| {
                fences
                    .iter()
                    .any(|f| f.branch() == b && f.is_current(&self.export.leases))
                    && self.export.leases.quick_check(b) == Ok(*e)
            })
            .collect();
        let kind = self.import.kind;
        let arriving: BTreeSet<&String> = chains
            .iter()
            .map(|(b, _)| b)
            .filter(|b| {
                let Ok(dir) = FolderKey::segments(b) else {
                    return false;
                };
                let dir = self.folder.describe(&dir);
                kind.is_sync()
                    && report
                        .not_arrived
                        .iter()
                        .any(|(p, why)| crate::scan::arriving(*why) && p.starts_with(&dir))
            })
            .collect();
        let lease_top = self.import.lease_top.clone();
        let Store {
            conn,
            heads,
            import,
            server_id,
            project_id,
            ..
        } = self;
        // Only copies: what the rolled-back transaction refreshes never reaches the store.
        let mut chain_heads: HashMap<String, Head> = heads
            .get_mut()
            .iter()
            .filter(|(b, _)| all.contains(*b))
            .map(|(b, h)| (b.clone(), h.clone()))
            .collect();
        let txn = conn.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let mut ctx = ctx::Ctx::new(
            &txn,
            (project_id, server_id),
            crate::commit::now_ms(),
            &import.seeds,
        )?;
        #[cfg(any(test, feature = "test-hooks"))]
        let mut no_fault = false;
        let out = pass::resolve_branches(
            &txn,
            &mut ctx,
            &import.cache,
            #[cfg(any(test, feature = "test-hooks"))]
            &mut no_fault,
            &mut chain_heads,
            &mut by_branch,
            &held,
            &lease_top,
            kind,
            Some(all),
        )?;
        drop(ctx);
        txn.rollback()?;
        if !out.rewound.is_empty() || out.changed_outside {
            return Ok(clean);
        }
        let applied: BTreeSet<&str> = out.applied.iter().map(|c| c.tx.branch.as_str()).collect();
        for (b, chain) in chains {
            let own = !out.changed_in.contains(b) && !applied.contains(b.as_str());
            let resolved = chain.iter().all(|l| match out.cache.get(&l.branch) {
                Some((_, v)) => !l.waits(v) && v.error.is_none() && v.fork.is_none() && !v.newer,
                None => !l.unresolved(out.dirs.get(&l.branch).is_some_and(|d| !d.is_empty())),
            });
            if own && resolved && !arriving.contains(b) {
                clean.insert(b.clone());
            }
        }
        Ok(clean)
    }

    /// Test hook: how many inline passes (D2) this store has run.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn inline_passes_for_test(&self) -> u64 {
        self.import.inline_passes
    }
}

/// One branch of an ancestor chain ([`Store::chain_of`]).
pub(crate) struct Link {
    pub(crate) branch: String,
    /// For an ancestor: the seq its child in the chain forks at.
    fork: Option<u64>,
    /// Its highest seq in the database when the chain was read.
    head: u64,
    /// Whether the database knew it then.
    known: bool,
}

impl Link {
    /// Whether a branch a pass gave no verdict is still to be resolved: the database does not
    /// know it (another device's branch not imported yet, its first record waiting), or its
    /// directory holds segments (`listed`) no verdict covered.
    fn unresolved(&self, listed: bool) -> bool {
        !self.known || listed
    }

    /// Whether `v`'s waiting segments can reach the chain's first branch: its own always; an
    /// ancestor's only while the database lacks its rows up to the fork its child takes (a
    /// gap above the fork point is no part of the child's state).
    fn waits(&self, v: &super::Verdict) -> bool {
        !v.waiting.is_empty() && self.fork.is_none_or(|f| self.head < f)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Verdict, Link};

    fn link(fork: Option<u64>, head: u64) -> Link {
        Link {
            branch: "x".into(),
            fork,
            head,
            known: true,
        }
    }

    #[test]
    fn an_ancestors_gap_reaches_its_child_only_below_the_fork() {
        let waiting = Verdict {
            waiting: vec!["seg".into()],
            ..Verdict::default()
        };
        let none = Verdict::default();
        // The branch itself: any gap.
        assert!(link(None, 9).waits(&waiting));
        assert!(!link(None, 9).waits(&none));
        // An ancestor whose rows reach the fork: a gap above it is harmless.
        assert!(!link(Some(3), 3).waits(&waiting));
        assert!(!link(Some(3), 7).waits(&waiting));
        // One whose rows stop below the fork (`head < fork`): the gap can reach the child.
        assert!(link(Some(3), 2).waits(&waiting));
        assert!(!link(Some(3), 2).waits(&none));
    }
}
