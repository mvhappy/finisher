//! Branch authority (U2 stage 2, spec 4 §4.9.4 "Branch authority"): who may append to a
//! branch in this folder.
//!
//! - A branch's **effective appender** is its latest transfer on its resolved chain, else its
//!   `branch` record's `appender` ([`effective`]). Import has already set aside every transfer
//!   that is not valid (`crate::chain`), so the transfers in `txs` are the valid ones.
//! - `main` has no `branch` record: untransferred, its appender is the **home folder**, one
//!   whose project file has no `replicaOf`.
//! - This folder appends to a branch when the effective appender is a device hash claimed in
//!   its own `devices/` (claims and claim sets, [`Claims`]), or this device's own hash (it
//!   claims before its first write), or (`main`) the folder is home. A claim set that fails to
//!   decode fails closed: every device-owned branch is foreign until it reads again.
//! - Otherwise a write on the branch is `PROJECT_READ_ONLY`, reason `REMOTE_OWNER`, with the
//!   fork-a-child fix ([`refusal`]), whatever lease this server holds of it: a relay lease
//!   ([`Authority::relay_for`], U2 stage 3) names that appender and gives no authority. An
//!   older folder's branch (a `branch` record without `appender`) has no authority to check.
//!
//! **Kept beside the index.** Each branch's appender and the foreign archives naming it are
//! derived once, where the branch index is kept (a write's `branch`/`branchSet` record, an
//! import pass that folded such records, `crate::derived::recompute`, open and rebuild:
//! [`refresh`], [`note_branch`]), into `meta` rows `authority:<branch>` (no schema change).
//! A resolve or a status reads one row per branch and, for an archived one, its head: never a
//! scan of the log.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use fin_core::Link;
use fin_core::record::LogPos;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{MAIN, ReadOnlyReason, StoreError};

/// The device hashes claimed in this folder's `devices/`, as the last import pass read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Claims {
    /// Not read yet: nothing is refused for want of a claim.
    #[default]
    Unread,
    Read(BTreeSet<String>),
    /// The listing or a claim set failed to read or decode (fail closed).
    Failed,
}

impl Claims {
    /// `devices/` of `folder`, strictly (a claim set that does not decode is a failure).
    pub(crate) fn read(folder: &dyn crate::folder::SegmentStore) -> Claims {
        match crate::devices::claims::list_strict(folder) {
            Ok(l) => Claims::Read(l.claims.values().map(|c| c.device.clone()).collect()),
            Err(_) => Claims::Failed,
        }
    }
}

/// Who appends to a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Appender {
    /// `main`, never transferred: the home folder.
    Home,
    Device(String),
    /// An older folder's branch: no `appender`.
    Unknown,
}

/// What this folder may append with.
pub(crate) struct Authority<'a> {
    pub(crate) home: bool,
    pub(crate) claims: &'a Claims,
    /// This device's hash in the project.
    pub(crate) own: String,
}

impl Authority<'_> {
    pub(crate) fn may_append(&self, a: &Appender) -> bool {
        match a {
            Appender::Unknown => true,
            Appender::Home => self.home,
            Appender::Device(d) => match self.claims {
                Claims::Unread => true,
                Claims::Failed => false,
                Claims::Read(set) => *d == self.own || set.contains(d),
            },
        }
    }

    /// The branch's effective appender when this folder may not append to `branch`.
    pub(crate) fn foreign(
        &self,
        conn: &Connection,
        branch: &str,
    ) -> Result<Option<Appender>, StoreError> {
        let a = effective(conn, branch)?;
        Ok((!self.may_append(&a)).then_some(a))
    }

    /// The device a lease of `branch` is held for as a relay (spec 4 §4.9.4 `relayFor`): its
    /// effective appender, when that is a device this folder's claims, read whole, do not
    /// list. A claim set that does not decode names no relay: the folder fails closed
    /// (`REMOTE_OWNER`) without knowing whose branch is another folder's (this device's own
    /// included). `main` untransferred in a folder made by a pull has the home folder for
    /// appender, no device: a push never carries it, so it is never relayed. Read from the row
    /// kept beside the index.
    #[cfg_attr(
        not(any(test, feature = "test-hooks")),
        expect(dead_code, reason = "sub-project 12's push acquires relay leases")
    )]
    pub(crate) fn relay_for(
        &self,
        conn: &Connection,
        branch: &str,
    ) -> Result<Option<String>, StoreError> {
        if !matches!(self.claims, Claims::Read(_)) {
            return Ok(None);
        }
        Ok(match self.foreign(conn, branch)? {
            Some(Appender::Device(d)) => Some(d),
            Some(Appender::Home | Appender::Unknown) | None => None,
        })
    }
}

/// The effective appender of `branch` (module docs), as kept beside the index.
pub(crate) fn effective(conn: &Connection, branch: &str) -> Result<Appender, StoreError> {
    Ok(match state(conn, branch)?.and_then(|s| s.appender) {
        Some(a) => Appender::Device(a),
        None if branch == MAIN => Appender::Home,
        None => Appender::Unknown,
    })
}

/// What is kept for one branch (module docs).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    /// Its latest transfer's appender, else its `branch` record's (`None`: `main`
    /// untransferred, or an older folder's branch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appender: Option<String>,
    /// The `at` of each valid foreign archive naming it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    archives: Vec<LogPos>,
}

const PREFIX: &str = "authority:";
/// Set once the rows are derived for this database ([`ensure`]; a new database at its
/// creation, `crate::db::init`, having nothing to derive).
pub(crate) const READY: &str = "authorityReady";

fn state(conn: &Connection, branch: &str) -> Result<Option<State>, StoreError> {
    let raw: Option<String> = conn
        .prepare_cached("SELECT value FROM meta WHERE key = ?1")?
        .query_row(params![format!("{PREFIX}{branch}")], |r| r.get(0))
        .optional()?;
    Ok(raw.and_then(|r| serde_json::from_str(&r).ok()))
}

fn save(conn: &Connection, branch: &str, s: &State) -> Result<(), StoreError> {
    let value = serde_json::to_string(s)
        .map_err(|e| fin_core::CoreError::new("DB_ERROR", format!("authority state: {e}")))?;
    crate::db::set_meta(conn, &format!("{PREFIX}{branch}"), &value)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static SCANS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-hooks"))]
fn scans_for_test() -> u32 {
    SCANS.with(std::cell::Cell::get)
}

/// [`refresh`] when this database has never been derived (an older one, a rebuilt one).
pub(crate) fn ensure(conn: &Connection) -> Result<(), StoreError> {
    if crate::db::meta(conn, READY)?.is_none() {
        refresh(conn)?;
    }
    Ok(())
}

/// Derives every branch's row from the log (module docs): one pass over the `branch` and
/// `branchSet` records.
pub(crate) fn refresh(conn: &Connection) -> Result<(), StoreError> {
    #[cfg(any(test, feature = "test-hooks"))]
    SCANS.with(|c| c.set(c.get() + 1));
    let out = derive(conn)?;
    conn.execute(
        "DELETE FROM meta WHERE substr(key, 1, ?1) = ?2",
        params![PREFIX.len() as i64, PREFIX],
    )?;
    for (b, st) in &out {
        save(conn, b, st)?;
    }
    crate::db::set_meta(conn, READY, "1")
}

/// One branch whose kept row differs: `(branch, from the log, stored)`.
pub(crate) type Drift = (String, Option<Value>, Option<Value>);

/// Verify's check of the kept rows (`crate::verify`): each branch whose stored `authority:`
/// row differs from a fresh derivation, as `(branch, from the log, stored)` (`None`: no row).
/// A path that changed the log without [`refresh`] (a removal that skipped
/// `crate::derived::recompute`) shows here. Nothing to compare before the first derivation.
pub(crate) fn drift(conn: &Connection) -> Result<Vec<Drift>, StoreError> {
    if crate::db::meta(conn, READY)?.is_none() {
        return Ok(vec![]);
    }
    let want: BTreeMap<String, Value> = derive(conn)?
        .into_iter()
        .map(|(b, st)| (b, serde_json::to_value(st).unwrap_or(Value::Null)))
        .collect();
    let mut have: BTreeMap<String, Value> = BTreeMap::new();
    let mut stmt = conn.prepare("SELECT key, value FROM meta WHERE substr(key, 1, ?1) = ?2")?;
    let rows = stmt.query_map(params![PREFIX.len() as i64, PREFIX], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (key, raw) = row?;
        let v = serde_json::from_str(&raw).unwrap_or(Value::String(raw));
        have.insert(key[PREFIX.len()..].to_string(), v);
    }
    let ids: BTreeSet<&String> = want.keys().chain(have.keys()).collect();
    Ok(ids
        .into_iter()
        .filter(|b| want.get(*b) != have.get(*b))
        .map(|b| (b.clone(), want.get(b).cloned(), have.get(b).cloned()))
        .collect())
}

/// Every branch's [`State`] as the log gives it ([`refresh`] keeps it).
fn derive(conn: &Connection) -> Result<BTreeMap<String, State>, StoreError> {
    let mut out: BTreeMap<String, State> = BTreeMap::new();
    let ix = super::index::load(conn)?;
    let mut records: HashMap<String, Vec<u8>> = HashMap::new();
    let mut sets: Vec<(String, i64, Vec<u8>)> = vec![];
    {
        let mut stmt = conn.prepare(
            "SELECT kind, branch, seq, tx_hash, record_bytes FROM txs
             WHERE kind IN ('branch', 'branchSet') ORDER BY branch, seq",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Vec<u8>>(4)?,
            ))
        })?;
        for row in rows {
            let (kind, branch, seq, hash, bytes) = row?;
            if kind == "branch" {
                records.insert(hash, bytes);
            } else {
                sets.push((branch, seq, bytes));
            }
        }
    }
    for (_, info) in ix.list() {
        let made = info.record.as_ref().and_then(|h| records.get(h));
        if let Some(Link::Branch {
            appender: Some(a), ..
        }) = made.and_then(|b| link_of(b))
        {
            out.entry(info.id.clone()).or_default().appender = Some(a);
        }
    }
    // In seq order per log: the latest transfer wins.
    for (log, seq, bytes) in sets {
        match link_of(&bytes) {
            Some(Link::BranchSet {
                appender: Some(a),
                branch_id,
                ..
            }) if branch_id == log => out.entry(log).or_default().appender = Some(a),
            Some(Link::BranchSet {
                branch_id,
                archived: Some(true),
                appender: None,
                at: Some(at),
                ..
            }) if branch_id != log && merged_at(conn, &log, seq, &branch_id, &at)? => {
                out.entry(branch_id).or_default().archives.push(at);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A write's new branch `id`, made by a `branch` record naming `appender`.
pub(crate) fn note_branch(
    conn: &Connection,
    id: &str,
    appender: Option<String>,
) -> Result<(), StoreError> {
    let s = State {
        appender,
        archives: vec![],
    };
    if s == State::default() {
        conn.execute(
            "DELETE FROM meta WHERE key = ?1",
            params![format!("{PREFIX}{id}")],
        )?;
        return Ok(());
    }
    save(conn, id, &s)
}

fn link_of(bytes: &[u8]) -> Option<Link> {
    crate::db::parse_record(None, bytes).ok()?.link().ok()
}

/// `PROJECT_READ_ONLY` `REMOTE_OWNER` for a write on `branch`, whose appender is `a`.
pub(crate) fn refusal(project_id: &str, branch: &str, a: &Appender) -> StoreError {
    let reason = ReadOnlyReason::RemoteOwner;
    let appender = match a {
        Appender::Home => "home".to_string(),
        Appender::Device(d) => d.get(..8).unwrap_or(d).to_string(),
        Appender::Unknown => String::new(),
    };
    fin_core::CoreError::new(
        "PROJECT_READ_ONLY",
        format!("branch {branch:?} is read-only here (REMOTE_OWNER): another device ({appender}) appends to it"),
    )
    .with_details(serde_json::json!({
        "reason": reason,
        "projectId": project_id,
        "branch": branch,
    }))
    .with_fix(format!(
        "another device appends to this branch: fork a child and work there (fin branch new --from {branch})"
    ))
    .into()
}

/// Whether `branch` is archived by a foreign archive in effect (module docs of §4.9.4): a
/// `branchSet {branch, archived: true, at}` on another log `L` whose own records before it
/// hold a merge of `branch` with `sourceAt` = `at`, while `branch`'s head is still `at`. A later
/// record on `branch` (its appender's work, its own `branchSet`) voids it.
pub(crate) fn foreign_archived(conn: &Connection, branch: &str) -> Result<bool, StoreError> {
    let archives = match state(conn, branch)? {
        Some(s) if !s.archives.is_empty() => s.archives,
        _ => return Ok(false),
    };
    let head: Option<(i64, String)> = conn
        .prepare_cached("SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1")?
        .query_row(params![branch], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((seq, hash)) = head else {
        return Ok(false);
    };
    let seq = crate::db::to_u64(seq)?;
    Ok(archives.iter().any(|at| at.seq == seq && at.hash == hash))
}

/// Whether `log`'s records below `before` hold a merge of `from` whose `sourceAt` is `at`: a
/// copy, or a `present` mark (#639), which counts as the merge.
fn merged_at(
    conn: &Connection,
    log: &str,
    before: i64,
    from: &str,
    at: &fin_core::record::LogPos,
) -> Result<bool, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT record_bytes FROM txs WHERE branch = ?1 AND seq < ?2
         AND kind IN ('merge', 'present')",
    )?;
    let rows = stmt.query_map(params![log, before], |r| r.get::<_, Vec<u8>>(0))?;
    for bytes in rows {
        if let Some(
            Link::Merge {
                from: f,
                source_at: Some(s),
                ..
            }
            | Link::Present {
                from: f,
                source_at: Some(s),
                ..
            },
        ) = link_of(&bytes?)
            && f == from
            && s == *at
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `info` with a foreign archive in effect applied ([`foreign_archived`]).
pub(crate) fn with_archive(
    conn: &Connection,
    mut info: fin_core::branch::BranchInfo,
) -> Result<fin_core::branch::BranchInfo, StoreError> {
    if !info.archived && info.id != MAIN && foreign_archived(conn, &info.id)? {
        info.archived = true;
    }
    Ok(info)
}

#[cfg(any(test, feature = "test-hooks"))]
impl crate::Store {
    /// Test hook: appends a metadata record with `link` on `branch` at its head, without the
    /// guard, the subtree, authority or archive checks (stage 2 has no command that writes a
    /// transfer or a foreign archive: sub-project 12 builds them).
    #[doc(hidden)]
    pub fn append_link_for_test(
        &mut self,
        tx_id: &str,
        branch: &str,
        link: Link,
    ) -> Result<fin_core::CommittedTx, StoreError> {
        let branch = branch.to_string();
        let tx_id = tx_id.to_string();
        let target = branch.clone();
        self.write(&tx_id.clone(), false, &[&target], move |ctx| {
            let draft = super::create::metadata_draft(ctx, &branch, &tx_id, "test", link.clone())?;
            ctx.append(draft)
        })?
        .ok_or_else(|| fin_core::CoreError::new("INVALID_OP", "a retry").into())
    }

    /// Test hook: how many times this thread derived the authority rows from the whole log
    /// (`refresh`): a resolve, a status or an ordinary write never does.
    #[doc(hidden)]
    pub fn authority_scans_for_test() -> u32 {
        scans_for_test()
    }

    /// Test hook: this device's hash in the project.
    #[doc(hidden)]
    pub fn device_hash_for_test(&self) -> String {
        crate::devices::device_hash(&self.project_id, &self.server_id)
    }
}
