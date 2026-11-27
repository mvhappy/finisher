//! D2's inline import pass (spec 4 §4.9.3 "The ordering rule is per branch"; U2 stage 3 Task 7,
//! D2 (a)): a write that has just acquired branch `b` (or finds `b`'s block due to lift) runs the
//! ordinary pass filtered to `b` and its ancestor chain, so it need not wait for the next poll.
//!
//! It is the ordinary pass ([`super::read`], [`super::pass`]) with a branch filter, never a
//! second import path: the plan lists only the chain's `segments/<c>/` directories (one
//! uncached listing each, nothing hydrated, no project file, `devices/` or lease files read),
//! and the branch loop resolves only the chain's branches, against the same skip cache and the
//! same epoch rule. Its bound: it applies nothing. Its transaction is always rolled back, and
//! the pass counts as clean only when resolving the chain would change nothing in the database
//! (no record to apply, no row to mark, set aside or rewind, no branch to learn) and every
//! chain branch resolves with nothing waiting, no fork and no error; on a sync folder also
//! nothing arriving under `segments/<b>/`. Anything else (a segment of the chain not yet
//! imported, the sync gate closed) leaves the block for the next poll's full pass, which
//! imports it. Nothing it found is kept but the scanner's verified files.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::TransactionBehavior;

use super::{ctx, pass, read};
use crate::folder::FolderKey;
use crate::scan::NotArrivedWhy;
use crate::{Head, Store, StoreError};

/// How many parent links an ancestor chain follows at most (a corrupt index must not loop).
const MAX_CHAIN: usize = 256;

impl Store {
    /// `branch` and its ancestors in the branch index, `branch` first (its fork points are in
    /// them).
    pub(crate) fn chain_of(&self, branch: &str) -> Vec<String> {
        let mut chain = vec![branch.to_string()];
        let mut at = branch.to_string();
        for _ in 0..MAX_CHAIN {
            match crate::branch::index::get(&self.conn, &at) {
                Ok(Some(i)) => match i.parent {
                    Some(p) if !chain.contains(&p) => {
                        chain.push(p.clone());
                        at = p;
                    }
                    _ => break,
                },
                _ => break,
            }
        }
        chain
    }

    /// Whether the last import pass resolved every branch of `chain` with nothing waiting and
    /// no error (a branch it did not resolve had nothing of its own to resolve).
    pub(crate) fn settled(&self, chain: &[String]) -> bool {
        chain.iter().all(|b| {
            self.import
                .cache
                .get(b)
                .is_none_or(|(_, v)| v.waiting.is_empty() && v.error.is_none())
        })
    }

    /// D2's inline pass (module docs) for `branches` (one pass for all of them): the
    /// branches whose chain it found clean.
    pub(crate) fn inline_pass(
        &mut self,
        branches: &[String],
    ) -> Result<BTreeSet<String>, StoreError> {
        let chains: Vec<(String, Vec<String>)> = branches
            .iter()
            .map(|b| (b.clone(), self.chain_of(b)))
            .collect();
        let all: BTreeSet<String> = chains.iter().flat_map(|(_, c)| c.iter().cloned()).collect();
        let mut plan = self.import_plan()?;
        plan.only = Some(crate::tick::in_id_order(&all));
        plan.fences.retain(|f| all.contains(f.branch()));
        self.import.inline_passes += 1;
        let read = plan.read();
        self.inline_resolve(read, &all, &chains)
    }

    /// The inline pass's resolution, rolled back (module docs).
    fn inline_resolve(
        &mut self,
        read: read::ImportRead,
        all: &BTreeSet<String>,
        chains: &[(String, Vec<String>)],
    ) -> Result<BTreeSet<String>, StoreError> {
        let read::ImportRead {
            scanner,
            fences,
            io_gen,
            folder,
            ..
        } = read;
        // Its cache holds verified write-once files: valid whatever the verdict.
        self.import.scanner = scanner;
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
                    && report.not_arrived.iter().any(|(p, why)| {
                        matches!(
                            why,
                            NotArrivedWhy::Placeholder
                                | NotArrivedWhy::Incomplete
                                | NotArrivedWhy::Locked
                        ) && p.starts_with(&dir)
                    })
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
        let txn = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let before = txn.total_changes();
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
        let changed = ctx.changed
            || txn.total_changes() != before
            || !out.applied.is_empty()
            || !out.rewound.is_empty();
        drop(ctx);
        txn.rollback()?;
        if changed {
            return Ok(clean);
        }
        for (b, chain) in chains {
            let resolved = chain.iter().all(|c| {
                out.cache.get(c).is_none_or(|(_, v)| {
                    v.waiting.is_empty() && v.error.is_none() && v.fork.is_none() && !v.newer
                })
            });
            if resolved && !arriving.contains(b) {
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
