//! The `id_counters` table (spec 4 §4.9.1, U2 stage 1): the id counters per namespace, one
//! row per `(tag, kind)` (`fin_core::IdKind`), loaded for one SQLite transaction and saved
//! back in it.
//!
//! Commit allocates only under the device's **current** namespace (`meta` `namespaceTag`,
//! set by [`crate::devices`] when the device claims it), minting `<prefix><n>_<tag>`. Each
//! namespace starts past the project's bare ids of that kind (the genesis `t1`, `t2`, `tl1`:
//! row tag `''`), so tracks start at `t3_<tag>` and timelines at `tl2_<tag>`.
//!
//! Replay never allocates, so after an import every namespace's row is raised past the ids
//! with its tag in the log ([`Counters::raise_to_log`], spec §3.3, restricted to one
//! namespace) and in quarantine ([`Counters::raise_to_quarantine`]). Rows of other devices'
//! tags are raised too but never allocated from, so another device's ids never move a counter
//! this device uses; and a rebuild that finds its namespace in the folder's claims finds its
//! counters already raised. Counters only ever go up: ids allocated by records that were later
//! set aside (a diverged tail) are never handed out again either. A missing row starts at 1.

use std::collections::{BTreeMap, BTreeSet};

use fin_core::ids::parse_id;
use fin_core::{CoreError, ID_KINDS, IdAlloc, IdKind, MemIds, Project};
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::db::{meta, parse_record, set_meta, to_i64, to_u64};

const N: usize = ID_KINDS.len();

/// `meta` key: the tag of the device's current namespace ([`crate::devices`]).
pub(crate) const NAMESPACE_TAG: &str = "namespaceTag";

fn kind_name(kind: IdKind) -> &'static str {
    match kind {
        IdKind::Asset => "asset",
        IdKind::Track => "track",
        IdKind::Clip => "clip",
        IdKind::Timeline => "timeline",
        IdKind::Branch => "branch",
        IdKind::Caption => "caption",
        IdKind::Graphic => "graphic",
        IdKind::Image => "image",
        IdKind::Adjustment => "adjustment",
        IdKind::Nested => "nested",
        IdKind::Marker => "marker",
        IdKind::Transition => "transition",
        IdKind::Bin => "bin",
        IdKind::Effect => "effect",
        IdKind::Link => "link",
        IdKind::Style => "style",
        IdKind::Keyframe => "keyframe",
        IdKind::Generator => "generator",
        IdKind::Mask => "mask",
    }
}

fn slot(kind: IdKind) -> usize {
    ID_KINDS.iter().position(|k| *k == kind).unwrap_or(0)
}

/// Where each kind starts in a fresh namespace: past the genesis ids.
fn genesis_seed() -> [u64; N] {
    let p = fin_core::new_project(
        String::new(),
        String::new(),
        fin_core::Rational::from_int(1),
    )
    .expect("a rate of 1 is valid");
    let mut mem = MemIds::after(&p);
    ID_KINDS.map(|k| parse_id(&mem.next(k), k.prefix()).map_or(1, |(n, _)| n))
}

/// Raises, per `(tag, kind)`, past the ids seen; saved by [`Raise::save`] (never lowering).
#[derive(Debug, Default)]
pub(crate) struct Raise {
    next: BTreeMap<(String, &'static str), u64>,
}

impl Raise {
    /// Raises the row of `id`'s tag and kind past it, if it is an id.
    pub(crate) fn saw(&mut self, id: &str) {
        for kind in ID_KINDS {
            if let Some((n, tag)) = parse_id(id, kind.prefix()) {
                let e = self
                    .next
                    .entry((tag.unwrap_or("").to_string(), kind_name(kind)))
                    .or_insert(1);
                *e = (*e).max(n.saturating_add(1));
            }
        }
    }

    pub(crate) fn save(&self, conn: &Connection) -> Result<(), StoreError> {
        for ((tag, kind), next) in &self.next {
            conn.execute(
                "INSERT INTO id_counters (tag, kind, next) VALUES (?1, ?2, ?3)
                 ON CONFLICT(tag, kind) DO UPDATE SET next = excluded.next
                 WHERE excluded.next > next",
                params![tag, kind, to_i64(*next)?],
            )?;
        }
        Ok(())
    }
}

/// Every tag the counters know: the namespaces whose ids the log or quarantine holds.
pub(crate) fn log_tags(conn: &Connection) -> Result<BTreeSet<String>, StoreError> {
    let mut stmt = conn.prepare("SELECT DISTINCT tag FROM id_counters WHERE tag != ''")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The allocator of the device's current namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Counters {
    tag: String,
    next: [u64; N],
}

impl Counters {
    /// Records the bare ids of `project` (the genesis): every namespace starts past them.
    pub(crate) fn seed(conn: &Connection, project: &Project) -> Result<(), StoreError> {
        let mut r = Raise::default();
        project.entity_ids().into_iter().for_each(|id| r.saw(id));
        r.save(conn)
    }

    /// The current namespace's counters. `NAMESPACE_UNCLAIMED` when the device has claimed
    /// none: [`crate::Store::write`] claims before a real write, and a dry run sets a
    /// provisional tag inside its rolled-back transaction.
    pub(crate) fn load(conn: &Connection) -> Result<Counters, StoreError> {
        let Some(tag) = meta(conn, NAMESPACE_TAG)? else {
            return Err(CoreError::new(
                "NAMESPACE_UNCLAIMED",
                "this server has claimed no id namespace in the project folder yet",
            )
            .into());
        };
        Counters::of_tag(conn, &tag)
    }

    /// The counters of namespace `tag` as this database holds them (its rows and the bare
    /// ids'), whether or not the device has claimed it: a plan under the tag a claim would take.
    pub(crate) fn of_tag(conn: &Connection, tag: &str) -> Result<Counters, StoreError> {
        let tag = tag.to_string();
        let mut next = genesis_seed();
        let mut stmt = conn.prepare("SELECT kind, next FROM id_counters WHERE tag IN ('', ?1)")?;
        let mut rows = stmt.query(params![tag])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            let n = to_u64(row.get(1)?)?;
            if let Some(k) = ID_KINDS.into_iter().find(|k| kind_name(*k) == kind) {
                let s = &mut next[slot(k)];
                *s = (*s).max(n);
            }
        }
        Ok(Counters { tag, next })
    }

    /// Counters of a namespace not claimed (and never saved): a listing's plan on a device
    /// that has written nothing yet. An empty `tag` is replaced before anything mints.
    pub(crate) fn unclaimed(tag: &str) -> Counters {
        Counters {
            tag: tag.to_string(),
            next: genesis_seed(),
        }
    }

    pub(crate) fn save(&self, conn: &Connection) -> Result<(), StoreError> {
        for kind in ID_KINDS {
            conn.execute(
                "INSERT INTO id_counters (tag, kind, next) VALUES (?1, ?2, ?3)
                 ON CONFLICT(tag, kind) DO UPDATE SET next = excluded.next
                 WHERE excluded.next > next",
                params![self.tag, kind_name(kind), to_i64(self.next[slot(kind)])?],
            )?;
        }
        Ok(())
    }
}

/// `meta` key: the highest seq of `branch` whose bindings [`Counters::raise_to_log`] has seen.
pub(crate) fn scanned_key(branch: &str) -> String {
    format!("idsScannedThrough.{branch}")
}

impl Counters {
    /// Raises every namespace's counters to (the highest id with its tag in the log and in
    /// `projects`) + 1, never lowering one, and saves them.
    ///
    /// "The log" is every record's `bindings` and the ids its `resolved` ops name (replay
    /// accepts literal ids), plus every branch name (branch ids), the index's ids and the
    /// branches `branch` and `branchSet` records name (`record_links.targets`). Each
    /// branch's rows are scanned once: `meta` `idsScannedThrough.<branch>` remembers the
    /// highest seq seen, so a follower importing every few seconds reads only the new rows.
    /// Removing rows ([`rewind_scan`]) moves it back. `projects` are the branch heads after
    /// the import (ids present without a binding: the rev-0 tracks and timeline).
    pub(crate) fn raise_to_log(conn: &Connection, projects: &[&Project]) -> Result<(), StoreError> {
        let mut c = Raise::default();
        let branches: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT branch FROM txs UNION SELECT branch FROM snapshots ORDER BY 1")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for branch in &branches {
            c.saw(branch);
            let from: u64 = meta(conn, &scanned_key(branch))?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut stmt = conn.prepare(
                "SELECT seq, record_bytes FROM txs WHERE branch = ?1 AND seq > ?2 ORDER BY seq",
            )?;
            let mut rows = stmt.query(params![branch, to_i64(from)?])?;
            let mut last = None;
            while let Some(row) = rows.next()? {
                let seq = to_u64(row.get(0)?)?;
                let bytes: Vec<u8> = row.get(1)?;
                // Bound ids, and literal ids in the resolved ops (replay accepts them).
                let record = parse_record(Some(seq), &bytes)?;
                for id in record.bindings.values() {
                    c.saw(id);
                }
                for op in &record.resolved {
                    for id in op.ids() {
                        c.saw(id);
                    }
                }
                last = Some(seq);
            }
            if let Some(last) = last {
                set_meta(conn, &scanned_key(branch), &last.to_string())?;
            }
        }
        // Branch ids: the index, and the branches `branch` and `branchSet` records name.
        for sql in [
            "SELECT id FROM branches",
            "SELECT targets FROM record_links WHERE kind IN ('branch', 'branchSet')
             AND targets IS NOT NULL",
        ] {
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            for v in rows {
                let v = v?;
                match serde_json::from_str::<Vec<String>>(&v) {
                    Ok(ids) => ids.iter().for_each(|id| c.saw(id)),
                    Err(_) => c.saw(&v),
                }
            }
        }
        for p in projects {
            p.entity_ids().into_iter().for_each(|id| c.saw(id));
        }
        c.save(conn)
    }
}

impl Counters {
    /// Raises every counter past the ids that quarantined records used (plan 4B Decision 28),
    /// so this server never hands out an id a set-aside record used: their bindings, the ids
    /// their resolved ops name and a `branch` record's `branchId`. Only rows added since
    /// `meta` `quarantineIdsScannedThrough` (the highest `quarantine.id` scanned) are read,
    /// so a pass that added none reads one row. Bytes that are no readable record (a
    /// malformed or newer one) still give their `bindings` and `branchId`. Never lowers.
    pub(crate) fn raise_to_quarantine(conn: &Connection) -> Result<(), StoreError> {
        let from: i64 = meta(conn, QUARANTINE_SCANNED)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut stmt =
            conn.prepare("SELECT id, record_bytes FROM quarantine WHERE id > ?1 ORDER BY id")?;
        let mut rows = stmt.query(params![from])?;
        let mut c = Raise::default();
        let mut last = None;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let bytes: Vec<u8> = row.get(1)?;
            last = Some(id);
            if let Ok(record) = parse_record(None, &bytes) {
                for op in &record.resolved {
                    for id in op.ids() {
                        c.saw(id);
                    }
                }
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                continue;
            };
            if let Some(b) = v.get("bindings").and_then(|b| b.as_object()) {
                b.values().filter_map(|x| x.as_str()).for_each(|x| c.saw(x));
            }
            if let Some(b) = v.get("branchId").and_then(|b| b.as_str()) {
                c.saw(b);
            }
        }
        if let Some(last) = last {
            set_meta(conn, QUARANTINE_SCANNED, &last.to_string())?;
        }
        c.save(conn)
    }
}

/// `meta` key: the highest `quarantine.id` [`Counters::raise_to_quarantine`] has scanned.
const QUARANTINE_SCANNED: &str = "quarantineIdsScannedThrough";

/// Rows of `branch` after `tip` were removed: the next [`Counters::raise_to_log`] scans
/// whatever takes their seqs. The counters themselves stay where they are.
pub(crate) fn rewind_scan(conn: &Connection, branch: &str, tip: u64) -> Result<(), StoreError> {
    let key = scanned_key(branch);
    let at: Option<u64> = meta(conn, &key)?.and_then(|v| v.parse().ok());
    if at.is_some_and(|at| at > tip) {
        set_meta(conn, &key, &tip.to_string())?;
    }
    Ok(())
}

impl IdAlloc for Counters {
    fn next(&mut self, kind: IdKind) -> String {
        let n = &mut self.next[slot(kind)];
        let id = format!("{}{}_{}", kind.prefix(), n, self.tag);
        *n += 1;
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE id_counters (tag TEXT NOT NULL, kind TEXT NOT NULL,
                 next INTEGER NOT NULL, PRIMARY KEY (tag, kind));",
        )
        .unwrap();
        c
    }

    #[test]
    fn a_namespace_starts_past_the_genesis_ids() {
        let c = db();
        let p = fin_core::new_project("p".into(), "n".into(), fin_core::Rational::from_int(30))
            .unwrap();
        Counters::seed(&c, &p).unwrap();
        assert_eq!(
            Counters::load(&c).unwrap_err().code(),
            "NAMESPACE_UNCLAIMED"
        );
        set_meta(&c, NAMESPACE_TAG, "7kq3").unwrap();
        let mut k = Counters::load(&c).unwrap();
        assert_eq!(
            ID_KINDS.map(|x| k.next(x)),
            [
                "a1", "t3", "c1", "tl2", "br1", "cap1", "g1", "img1", "adj1", "nst1", "m1", "tr1",
                "b1", "fx1", "lk1", "st1", "kf1", "gen1", "mk1"
            ]
            .map(|s| format!("{s}_7kq3"))
        );
    }

    #[test]
    fn counters_rise_only_with_their_own_tag_and_never_lower() {
        let c = db();
        set_meta(&c, NAMESPACE_TAG, "7kq3").unwrap();
        let mut r = Raise::default();
        for id in [
            "c9_zzzz", "c4_7kq3", "c2_7kq3", "br3_zzzz", "$x", "fx2_7kq3", "c5",
        ] {
            r.saw(id);
        }
        r.save(&c).unwrap();
        let mut k = Counters::load(&c).unwrap();
        // `c5` is bare: every namespace starts past it.
        assert_eq!(k.next(IdKind::Clip), "c6_7kq3");
        assert_eq!(k.next(IdKind::Branch), "br1_7kq3");
        assert_eq!(k.next(IdKind::Effect), "fx3_7kq3");
        k.save(&c).unwrap();
        let mut r = Raise::default();
        r.saw("c1_7kq3");
        r.save(&c).unwrap();
        assert_eq!(Counters::load(&c).unwrap().next(IdKind::Clip), "c7_7kq3");
        assert_eq!(
            log_tags(&c).unwrap().into_iter().collect::<Vec<_>>(),
            ["7kq3", "zzzz"]
        );
    }

    /// The `id_counters` rows are keyed by these names: one per kind, never renamed.
    #[test]
    fn kind_names_are_unique_and_frozen() {
        assert_eq!(
            ID_KINDS.map(kind_name),
            [
                "asset",
                "track",
                "clip",
                "timeline",
                "branch",
                "caption",
                "graphic",
                "image",
                "adjustment",
                "nested",
                "marker",
                "transition",
                "bin",
                "effect",
                "link",
                "style",
                "keyframe",
                "generator",
                "mask"
            ]
        );
    }
}
