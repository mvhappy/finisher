//! Reads and the read cursor (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 7).
//!
//! A read (a command whose answer reports the branch's state at a rev, `Mark::Sees`) asks the
//! server `branch.seen {branch, upTo: rev, from?}`, which moves nothing: it answers the records
//! of other authors since the reader's cursor (oldest first, cut at 20) and a receipt. [`saw`]
//! puts them into the answer as `since` (when there is something to tell); once `output::ok`
//! has written the answer, [`delivered`] acknowledges it, and only then does a cursor move:
//!
//! - a principal whose cursor the server keeps (`kept`: an agent, an MCP client) sends the
//!   receipt back (`branch.seen.ack`); the server moves its cursor by the ack rule;
//! - any other (a person's `fin`) keeps its cursor in `fin-config.json`,
//!   `seen[projectId][branchId] = {rev, generation}`, sent as `from` and moved by the same rule
//!   ([`advance`]). It is what a person's writes will carry as `seenRev` (Task 8).
//!
//! Nothing is asked of a server that does not announce [`FEATURE`], nor offline. A failed
//! `branch.seen`, an answer never written out, or a lost ack leave the cursor where it was: an
//! older cursor makes a later write's window longer, so it refuses more, never less.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::backend::{Backend, Snapshot};
use crate::commands::branch;
use crate::config::{self, SeenCursor};

/// The `server.hello` feature of a server that judges `tx.seenRev` (`@finisher/contracts`
/// `SERVER_FEATURES`, #634).
pub const FEATURE: &str = "tx.seenRev";

// The commands that report what they show to `branch.seen` (Task 7 point 1) carry
// `Mark::Sees` in their registry row (arch D54 Task 6: the flag follows the command, not its
// spelling). Part 7a; `look`, `listen`, `log` and `fonts.ls` joined in part 7b (#688). An answer
// of theirs that shows no branch state marks nothing (`NOT_READ` in the tests). Each one's
// declared output takes `since` (`registry_output::read_output_of`). Read by the tests here and
// `tests/cli_seen.rs`.

/// `branch.seen`'s answer (contracts `BranchSeenSuccess`; `fromRev` and `moreTotal` on the wire,
/// #571).
#[derive(Deserialize)]
struct Answer {
    kept: bool,
    #[serde(rename = "fromRev")]
    from: u64,
    through: u64,
    generation: Value,
    others: Vec<Value>,
    #[serde(rename = "moreTotal")]
    more: u64,
    receipt: String,
}

/// The acknowledgement owed once the answer is written out.
#[derive(Debug, PartialEq)]
enum Ack {
    /// `branch.seen.ack` for a cursor the server keeps.
    Kept {
        project_id: String,
        branch: String,
        receipt: String,
    },
    /// A person's cursor in `<server-data>/fin-config.json`.
    File {
        sd: PathBuf,
        project_id: String,
        branch_id: String,
        from: u64,
        through: u64,
        generation: Value,
        /// The cursor as the read found it, before asking: one of another generation is
        /// replaced only while it is still this one (review B1).
        seen: Option<SeenCursor>,
    },
}

static PENDING: Mutex<Option<Ack>> = Mutex::new(None);

/// The read `doc` (answered from `snap` of the branch reference `branch`) with `since` when
/// other authors committed since the reader's cursor; its acknowledgement waits for
/// [`delivered`]. Any failure leaves `doc` as it is.
pub fn saw(backend: &dyn Backend, branch: &str, snap: &Snapshot, doc: Value) -> Value {
    saw_at(backend, branch, snap.rev, snap.generation.as_ref(), doc)
}

/// [`saw`] for a read answered at `rev`, the branch read at `generation` (`None`: an older
/// server's answer, which marks nothing): a look or a listen, which the server drew at the head
/// it read again, and a log page (`history.log`'s head and generation, #688).
pub fn saw_at(
    backend: &dyn Backend,
    branch: &str,
    rev: u64,
    generation: Option<&Value>,
    mut doc: Value,
) -> Value {
    if let Some((since, ack)) = ask(backend, branch, rev, generation) {
        if let (Some(s), Some(m)) = (since, doc.as_object_mut()) {
            m.insert("since".into(), s);
        }
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = ack;
    }
    doc
}

fn ask(
    backend: &dyn Backend,
    branch: &str,
    rev: u64,
    generation: Option<&Value>,
) -> Option<(Option<Value>, Option<Ack>)> {
    if backend.dry_run_only() || !backend.has_feature(FEATURE) {
        return None;
    }
    let generation = generation?;
    // A person's own cursor, by branch id (`None` under an agent credential: the server keeps it).
    let file = match backend.config_scope().ok()? {
        Some((sd, project_id)) => {
            let id = branch::find(&branch::list(backend, true).ok()?, branch).ok()?;
            let id = id["id"].as_str()?.to_string();
            let cursor = config::seen_cursor(&sd, &project_id, &id).ok()?;
            Some((sd, project_id, id, cursor))
        }
        None => None,
    };
    let from = file
        .as_ref()
        .and_then(|(.., c)| c.as_ref())
        .filter(|c| generation == &c.generation)
        .map(|c| c.rev);
    let mut payload = json!({ "branch": branch, "upTo": rev });
    if let Some(from) = from {
        payload["from"] = json!(from);
    }
    let answer: Answer =
        serde_json::from_value(backend.project_call("branch.seen", payload).ok()?).ok()?;
    // A rewind between the snapshot and this answer: what it lists is not what was shown.
    if generation != &answer.generation {
        return None;
    }
    let mut others = answer.others;
    if !answer.kept && !crate::commands::author_stamped() {
        // A person is told every author's records; its own (`$FIN_AUTHOR`, else `fin`: the
        // author its records carry and the store's judge compares) are no news to it.
        let me = crate::commands::author();
        others.retain(|n| n["author"].as_str() != Some(me.as_str()));
    }
    let since = (!others.is_empty() || answer.through < rev).then(|| {
        since(
            answer.kept,
            answer.from,
            answer.through,
            rev,
            &others,
            answer.more,
        )
    });
    let ack = if answer.kept {
        Some(Ack::Kept {
            project_id: backend.project_id().ok()?,
            branch: branch.to_string(),
            receipt: answer.receipt,
        })
    } else {
        file.map(|(sd, project_id, branch_id, seen)| Ack::File {
            sd,
            project_id,
            branch_id,
            from: answer.from,
            through: answer.through,
            generation: answer.generation,
            seen,
        })
    };
    Some((since, ack))
}

/// `since` (`registry_output::Since`): the records, a line each, and what is left untold.
/// `kept`: the server listed other authors' records only; for a person it lists every
/// author's, so `more` (records past the list) may count the person's own too, and the line
/// does not call them others'.
fn since(kept: bool, from: u64, through: u64, up_to: u64, others: &[Value], more: u64) -> Value {
    let mut lines: Vec<String> = others.iter().map(line).collect();
    if more > 0 {
        let whose = if kept { " by others" } else { "" };
        lines.push(format!(
            "{more} more records{whose} after rev {through}: read again or `fin log`"
        ));
    } else if through < up_to {
        lines.push(format!(
            "revs {}..{up_to} were not checked for other authors' records: read again",
            through + 1
        ));
    }
    json!({
        "fromRev": from,
        "throughRev": through,
        "others": others,
        "othersTotal": others.len() as u64 + more,
        "lines": lines,
    })
}

/// `rev 6: agent:editor:s2 changed c1, c2 and 3 more (fin log 01tx6)`.
fn line(n: &Value) -> String {
    let ids: Vec<&str> = n["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let total = n["idsTotal"].as_u64().unwrap_or(ids.len() as u64);
    let mut what = if ids.is_empty() {
        "committed".to_string()
    } else {
        format!("changed {}", ids.join(", "))
    };
    if total > ids.len() as u64 {
        what.push_str(&format!(" and {} more", total - ids.len() as u64));
    }
    format!(
        "rev {}: {} {what} (fin log {})",
        n["rev"],
        n["author"].as_str().unwrap_or("?"),
        n["txId"].as_str().unwrap_or("?")
    )
}

/// The ack rule for a person's cursor (the server's for a kept one): after a delivered answer
/// that told `(from, through]` at `generation`, the cursor moves to `through` when it lies in
/// `[from, through)`; otherwise (`None`) it stays: a cursor already past `through`, or one
/// below `from` (a gap no answer told). A cursor of another generation (a rewind), or none, is
/// replaced only while it is still `seen`, the one the read found before asking: one another
/// read wrote meanwhile (at a newer generation, after a rewind) is left as it is (review B1).
pub fn advance(
    cursor: Option<&SeenCursor>,
    seen: Option<&SeenCursor>,
    from: u64,
    through: u64,
    generation: &Value,
) -> Option<SeenCursor> {
    let to = SeenCursor {
        rev: through,
        generation: generation.clone(),
    };
    match cursor {
        Some(c) if &c.generation == generation => (from <= c.rev && c.rev < through).then_some(to),
        _ => (cursor == seen).then_some(to),
    }
}

/// The answer was written out (`output::ok`): acknowledge the read it showed, if any. Never
/// fails; a lost ack leaves the cursor where it was.
pub fn delivered() {
    let Some(ack) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    match ack {
        Ack::Kept {
            project_id,
            branch,
            receipt,
        } => {
            let payload = json!({ "projectId": project_id, "branch": branch, "receipt": receipt });
            let client = crate::diag::take_parked().or_else(|| {
                let endpoint = crate::endpoint::resolve().ok()?;
                crate::client::Client::connect(&endpoint, crate::client::call_timeout()).ok()
            });
            if let Some(mut client) = client {
                let sent = client.call("branch.seen.ack", payload);
                // The run's `cli.command` goes on the same connection (`diag::finish`), unless
                // the transport failed under it.
                let broken = sent
                    .as_ref()
                    .is_err_and(|e| crate::client::IN_FLIGHT_CODES.contains(&e.code.as_str()));
                if !broken {
                    crate::diag::park(client);
                }
            }
        }
        Ack::File {
            sd,
            project_id,
            branch_id,
            from,
            through,
            generation,
            seen,
        } => {
            let _ = config::update_seen(&sd, &project_id, &branch_id, |c| {
                advance(c.as_ref(), seen.as_ref(), from, through, &generation)
            });
        }
    }
}

#[path = "seen_write.rs"]
pub mod write;

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;
