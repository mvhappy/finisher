//! The `warnings` of [`ProjectStatus`] and the helpers that build them (module docs of
//! [`super`]).

use super::{INCOMPLETE_POLLS, QuarantineSummary, Warning};
use crate::lease::SystemClock;
use crate::{Store, StoreError, db};

impl Store {
    /// Every warning of the status, in display order.
    pub(super) fn status_warnings(
        &self,
        quarantine: &QuarantineSummary,
        compaction: &crate::compact::CompactionStatus,
    ) -> Vec<Warning> {
        let f = &self.follow;
        let mut warnings = vec![];
        if let Some(u) = &self.mount.unsafe_cache {
            warnings.push(Warning {
                code: "MOUNT_CACHE_UNSAFE".into(),
                message: u.message(),
                details: Some(serde_json::json!({
                    "fsType": u.fstype,
                    "options": u.options,
                })),
                fix: Some(u.fix().into()),
            });
        }
        let mut warn = |code: &str, message: String| {
            warnings.push(Warning {
                code: code.to_string(),
                message,
                details: None,
                fix: None,
            });
        };
        if let Some(w) = &self.storage_warning {
            warn("STORAGE_OVERRIDE", w.clone());
        }
        if !SystemClock::counts_sleep() {
            warn("CLOCK_IGNORES_SLEEP", "this machine's monotonic clock does not count time asleep: after a sleep the lease relies on its record check and claims alone".into());
        }
        if quarantine.count > 0 {
            let mut m = format!(
                "{} record(s) set aside ({})",
                quarantine.count,
                quarantine
                    .reasons
                    .iter()
                    .map(|(r, n)| format!("{r}: {n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if quarantine.reasons.contains_key("DIVERGED_TAIL") {
                m.push_str("; DIVERGED_TAIL records are this server's own edits that lost to the project folder: they are kept and stay listed until recovered (fin project recover)");
            }
            m.push_str(
                "; fin project recover lists them and brings them back as recovered-* branches",
            );
            warn("QUARANTINE", m);
        }
        for (code, m) in rewind_warnings(&self.conn, &self.device_hash()).unwrap_or_default() {
            warn(code, m);
        }
        if let Some(m) = ignored_records(&self.conn).ok().flatten() {
            warn("BRANCH_RECORDS_IGNORED", m);
        }
        if !f.foreign.is_empty() {
            warn(
                "FOREIGN_FILES",
                format!(
                    "{} file(s) under .finisher are not Finisher's",
                    f.foreign.len()
                ),
            );
        }
        if !f.stuck.is_empty() {
            warn(
                "INCOMPLETE_FILES",
                format!(
                    "incomplete for more than {INCOMPLETE_POLLS} polls on a {} folder, where writes are atomic: {}",
                    self.storage_kind(),
                    f.stuck.join(", ")
                ),
            );
        }
        let now = self.ctl.now();
        let mut locked: Vec<String> = f
            .locked
            .iter()
            .filter(|p| crate::verify::locked_too_long(Some(&self.damage.borrow()), p, now))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if !locked.is_empty() {
            locked.sort();
            warn(
                "LOCKED_FILES",
                format!(
                    "unreadable for 60 s or more (held open by another program, pending deletion while another client holds it, or no permission): {}",
                    locked.join(", ")
                ),
            );
        }
        if let Some(why) = &self.identity_note {
            warn(
                "SERVER_ID_RENEWED",
                format!("this server has a new server id: {why}"),
            );
        }
        if let Some(e) = &self.ctl.check_error {
            warn("LEASE_CHECK", e.clone());
        }
        for (copy, errors) in self.unacknowledged_salvages() {
            warn(
                "SALVAGE_INCOMPLETE",
                format!(
                    "a rebuild could not read all of the old database {copy} ({}), so edits that never reached the project folder may be missing from quarantine; it is kept for recovery until acknowledged",
                    errors.first().cloned().unwrap_or_default()
                ),
            );
        }
        if let Some(r) = self.last_rebuild() {
            let mut m = format!(
                "the database was rebuilt from the project folder ({}): {} record(s)",
                r.reason, r.records
            );
            if r.salvaged > 0 {
                m.push_str(&format!(
                    ", {} row(s) salvaged from the old database into quarantine (SALVAGED: edits that never reached the folder)",
                    r.salvaged
                ));
            }
            if let Some(p) = &r.corrupt_copy {
                m.push_str(&format!("; the old database is kept as {}", p.display()));
            }
            if !r.verify.ok {
                m.push_str("; fin project verify reports problems");
            }
            warn("DB_REBUILT", m);
            if r.missing_from_folder > 0 {
                warn(
                    "MISSING_FROM_FOLDER",
                    format!(
                        "{} exported record(s) of the old database are no longer in the project folder (damaged or deleted segment files): set aside in quarantine",
                        r.missing_from_folder
                    ),
                );
            }
        }
        if self.storage_kind().is_sync() && f.arriving() {
            warn(
                "SYNC_ARRIVING",
                format!(
                    "{} segment file(s) are still arriving from the sync client; after taking the lease the project stays CATCHING_UP until they are in (on a sync folder the 10 s wait does not bound how late another machine's edits arrive)",
                    f.arriving_files.len()
                ),
            );
        }
        if !f.project_file_copies.is_empty() {
            warn(
                "PROJECT_FILE_CONFLICT",
                format!(
                    "a sync client made a conflict copy of finisher.project.json: {} (this file is used; compare and delete the copy)",
                    f.project_file_copies.join(", ")
                ),
            );
        }
        if let Some(m) = self.segments_missing(now) {
            warn("SEGMENTS_MISSING", m);
        }
        for p in compaction.pending.iter().filter(|p| p.state == "abandoned") {
            warn(
                "COMPACTION_ABANDONED",
                format!(
                    "compaction {} was abandoned: {}; every file it names is kept (fin project compact checks it again; still abandoned after another grace period, the manifest is removed)",
                    p.manifest,
                    p.reason.clone().unwrap_or_default()
                ),
            );
        }
        if let Ok(seeds) = crate::diffs::seeds_differ(&self.conn)
            && !seeds.is_empty()
        {
            let failed = crate::db::meta(&self.conn, crate::diffs::SEED_REBUILD_FAILED)
                .ok()
                .flatten();
            let when = match &failed {
                Some(code) => format!("its rebuild from the log alone failed ({code})"),
                None => "it is rebuilt from the log alone while the project stays open (once the server is quiet and every record is exported), or at the next open".to_string(),
            };
            // Those branches and their descendants are read-only, `CATCHING_UP` (#578).
            let read_only: Vec<String> = crate::db::branches(&self.conn)
                .unwrap_or_default()
                .into_iter()
                .filter(|b| matches!(crate::diffs::catching_up(&self.conn, b), Ok(Some(_))))
                .collect();
            warnings.push(Warning {
                code: "SEED_DIFFERS".into(),
                message: format!(
                    "the folder snapshot this database was rebuilt from differs from the log's replay ({}): the state and history from there on come from the snapshot; those branches and their descendants ({}) are read-only (CATCHING_UP), and their compaction, and every seed supersede, waits (reason seed) until the rebuild; {when}",
                    seeds
                        .iter()
                        .map(|(b, s)| format!("{b} at seq {s}"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    read_only.join(", ")
                ),
                details: Some(match &failed {
                    Some(code) => serde_json::json!({ "seqs": seeds, "rebuildFailed": code, "compactionWaits": true, "readOnly": read_only }),
                    None => {
                        let (waits, discarded) = self.seed_rebuild_waits();
                        let rebuild = if waits { "waiting" } else { "due" };
                        serde_json::json!({ "seqs": seeds, "rebuild": rebuild, "discarded": discarded, "compactionWaits": true, "readOnly": read_only })
                    }
                }),
                fix: Some(
                    match failed {
                        Some(_) => "run fin project rebuild (it takes no snapshot); fin project verify shows the difference",
                        None => "wait for the rebuild (or run fin project rebuild); fin project verify shows the difference",
                    }
                    .into(),
                ),
            });
        }
        // A background replay that keeps failing leaves the diffs pending: compaction waits
        // on it with no end of its own (#577).
        if let (Some((failed, code)), Ok(pending)) = (
            self.phase.replay_failed.as_ref(),
            crate::diffs::pending_all(&self.conn),
        ) && !pending.is_empty()
        {
            warnings.push(Warning {
                code: "SEED_UNCOMPARED".into(),
                message: format!(
                    "the replay that compares the folder snapshots this database was rebuilt from with the log is pending ({}), and its last step, on {failed}, failed ({code}): until it runs, compaction of those branches and their descendants, and every seed supersede, waits (reason seed)",
                    seqs(&pending)
                ),
                details: Some(serde_json::json!({
                    "seqs": pending, "branch": failed, "replayFailed": code,
                    "compactionWaits": true,
                })),
                fix: Some(
                    "run fin project rebuild (it takes no snapshot while a seed is uncompared, and replays the log); the replay is tried again at every poll"
                        .into(),
                ),
            });
        }
        // A seed a partial replay could not compare: the supersede waits on it (#577).
        if let Ok(partial) = crate::diffs::seeds_partial(&self.conn)
            && !partial.is_empty()
        {
            warnings.push(Warning {
                code: "SEED_PARTIAL".into(),
                message: format!(
                    "the folder snapshots this database was rebuilt from could not be compared with the log, which holds records this Finisher reads only in part ({}): the seed supersede of those branches and their descendants waits (reason seed)",
                    seqs(&partial)
                ),
                details: Some(serde_json::json!({ "seqs": partial, "supersedeWaits": true })),
                fix: Some(
                    "update Finisher, then run fin project rebuild: it replays the log in full and compares the snapshot"
                        .into(),
                ),
            });
        }
        warnings.extend(crate::devices::warnings(
            &self.conn,
            &self.project_id,
            &self.server_id,
            crate::devices_now(),
        ));
        // A branch this Finisher reads only in part is read-only here (arch D39).
        for branch in db::branches(&self.conn).unwrap_or_default() {
            if let Some(mark) = self.partial_of(&branch) {
                let e = fin_core::CoreError::from(mark.refusal(&branch));
                warnings.push(Warning {
                    code: e.code,
                    message: e.message,
                    details: Some(e.details),
                    fix: e.fix,
                });
            }
        }
        warnings
    }
}

/// How long the import waits for a missing segment before `SEGMENTS_MISSING` (module docs of
/// [`super`]) on a `kind` folder whose directory-cache window is `window`: a sync client may
/// deliver a file minutes after the next one; elsewhere 60 s, or the window when a listing may
/// miss a new file longer than that (a Linux NFS mount: 65 s by default).
pub(crate) fn missing_after(
    kind: crate::storage_kind::StorageKind,
    window: std::time::Duration,
) -> std::time::Duration {
    if kind.is_sync() {
        std::time::Duration::from_secs(600)
    } else {
        window.max(std::time::Duration::from_secs(60))
    }
}

impl Store {
    /// `SEGMENTS_MISSING` (module docs of [`super`]): what this server re-wrote, and what the
    /// import has waited for too long. The message holds no running time: a status that
    /// changes on every poll would be a status event on every poll.
    fn segments_missing(&self, now: std::time::Instant) -> Option<String> {
        let shown = crate::export::RESTORED_SHOWN_FOR;
        let restored: Vec<&str> = self
            .export
            .restore
            .restored
            .iter()
            .filter(|(_, at)| now.saturating_duration_since(*at) < shown)
            .map(|(n, _)| n.as_str())
            .collect();
        let after = missing_after(self.storage_kind(), self.dir_cache().window);
        let mut lost: Vec<String> = self
            .follow
            .waiting_for(now)
            .filter(|(_, d)| *d >= after)
            .map(|(h, _)| short(h).to_string())
            .collect();
        lost.sort();
        let mut parts = vec![];
        if !restored.is_empty() {
            parts.push(format!(
                "{} segment file(s) vanished from the project folder and were re-written from this server's database: {}",
                restored.len(),
                restored.join(", ")
            ));
        }
        if !lost.is_empty() {
            parts.push(format!(
                "the history has waited over {} s for {} segment file(s) missing from the project folder: {}; the server that holds them re-writes them while it holds the lease; if none does, put them back under .finisher/segments (a backup or another copy of the folder)",
                after.as_secs(),
                lost.len(),
                lost.join(", ")
            ));
        }
        (!parts.is_empty()).then(|| parts.join("; "))
    }
}

/// The first 12 hex digits of a `blake3:` hash.
fn short(hash: &str) -> &str {
    let hex = hash.strip_prefix("blake3:").unwrap_or(hash);
    hex.get(..12).unwrap_or(hex)
}

/// The quarantine summary, read again only when the database changed since the last one: by
/// this connection (`total_changes`) or another (`PRAGMA data_version`).
pub(super) fn quarantine_summary(
    conn: &rusqlite::Connection,
    seen: &std::cell::RefCell<Option<((i64, u64), QuarantineSummary)>>,
) -> Result<QuarantineSummary, StoreError> {
    let version: i64 = conn.query_row("PRAGMA data_version", [], |r| r.get(0))?;
    let key = (version, conn.total_changes());
    if let Some((k, s)) = seen.borrow().as_ref()
        && *k == key
    {
        return Ok(s.clone());
    }
    let s = summary(conn)?;
    *seen.borrow_mut() = Some((key, s.clone()));
    Ok(s)
}

/// Current rows by origin and reason (index `quarantine_counted`), less the rows recovered or
/// dismissed (plan 4B Decision 5; `recover::marks`): its cost follows those, not the
/// quarantine's size.
fn summary(conn: &rusqlite::Connection) -> Result<QuarantineSummary, StoreError> {
    let mut counts: std::collections::BTreeMap<(String, String), i64> = {
        let mut stmt = conn.prepare_cached(
            "SELECT origin, reason, COUNT(*) FROM quarantine WHERE current = 1
             GROUP BY origin, reason",
        )?;
        let rows = stmt.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let uncounted = crate::recover::uncounted(conn)?;
    let mut one = conn.prepare_cached(
        "SELECT origin, reason FROM quarantine WHERE tx_hash = ?1 AND current = 1",
    )?;
    for h in &uncounted {
        let row: Option<(String, String)> = one
            .query_map([h], |r| Ok((r.get(0)?, r.get(1)?)))?
            .next()
            .transpose()?;
        if let Some(k) = row
            && let Some(n) = counts.get_mut(&k)
        {
            *n -= 1;
        }
    }
    let mut s = QuarantineSummary::default();
    for ((origin, reason), n) in counts {
        let n = u32::try_from(n).unwrap_or(0);
        if n == 0 {
            continue;
        }
        s.count = s.count.saturating_add(n);
        if !s.origins.contains(&origin) {
            s.origins.push(origin);
        }
        *s.reasons.entry(reason).or_default() += n;
    }
    Ok(s)
}

/// `REWOUND` / `SPLIT_BRAIN_SUSPECTED`, one per rewind still shown (module docs).
fn rewind_warnings(
    conn: &rusqlite::Connection,
    server_id: &str,
) -> Result<Vec<(&'static str, String)>, StoreError> {
    let now = crate::commit::now_ms();
    let mut out = vec![];
    let listed: std::collections::HashSet<String> = db::branches(conn)?.into_iter().collect();
    // Every recorded rewind, also of a branch taken out whole since (an orphan): it was
    // that branch's, whatever holds the id now.
    for branch in crate::history::rewound_ids(conn)? {
        for r in crate::history::rewinds(conn, &branch)? {
            if !r.shown(now) {
                continue;
            }
            // Writers by device hash, first 8 hex (spec 4 §4.9.2 "Privacy").
            let list = |v: Vec<String>| {
                v.iter()
                    .map(|w| crate::devices::short(w))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let which = if r.retired {
                format!(
                    "an earlier branch {branch:?} (taken out whole; the id names another branch now)"
                )
            } else if !listed.contains(&branch) {
                format!("branch {branch:?} (taken out whole)")
            } else {
                format!("branch {branch:?}")
            };
            let mut m = if r.orphaned {
                format!(
                    "{which} was orphaned from rev {} (generation {}): the line it forked from lost to a line at epoch {}, so its {} record(s) written by {} at epoch {} are set aside (ORPHANED)",
                    r.from_rev,
                    r.generation,
                    r.winner_epoch,
                    r.count,
                    list(r.writers.clone()),
                    list(r.epochs.iter().map(u64::to_string).collect()),
                )
            } else if r.kind == "transferred" {
                format!(
                    "{which} was rewound from rev {} (generation {}): {} record(s) written by {} lost to a transfer of the branch to another device and are set aside (TRANSFERRED)",
                    r.from_rev,
                    r.generation,
                    r.count,
                    list(r.writers.clone()),
                )
            } else {
                format!(
                    "{which} was rewound from rev {} (generation {}): {} record(s) written by {} at epoch {} lost to a line at epoch {} and are set aside (SUPERSEDED)",
                    r.from_rev,
                    r.generation,
                    r.count,
                    list(r.writers.clone()),
                    list(r.epochs.iter().map(u64::to_string).collect()),
                    r.winner_epoch,
                )
            };
            if r.own > 0 {
                m.push_str(&format!(
                    "; {} of them are this server's own edits ({}), which other servers never applied",
                    r.own,
                    crate::devices::short(server_id)
                ));
            }
            let code = if r.split_brain() {
                m.push_str(&format!(
                    "; the lost records span {} segment(s) and {} s of commits: two servers may have written at once (shown until acknowledged)",
                    r.segments,
                    r.span_ms / 1000
                ));
                "SPLIT_BRAIN_SUSPECTED"
            } else {
                "REWOUND"
            };
            out.push((code, m));
        }
    }
    Ok(out)
}

/// `BRANCH_RECORDS_IGNORED`: `branch` and `branchSet` records in the log that took no effect
/// (plan 4B Decision 33): a `branch` record that lost its id to another server's (its
/// branch's records are set aside as `ID_COLLISION`), or one the branch index refuses.
fn ignored_records(conn: &rusqlite::Connection) -> Result<Option<String>, crate::StoreError> {
    let mut stmt = conn.prepare(
        "SELECT tx_id, branch, ignored FROM record_links WHERE ignored IS NOT NULL
         ORDER BY branch, seq",
    )?;
    let rows: Vec<(String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(None);
    }
    let list: Vec<String> = rows
        .iter()
        .take(5)
        .map(|(tx, b, why)| format!("{tx} on {b} ({why})"))
        .collect();
    let more = rows.len().saturating_sub(list.len());
    Ok(Some(format!(
        "{} branch record(s) took no effect: {}{}",
        rows.len(),
        list.join("; "),
        if more > 0 {
            format!("; and {more} more")
        } else {
            String::new()
        }
    )))
}

/// `branch at seq S, …` of a `meta` map by branch.
fn seqs(m: &std::collections::BTreeMap<String, u64>) -> String {
    m.iter()
        .map(|(b, s)| format!("{b} at seq {s}"))
        .collect::<Vec<_>>()
        .join(", ")
}
