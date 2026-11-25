//! A write's `seenRev` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 8).
//!
//! Every `tx.commit` a person's `fin` sends to a server that announces [`super::FEATURE`]
//! carries `tx.seenRev` and, beside the tx, `seenGeneration` (the store refuses one without the
//! other, `INVALID_OP`), so the store refuses it when another author changed what it touches
//! since its author last read the branch ([`for_write`]):
//!
//! - `--seen-rev <rev>` (`commands::seen_flag`): that rev, at the snapshot's generation;
//! - else the file cursor `seen[projectId][branchId]` (`crate::seen`), at its own generation:
//!   the store checks it as it checks a base's;
//! - else (no cursor yet) the write's own base at the snapshot's generation: an explicitly blind
//!   first write, still never remapped over another author's change.
//!
//! A principal whose cursor the server keeps (an agent or MCP credential) sends none: the
//! server stamps it. An older server, or one offline, gets neither field; an explicit
//! `--seen-rev` there is `USAGE` (it would go unjudged).
//!
//! A cursor read before the branch was rebuilt or rewound below it is refused `HISTORY_REWOUND`
//! (`details.seenRev`): the fix names the reads that move the cursor (`fin view`, `fin status`,
//! the `Mark::Sees` rows). The cursor is kept, never dropped for a blind write: records of
//! other authors since it would then be neither judged nor shown (refuse more, never less).
//!
//! After a commit the answer's `seenThrough` (the own-records rule, Task 4 point 8: the
//! largest rev with no other author's record since `seenRev`) moves the file cursor by the ack
//! rule ([`answered`], from the backend's commit); a first write seeds it there. A dry run, a
//! refusal, a lost answer, an answer without `seenThrough` and a `--seen-rev` write move
//! nothing.
//!
//! A refusal whose conflicts are all `MOVED_SINCE_SEEN` naming a record of the caller's own that
//! is the head (the store names the first record after the base, so a record of its own at the
//! head is the only one after the base) is planned again at the head once, without a read:
//! there is nothing unseen to read ([`replanned`]); the retry is judged in full. Any other
//! refusal is the answer, with the author, the rev and the changes that refused it
//! (`commands::fixes::seen_conflict`).
//!
//! A `fin @<id>` run of a writing command sends the file cursor at its own generation as
//! `seenGeneration` ([`for_plugin`]; no cursor: the snapshot's rev at its generation), judged as
//! a commit's is (#690). Against a server without [`PLUGIN_FEATURE`] the payload names no
//! generation, so the cursor goes only when it was read at the branch's generation now; else
//! the run is blind from the head `fin` sees.

use std::path::PathBuf;
use std::sync::Mutex;

use fin_core::{CoreError, Tx};
use fin_plugin_api::protocol::SeenGeneration;
use serde_json::{Value, json};

use crate::backend::{Backend, CommitOpts, Snapshot};
use crate::commands::{author, author_stamped, branch, fixes, seen_flag};
use crate::config::{self, SeenCursor};

/// The `server.hello` feature of a server whose `plugin.command.run` takes `seenGeneration`
/// (`@finisher/contracts` `PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY`, #690).
pub const PLUGIN_FEATURE: &str = "plugin.command.seenGeneration";

/// What a committed answer moves: the file cursor a write was sent with.
#[derive(Debug, PartialEq)]
struct Pending {
    tx_id: String,
    sd: PathBuf,
    project_id: String,
    /// The `seenRev` sent, and the generation it was sent at.
    from: u64,
    generation: Value,
    /// The cursor the write found (`None`: a first write, seeded by its answer).
    seen: Option<SeenCursor>,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn pending() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the server keeps this `fin`'s cursor (an agent or MCP credential).
fn kept() -> bool {
    author_stamped() || crate::agent_session::active()
}

/// Where a person's cursor of the branch reference `branch` is kept (`None`: nowhere, offline
/// or no server data), and the cursor.
fn file_cursor(
    backend: &dyn Backend,
    branch: &str,
) -> Result<Option<(PathBuf, String, Option<SeenCursor>)>, CoreError> {
    let Some((sd, project_id)) = backend.config_scope()? else {
        return Ok(None);
    };
    let views = branch::list(backend, true)?;
    let view = branch::find(&views, branch)?;
    let id = view["id"].as_str().unwrap_or(branch);
    let cursor = config::seen_cursor(&sd, &project_id, id)?;
    Ok(Some((sd, project_id, cursor)))
}

/// Sets `tx.seen_rev` and `opts.seen_generation` for `tx`, planned from `snap` of the branch
/// reference `branch`, as the module says; leaves both unset where nothing is sent.
pub fn for_write(
    backend: &dyn Backend,
    branch: &str,
    snap: &Snapshot,
    tx: &mut Tx,
    opts: &mut CommitOpts,
) -> Result<(), CoreError> {
    if kept() {
        return Ok(());
    }
    let judged = !backend.dry_run_only() && backend.has_feature(super::FEATURE);
    let Some(now) = snap.generation.clone().filter(|_| judged) else {
        return match seen_flag::get() {
            Some(_) => Err(seen_flag::unjudged(backend.dry_run_only())),
            None => Ok(()),
        };
    };
    *pending() = None;
    if let Some(rev) = seen_flag::get() {
        (tx.seen_rev, opts.seen_generation) = (Some(rev), Some(now));
        return Ok(());
    }
    let cursor = file_cursor(backend, branch)?;
    let (rev, generation) = match cursor.as_ref().and_then(|(.., c)| c.as_ref()) {
        Some(c) => (c.rev, c.generation.clone()),
        None => (tx.base_rev, now),
    };
    (tx.seen_rev, opts.seen_generation) = (Some(rev), Some(generation.clone()));
    *pending() = cursor.map(|(sd, project_id, seen)| Pending {
        tx_id: tx.tx_id.clone(),
        sd,
        project_id,
        from: rev,
        generation,
        seen,
    });
    Ok(())
}

/// `plugin.command.run`'s `seenRev` and `seenGeneration` for a run on the branch reference
/// `branch`, as the module says: `(None, None)` where nothing is sent (as [`for_write`]), no
/// generation against a server without [`PLUGIN_FEATURE`] (the server judges the rev at the
/// snapshot it pins). The run's answer has no `seenThrough`: the cursor does not move.
pub fn for_plugin(
    backend: &dyn Backend,
    branch: &str,
) -> Result<(Option<u64>, Option<SeenGeneration>), CoreError> {
    if backend.dry_run_only() || !backend.has_feature(super::FEATURE) || kept() {
        return Ok((None, None));
    }
    let snap = backend.snapshot(branch)?;
    let Some(now) = snap.generation.as_ref() else {
        return Ok((None, None));
    };
    let (sd, cursor) = match file_cursor(backend, branch)? {
        Some((sd, _, c)) => (Some(sd), c),
        None => (None, None),
    };
    if !backend.has_feature(PLUGIN_FEATURE) {
        let rev = match cursor {
            Some(c) if &c.generation == now => c.rev,
            _ => snap.rev,
        };
        return Ok((Some(rev), None));
    }
    let (rev, generation) = match cursor {
        Some(c) => (c.rev, c.generation),
        None => (snap.rev, now.clone()),
    };
    // Read as fin-store reads a `tx.commit`'s (a key it does not know is left out); one that
    // names no generation is refused, never sent blind: a read replaces it.
    let generation =
        serde_json::from_value(generation).map_err(|e| {
            let file = sd.unwrap_or_default().join(config::FILE);
            crate::output::internal(
            format!("cannot use the read cursor of branch {branch} in {}: {e}", file.display()),
            json!({ "path": file.display().to_string(), "branch": branch }),
        )
        .with_fix(
            "run fin view or fin status to read the branch again (it replaces the cursor), then \
             run the command again",
        )
        })?;
    Ok((Some(rev), Some(generation)))
}

/// A refusal of a `fin @<id>` run judged from its `seenRev` (`fixes::seen_conflict_then`):
/// read the branch, then run the command again. Any other error unchanged.
pub fn plugin_refused(e: CoreError) -> CoreError {
    fixes::seen_conflict_then(e, "run the command again")
}

/// The server answered the commit of `tx_id` with `answer`: its `seenThrough` moves the file
/// cursor the write was sent with, by the ack rule, on the committed branch (an id). Never
/// fails; a cursor left behind only refuses more.
pub fn answered(tx_id: &str, answer: &Value) {
    let mut slot = pending();
    if slot.as_ref().is_none_or(|p| p.tx_id != tx_id) {
        return;
    }
    let p = slot.take().expect("checked");
    let (Some(through), Some(branch_id)) = (
        answer.get("seenThrough").and_then(Value::as_u64),
        answer.pointer("/tx/branch").and_then(Value::as_str),
    ) else {
        return;
    };
    let _ = config::update_seen(&p.sd, &p.project_id, branch_id, |c| {
        super::advance(c.as_ref(), p.seen.as_ref(), p.from, through, &p.generation)
    });
}

/// The author this `fin`'s records carry: the server's stamp under a credential, else
/// `$FIN_AUTHOR` (or `fin`). `None` when it cannot be told.
fn own_author(backend: &dyn Backend) -> Option<String> {
    if author_stamped() {
        return backend.stamped_author().ok().flatten();
    }
    Some(author())
}

/// Whether `e` is a `CONFLICT` every conflict of which is `MOVED_SINCE_SEEN` naming a record of
/// `me` at the head of the window it was judged over (`details.seen.head`).
fn own_remap(e: &CoreError, me: &str) -> bool {
    let all = e.details.get("conflicts").and_then(Value::as_array);
    let head = e.details.pointer("/seen/head").and_then(Value::as_u64);
    e.code == "CONFLICT"
        && head.is_some()
        && all.is_some_and(|all| {
            !all.is_empty()
                && all.iter().all(|c| {
                    c["reason"] == fin_core::rebase::reasons::MOVED_SINCE_SEEN
                        && c.pointer("/details/since/author").and_then(Value::as_str) == Some(me)
                        && c.pointer("/details/since/rev").and_then(Value::as_u64) == head
                })
        })
}

/// Runs a write (`attempt` plans and sends it from a fresh snapshot); a refusal that only the
/// caller's own record at the head caused (`MOVED_SINCE_SEEN`) is planned again once there.
/// The final refusal names who changed what, or which read to run (`fixes::seen_conflict`).
pub fn replanned(
    backend: &dyn Backend,
    mut attempt: impl FnMut() -> Result<Value, CoreError>,
) -> Result<Value, CoreError> {
    match attempt() {
        Err(e) if own_author(backend).is_some_and(|me| own_remap(&e, &me)) => attempt(),
        other => other,
    }
    .map_err(fixes::seen_conflict)
}

#[cfg(test)]
#[path = "seen_write_tests.rs"]
mod tests;
