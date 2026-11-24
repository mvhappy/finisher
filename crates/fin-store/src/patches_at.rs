//! [`Store::patches_page_at`] (arch D50, #320, design review 2026-11-19 P-3 and P-7): a page of
//! a branch's committed records as patches ([`fin_core::patch`]), for `patches.subscribe`'s
//! clients, which keep an id-indexed copy of the project and do not replay ops.

use fin_core::Project;
use fin_core::patch::{self, Flat, PatchRecord};

use crate::basis::Basis;
use crate::db;
use crate::{Generation, Store, StoreError, branch, branch_not_found, history};

/// A record whose patch is larger than this (its JSON, in bytes) is sent as a `resync` record
/// without values (P-7): the client reads `snapshot.get` instead.
const PATCH_RESYNC_BYTES: u64 = 4 << 20;

/// The raw rows a page reads at a time (S-2): a page cut by `max_bytes` reads at most this
/// many rows past its cut, and decodes none of them.
const ROWS_PER_READ: u64 = 16;

/// The page end states a store keeps (#366, design review 2026-11-20 K-3), across branches.
const PAGE_ENDS: usize = 4;

/// The state after the last record of a page that ended below the head (#366): a page starting
/// at that rev, at the same generation, with the same record there and on the same snapshot
/// basis (`crate::basis`: the state its first page started from rests on it), starts from it
/// instead of rebuilding it with [`Store::project_at`]. It is the log's replay: in a store
/// whose seeded snapshot differs from that (a `verify` failure), a rebuilt state may follow
/// the seed instead.
pub(crate) struct PageEnd {
    branch: String,
    rev: u64,
    generation: Generation,
    hash: Option<String>,
    basis: Basis,
    project: Project,
    flat: Flat,
}

/// A store's [`PageEnd`]s, oldest first, at most [`PAGE_ENDS`], one per branch and rev.
#[derive(Default)]
pub(crate) struct PageEnds(Vec<PageEnd>);

impl PageEnds {
    /// Takes out the entry for `branch` at `rev`, if any (a stale one is of no further use).
    fn take(&mut self, branch: &str, rev: u64) -> Option<PageEnd> {
        let i = self
            .0
            .iter()
            .position(|e| e.branch == branch && e.rev == rev)?;
        Some(self.0.remove(i))
    }

    fn put(&mut self, end: PageEnd) {
        self.0
            .retain(|e| e.branch != end.branch || e.rev != end.rev);
        if self.0.len() >= PAGE_ENDS {
            self.0.remove(0);
        }
        self.0.push(end);
    }
}

impl Store {
    /// At most `limit` committed records on `branch` (a reference) with `rev > after` (revs
    /// `after + 1 ..= after + limit`, as [`Store::ops_page_at`]), each as the patch between the
    /// states either side of its rev, with the branch's generation, read together. The page also
    /// stops before the record that would take its JSON past `max_bytes`, but always holds one
    /// record when there is one. A record whose patch is over 4 MiB of JSON is
    /// [`PatchRecord::resync`]. Below the fork the records are the ancestors' (each `branch`
    /// names the branch that holds it). An empty page: nothing above `after`.
    ///
    /// The state after `after` is the previous page's end state when this page continues it
    /// (same branch, rev and generation, and the same record at `after`: #366), else
    /// [`Store::project_at`]'s, whose errors are then this call's: `REV_UNAVAILABLE {reason:
    /// folded}` when the store can no longer rebuild it (after a compaction); a page that
    /// continues another does not decode the records at or below its start again (the page that
    /// ended there did). In a store whose seeded snapshot differs from its log's replay
    /// ([`Store::verify`]: `replay_matches_live` fails), the state at a rev depends on how it is
    /// derived (rewound from the head, replayed from a snapshot, or continued from a page), as
    /// `project_at`'s own does; a kept end state is the replay's. Each record is then replayed as the store replays its history, from its raw
    /// row: no record past the one that does not fit is replayed or decoded, and nothing is
    /// written (no pending diff is filled).
    pub fn patches_page_at(
        &self,
        branch: &str,
        after: u64,
        limit: u64,
        max_bytes: u64,
    ) -> Result<(Generation, Vec<PatchRecord>), StoreError> {
        let txn = self.conn.unchecked_transaction()?;
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        // As `project_at` does: a head the store cannot catch up with is this call's error
        // (`head_of` would answer the cached one), so a kept start state never hides it.
        let head = {
            let mut heads = self.heads.borrow_mut();
            crate::refresh(&self.conn, &mut heads, &id)?;
            heads.get(&id).map_or(0, |h| h.rev)
        };
        let through = after.saturating_add(limit.max(1)).min(head);
        let generation = history::generation(&txn, &id)?;
        let mut page = Vec::new();
        if through > after {
            let (mut project, mut flat, basis) =
                self.page_start(branch, &id, after, &generation)?;
            let (mut bytes, mut at) = (0u64, after);
            'page: while at < through {
                let hi = at.saturating_add(ROWS_PER_READ).min(through);
                for (holder, row) in branch::lineage::rows_between(&self.conn, &id, at, hi)? {
                    // A record's JSON is never empty: a full page takes no more.
                    if !page.is_empty() && bytes >= max_bytes {
                        break 'page;
                    }
                    let (applied, stored) = db::replay_row_record(&project, &holder, &row)?;
                    let next_flat = patch::flatten(&applied.project);
                    let diff = patch::diff(&flat, &next_flat);
                    let mut record = PatchRecord::from_record(&stored, Some(diff));
                    let mut size = json_len(&record)?;
                    if size > PATCH_RESYNC_BYTES {
                        record = PatchRecord::from_record(&stored, None);
                        size = json_len(&record)?;
                    }
                    if !page.is_empty() && bytes.saturating_add(size) > max_bytes {
                        break 'page;
                    }
                    bytes = bytes.saturating_add(size);
                    page.push(record);
                    (project, flat) = (applied.project, next_flat);
                }
                at = hi;
            }
            let end = after + page.len() as u64;
            // Kept below the head, on the basis its start rested on and the snapshot rows the
            // page passed (`Basis::carried`).
            let basis = if page.is_empty() || end >= head {
                None
            } else {
                basis.carried(&self.conn, end)?
            };
            if let Some(basis) = basis {
                let hash = branch::lineage::hash_at(&self.conn, &id, end)?;
                self.patch_ends.borrow_mut().put(PageEnd {
                    branch: id.clone(),
                    rev: end,
                    generation: generation.clone(),
                    hash,
                    basis,
                    project,
                    flat,
                });
            }
        }
        txn.commit()?;
        Ok((generation, page))
    }

    /// The state after `after` on branch `id` (`branch`: the reference asked for), its flat
    /// form and its basis: a kept page end state that matches, else rebuilt.
    fn page_start(
        &self,
        branch: &str,
        id: &str,
        after: u64,
        generation: &Generation,
    ) -> Result<(Project, Flat, Basis), StoreError> {
        let kept = self.patch_ends.borrow_mut().take(id, after);
        if let Some(end) = kept
            && end.generation == *generation
            && end.hash == branch::lineage::hash_at(&self.conn, id, after)?
            && end.basis.holds(&self.conn, id, after)?
        {
            return Ok((end.project, end.flat, end.basis));
        }
        let (project, basis) = self.state_basis_at(branch, id, after)?;
        let flat = patch::flatten(&project);
        Ok((project, flat, basis))
    }
}

fn json_len(record: &PatchRecord) -> Result<u64, StoreError> {
    Ok(serde_json::to_vec(record)?.len() as u64)
}

#[cfg(test)]
mod tests {
    use fin_core::{MarkerAdd, Rational, SCHEMA_VERSION, Tx};

    use super::{PAGE_ENDS, PageEnd};
    use crate::{MAIN, Store};

    fn store(dir: &std::path::Path, records: u64) -> Store {
        let mut s = Store::create(
            &dir.join("data"),
            &dir.join("p"),
            "Demo",
            Rational::from_int(30),
            None,
        )
        .unwrap();
        for i in 0..records {
            let op = MarkerAdd {
                id: format!("$m{i}"),
                timeline: "tl1".into(),
                at: Rational::from_int(1),
                duration: None,
                label: format!("m{i}"),
                color: None,
            };
            s.commit(Tx {
                tx_id: format!("t{i}"),
                author: "ann".into(),
                branch: MAIN.into(),
                base_rev: i,
                schema_version: SCHEMA_VERSION,
                args_hash: None,
                via: None,
                seen_rev: None,
                stack: None,
                subject: None,
                ops: vec![op.into()],
            })
            .unwrap();
        }
        s
    }

    fn kept(s: &Store) -> Vec<(String, u64)> {
        let ends = s.patch_ends.borrow();
        ends.0.iter().map(|e| (e.branch.clone(), e.rev)).collect()
    }

    #[test]
    fn a_page_that_reaches_the_head_keeps_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let s = store(tmp.path(), 3);
        s.patches_page_at(MAIN, 0, u64::MAX, u64::MAX).unwrap();
        assert_eq!(kept(&s), []);
        s.patches_page_at(MAIN, 0, 1, u64::MAX).unwrap();
        assert_eq!(kept(&s), [(MAIN.to_string(), 1)]);
        // Continued to the head: taken, nothing kept.
        s.patches_page_at(MAIN, 1, u64::MAX, u64::MAX).unwrap();
        assert_eq!(kept(&s), []);
        // An empty page keeps nothing either.
        s.patches_page_at(MAIN, 3, 1, u64::MAX).unwrap();
        assert_eq!(kept(&s), []);
    }

    /// Fifth review of batch 1 (O1): on a project with nothing above this model version, a
    /// page continuing a kept end checks its basis through the index: no snapshot row's JSON
    /// is read (or hashed).
    #[test]
    fn an_ordinary_page_continuation_reads_no_snapshot_json() {
        let tmp = tempfile::tempdir().unwrap();
        let s = store(tmp.path(), 6);
        s.patches_page_at(MAIN, 0, 2, u64::MAX).unwrap();
        assert_eq!(kept(&s), [(MAIN.to_string(), 2)]);
        let before = crate::db::snapshot_reads_for_test();
        let (_, page) = s.patches_page_at(MAIN, 2, 2, u64::MAX).unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(
            kept(&s),
            [(MAIN.to_string(), 4)],
            "continued from the kept end"
        );
        assert_eq!(crate::db::snapshot_reads_for_test(), before);
    }

    #[test]
    fn at_most_four_ends_are_kept_one_per_branch_and_rev() {
        let tmp = tempfile::tempdir().unwrap();
        let s = store(tmp.path(), 1);
        let (generation, project) = (s.generation_token(MAIN), s.project_at(MAIN, 0).unwrap());
        let end = |branch: &str, rev| PageEnd {
            branch: branch.into(),
            rev,
            generation: generation.clone(),
            hash: None,
            basis: crate::basis::Basis::unknown(),
            flat: fin_core::patch::flatten(&project),
            project: project.clone(),
        };
        let mut ends = s.patch_ends.borrow_mut();
        for rev in 1..=PAGE_ENDS as u64 + 1 {
            ends.put(end(MAIN, rev));
        }
        ends.put(end(MAIN, 3));
        ends.put(end("b", 3));
        let keys: Vec<_> = ends.0.iter().map(|e| (e.branch.as_str(), e.rev)).collect();
        assert_eq!(keys, [(MAIN, 4), (MAIN, 5), (MAIN, 3), ("b", 3)]);
        assert!(ends.take("b", 4).is_none());
        assert_eq!(ends.take("b", 3).map(|e| e.rev), Some(3));
        assert_eq!(ends.0.len(), 3);
    }
}
