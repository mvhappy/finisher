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
//!   fork-a-child fix ([`refusal`]). An older folder's branch (a `branch` record without
//!   `appender`) has no authority to check.

use std::collections::BTreeSet;

use fin_core::Link;
use rusqlite::{Connection, OptionalExtension, params};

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
}

/// The effective appender of `branch` (module docs), from the database's log.
pub(crate) fn effective(conn: &Connection, branch: &str) -> Result<Appender, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT record_bytes FROM txs WHERE branch = ?1 AND kind = 'branchSet' ORDER BY seq DESC",
    )?;
    let rows = stmt.query_map(params![branch], |r| r.get::<_, Vec<u8>>(0))?;
    for bytes in rows {
        if let Some(Link::BranchSet {
            appender: Some(a),
            branch_id,
            ..
        }) = link_of(&bytes?)
            && branch_id == branch
        {
            return Ok(Appender::Device(a));
        }
    }
    if branch == MAIN {
        return Ok(Appender::Home);
    }
    let record: Option<Vec<u8>> = conn
        .prepare_cached(
            "SELECT t.record_bytes FROM branches b JOIN txs t ON t.tx_hash = b.record
             WHERE b.id = ?1",
        )?
        .query_row(params![branch], |r| r.get(0))
        .optional()?;
    Ok(match record.as_deref().and_then(link_of) {
        Some(Link::Branch {
            appender: Some(a), ..
        }) => Appender::Device(a),
        _ => Appender::Unknown,
    })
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
    let head: Option<(i64, String)> = conn
        .prepare_cached("SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1")?
        .query_row(params![branch], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((head_seq, head_hash)) = head else {
        return Ok(false);
    };
    let head_seq = crate::db::to_u64(head_seq)?;
    let mut stmt = conn.prepare_cached(
        "SELECT branch, seq, record_bytes FROM txs WHERE kind = 'branchSet' AND branch != ?1",
    )?;
    let rows = stmt.query_map(params![branch], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Vec<u8>>(2)?,
        ))
    })?;
    for row in rows {
        let (log, seq, bytes) = row?;
        let Some(Link::BranchSet {
            branch_id,
            archived: Some(true),
            appender: None,
            at: Some(at),
            ..
        }) = link_of(&bytes)
        else {
            continue;
        };
        if branch_id != branch || at.seq != head_seq || at.hash != head_hash {
            continue;
        }
        if merged_at(conn, &log, seq, branch, &at)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `log`'s records below `before` hold a merge of `from` whose `sourceAt` is `at`.
fn merged_at(
    conn: &Connection,
    log: &str,
    before: i64,
    from: &str,
    at: &fin_core::record::LogPos,
) -> Result<bool, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT record_bytes FROM txs WHERE branch = ?1 AND seq < ?2 AND kind = 'merge'",
    )?;
    let rows = stmt.query_map(params![log, before], |r| r.get::<_, Vec<u8>>(0))?;
    for bytes in rows {
        if let Some(Link::Merge {
            from: f,
            source_at: Some(s),
            ..
        }) = link_of(&bytes?)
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
        self.write(&tx_id.clone(), false, move |ctx| {
            let draft = super::create::metadata_draft(ctx, &branch, &tx_id, "test", link)?;
            ctx.append(draft)
        })?
        .ok_or_else(|| fin_core::CoreError::new("INVALID_OP", "a retry").into())
    }

    /// Test hook: this device's hash in the project.
    #[doc(hidden)]
    pub fn device_hash_for_test(&self) -> String {
        crate::devices::device_hash(&self.project_id, &self.server_id)
    }
}
