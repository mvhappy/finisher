//! Command implementations. Writes are planned step by step against a working copy of the
//! snapshot (so `end`, `after:` and placeholders from earlier steps resolve), then sent as one
//! transaction — or, for `--dry-run` and the offline hook, applied locally with `MemIds`.

pub mod agent;
pub mod apply;
pub mod approval;
pub mod asset;
pub mod asset_update;
pub mod bin;
pub mod bounded;
pub mod branch;
mod builder;
pub mod cache;
pub mod caption;
pub mod clip;
pub mod context;
pub mod diagnostics;
pub mod drop;
mod echo;
mod echo_owner;
pub mod edit;
pub mod effect;
pub mod eval;
pub(crate) mod fixes;
pub mod fonts;
pub mod guide;
pub mod history;
pub mod inspect;
pub mod item;
pub mod job;
pub mod keyframe;
pub mod library;
pub(crate) mod library_set;
pub(crate) mod lines;
pub mod listen;
pub mod log;
pub mod look;
pub mod marker;
pub mod mask;
pub mod media;
pub mod media_caps;
pub mod media_pcm;
pub mod media_probe;
pub mod media_proxy;
pub mod media_result_out;
pub mod media_thumbs;
pub mod media_wave;
pub mod media_wire;
pub mod media_wire_out;
pub mod note;
pub mod param;
pub mod plugin;
pub mod plugin_args;
pub mod plugin_cmd;
pub mod project;
pub mod refusal;
pub mod render;
pub mod render_follow;
pub mod review;
pub mod schema;
pub mod schema_registry;
pub mod search;
pub mod seen_flag;
pub mod style;
pub mod timeline;
pub mod track;
pub mod transition;
pub mod try_cmd;
pub mod view;
pub mod whoami;
pub mod workspace;

pub use builder::Builder;
use builder::with_detail;
pub use edit::Edit;

use std::path::PathBuf;

use clap::Args;
use fin_core::Op;
use fin_core::{CommittedTx, CoreError};
use serde_json::{Value, json};

use crate::backend::{Backend, TxLookup};
use crate::client::IN_FLIGHT_CODES;
use crate::output::usage;

/// Flags accepted by every command.
#[derive(Debug, Clone, Default, Args)]
pub struct Globals {
    /// Project folder; default: the nearest ancestor holding finisher.project.json.
    #[arg(long, global = true, value_name = "dir")]
    pub project: Option<PathBuf>,
    /// Idempotency key; becomes the transaction id (for `project create`: a retry returns the
    /// project that create made).
    #[arg(long = "idem-key", global = true, value_name = "key")]
    pub idem_key: Option<String>,
    /// Validate and compute the result without committing.
    #[arg(long = "dry-run", global = true)]
    pub dry_run: bool,
    /// Branch to read and write: an id, a name or `<name>#<id>`. Default: the one `fin try`
    /// switched to (fin-config.json), else `main`.
    #[arg(long, global = true, value_name = "b")]
    pub branch: Option<String>,
    /// Timeline that commands naming no track, item or timeline act on (track add, marker
    /// add): an id; default the first timeline. Its clap id is not `timeline`, so `timeline
    /// remove <tl>`'s own argument of that name does not fill it too.
    #[arg(
        id = "outer_timeline",
        long = "timeline",
        global = true,
        value_name = "tl"
    )]
    pub timeline: Option<String>,
}

/// The branch reference a command names: `--branch`, else the project's default in
/// `fin-config.json`, else `main`; and whether it came from the file. Under an agent session's
/// credential the default is the session's own (its root, or its `fin try`), from the server,
/// and `fin-config.json` is never read (plan 7A Decision 14a).
pub fn configured_branch(
    backend: &dyn Backend,
    globals: &Globals,
) -> Result<(String, bool), CoreError> {
    if let Some(b) = &globals.branch {
        return Ok((b.clone(), false));
    }
    if !backend.dry_run_only()
        && let Some(session) = crate::agent_session::session_state(backend)?
    {
        return Ok((session.default_branch, false));
    }
    if let Some((sd, project_id)) = backend.config_scope()?
        && let Some(b) = crate::config::default_branch(&sd, &project_id)?
    {
        return Ok((b, true));
    }
    Ok(("main".to_string(), false))
}

/// The branch a command acts on ([`configured_branch`]). A default from the file that names
/// no branch any more is `BRANCH_NOT_FOUND` saying where it comes from and how to clear it.
pub fn target_branch(backend: &dyn Backend, globals: &Globals) -> Result<String, CoreError> {
    let (branch, from_config) = configured_branch(backend, globals)?;
    if from_config && !backend.dry_run_only() {
        let views = branch::list(backend, true)?;
        if branch::find(&views, &branch).is_err() {
            return Err(stale_default(&branch, &views));
        }
    }
    Ok(branch)
}

pub(crate) fn stale_default(branch: &str, views: &[Value]) -> CoreError {
    let mut e = branch::not_found(branch, views);
    e.message =
        format!("no branch {branch:?}: it is this project's default branch from fin-config.json");
    e.details["source"] = json!("fin-config.json");
    e.with_fix("fin branch default --clear (or fin try drop) resets the default to main; --branch <b> overrides it for one command")
}

/// The author of this command's records: `$FIN_AUTHOR` when set and not empty, else `fin`
/// (undo stacks are per author). Under an agent session's credential the server sets it
/// (`agent:<role>:<session>`, Decision 14d), so `FIN_AUTHOR` is not even sent.
pub fn author() -> String {
    if crate::agent_session::active() {
        return AGENT_AUTHOR.to_string();
    }
    std::env::var("FIN_AUTHOR")
        .ok()
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "fin".to_string())
}

/// What an agent session's `fin` sends as the author: the server replaces it with the session's.
pub const AGENT_AUTHOR: &str = "agent";

/// Whether the server stamps this `fin`'s author (it writes for a credential: `FIN_CREDENTIAL`
/// names an agent or MCP credential), so the author fin sends is not the one its records carry.
pub(crate) fn author_stamped() -> bool {
    #[cfg(test)]
    if let Some(stamped) = STAMPED.get() {
        return stamped;
    }
    std::env::var_os(crate::auth::CREDENTIAL_ENV).is_some_and(|v| !v.is_empty())
}

#[cfg(test)]
thread_local! {
    /// A unit test's [`author_stamped`], per test thread (the environment is the process's).
    pub(crate) static STAMPED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// `IDEM_KEY_REUSED` when `committed`, the record a key names, is another author's than this
/// `fin`'s (D3, #305): the store's answer to the same request, `details {txId, rev, author,
/// requestedAuthor}`. This `fin`'s author is `author`, the one it sends, or under a credential
/// ([`author_stamped`]) the one the server stamps, asked once through `auth.whoami` (#339); a
/// server that names none (older) leaves the record answered. `Ok(None)` when the record is
/// this author's or either author is empty; `Err` when `auth.whoami` fails (fail closed).
pub(crate) fn another_authors(
    backend: &dyn Backend,
    committed: &CommittedTx,
    author: &str,
) -> Result<Option<CoreError>, CoreError> {
    let theirs = committed.tx.author.as_str();
    if theirs.is_empty() {
        return Ok(None);
    }
    let ours = if author_stamped() {
        match backend.stamped_author().map_err(whoami_refused)? {
            Some(stamped) => stamped,
            None => return Ok(None),
        }
    } else {
        author.to_string()
    };
    if ours.is_empty() || ours == theirs {
        return Ok(None);
    }
    Ok(Some(
        CoreError::new(
            "IDEM_KEY_REUSED",
            format!(
                "--idem-key {} was already used by another author at rev {}",
                committed.tx.tx_id, committed.rev
            ),
        )
        .with_details(json!({
            "txId": committed.tx.tx_id,
            "rev": committed.rev,
            "author": theirs,
            "requestedAuthor": ours,
        }))
        .with_fix("use a new --idem-key: this one is another author's"),
    ))
}

/// `auth.whoami`'s `author` (#339), asked through `ask` once: a valid answer is kept in `cell`,
/// an error is not (the next keyed lookup asks again). An answer without the field (an older
/// server) is `None`; one without a `principal` object, or whose `author` is not a non-empty
/// string, is refused (fail closed).
pub(crate) fn stamped_author_once(
    cell: &std::cell::OnceCell<Option<String>>,
    ask: impl FnOnce() -> Result<Value, CoreError>,
) -> Result<Option<String>, CoreError> {
    if let Some(a) = cell.get() {
        return Ok(a.clone());
    }
    let answer = ask()?;
    let answered = answer
        .as_object()
        .filter(|o| o.get("principal").is_some_and(Value::is_object));
    let author = match answered.map(|o| o.get("author")) {
        Some(None) => None,
        Some(Some(Value::String(a))) if !a.is_empty() => Some(a.clone()),
        _ => {
            let why = "no principal, or an author that is not a non-empty string";
            return Err(crate::error_bounds::undecodable(
                "auth.whoami",
                why,
                &answer,
            ));
        }
    };
    Ok(cell.get_or_init(|| author).clone())
}

/// A credential without `server.read` cannot ask its author: its keyed replays fail closed.
fn whoami_refused(e: CoreError) -> CoreError {
    if e.code == "SCOPE_DENIED" {
        e.with_fix("a keyed retry needs the credential's server.read scope (auth.whoami)")
    } else {
        e
    }
}

/// One write command's input, as typed flags or as a `batch` line.
#[derive(Debug, Clone)]
pub enum Write {
    AssetAdd(asset::AddArgs),
    AssetUpdate(asset_update::UpdateArgs),
    ClipInsert(clip::InsertArgs),
    ClipTrim(clip::TrimArgs),
    ClipDelete(clip::DeleteArgs),
    /// The 4C edit commands.
    Edit(Edit),
}

impl Write {
    /// The write a parsed command holds, the same for a shell call and a `batch` or `apply`
    /// line (plan 7G Decision 3); `Err` hands back a command no `Write` holds (a read, or one
    /// that makes its own history). The registry's `composable` rows are exactly the `Ok`s.
    pub(crate) fn from_cmd(cmd: crate::Cmd) -> Result<Write, Box<crate::Cmd>> {
        use crate::Cmd as C;
        use asset::{AssetCmd, AssetEdit};
        use fonts::{FontEdit, FontsCmd};
        Ok(match cmd {
            C::Asset(AssetCmd::Add(a)) => Write::AssetAdd(a),
            C::Asset(AssetCmd::Update(a)) => Write::AssetUpdate(a),
            C::Clip(clip::ClipCmd::Insert(a)) => Write::ClipInsert(a),
            C::Clip(clip::ClipCmd::Trim(a)) => Write::ClipTrim(a),
            C::Clip(clip::ClipCmd::Delete(a)) => Write::ClipDelete(a),
            C::Asset(AssetCmd::Move(a)) => Write::Edit(Edit::Asset(AssetEdit::Move(a))),
            C::Asset(AssetCmd::Remove(a)) => Write::Edit(Edit::Asset(AssetEdit::Remove(a))),
            C::Image(c) => Write::Edit(Edit::Image(c)),
            C::Graphic(c) => Write::Edit(Edit::Graphic(c)),
            C::Item(c) => Write::Edit(Edit::Item(c)),
            C::Transition(c) => Write::Edit(Edit::Transition(c)),
            C::Track(c) if !matches!(c, track::TrackCmd::Ls(_)) => Write::Edit(Edit::Track(c)),
            C::Timeline(c) => Write::Edit(Edit::Timeline(c)),
            C::Marker(c) => Write::Edit(Edit::Marker(c)),
            C::Bin(c) if !matches!(c, bin::BinCmd::Ls(_)) => Write::Edit(Edit::Bin(c)),
            C::Param(c) => Write::Edit(Edit::Param(c)),
            C::Keyframe(c) => Write::Edit(Edit::Keyframe(c)),
            C::Effect(c) if !matches!(c, effect::EffectCmd::Ls(_)) => Write::Edit(Edit::Effect(c)),
            C::Mask(c) => Write::Edit(Edit::Mask(c)),
            C::Caption(c) => Write::Edit(Edit::Caption(c)),
            C::Style(c) if !matches!(c, style::StyleCmd::Ls) => Write::Edit(Edit::Style(c)),
            C::Fonts(FontsCmd::Pin(a)) => Write::Edit(Edit::Font(FontEdit::Pin(a))),
            C::Fonts(FontsCmd::Repin(a)) => Write::Edit(Edit::Font(FontEdit::Repin(a))),
            C::Fonts(FontsCmd::Unpin(a)) => Write::Edit(Edit::Font(FontEdit::Unpin(a))),
            other => return Err(Box::new(other)),
        })
    }
}

/// `tx.get`: `Some` when `tx_id` committed, `None` when the server never saw it, and
/// `TX_SET_ASIDE` (exit 4) when it was set aside.
fn lookup(backend: &dyn Backend, tx_id: &str) -> Result<Option<CommittedTx>, CoreError> {
    match backend.tx_get(tx_id)? {
        TxLookup::Committed(c) => Ok(Some(*c)),
        TxLookup::Unknown => Ok(None),
        TxLookup::SetAside(aside) => {
            let reason = aside["reason"].as_str().unwrap_or("UNKNOWN").to_string();
            Err(CoreError::new(
                "TX_SET_ASIDE",
                format!("transaction {tx_id} was committed once but set aside ({reason})"),
            )
            .with_details(aside)
            .with_fix(
                "its edit is no longer in the project (fin project status counts the quarantine): read the project again and, if the edit is still wanted, run the command with a new --idem-key",
            ))
        }
    }
}

/// Whether a commit returned for this tx's id is this command's commit (possibly rebased) rather
/// than an earlier, different command sent with the same `--idem-key`. Rebasing keeps op count,
/// op kinds and the clip a trim or delete targets; insert positions may move.
fn same_command(planned: &[Op], committed: &[Op]) -> bool {
    planned.len() == committed.len()
        && planned.iter().zip(committed).all(|(p, c)| {
            p.name() == c.name()
                && match (p, c) {
                    (Op::ItemTrim(a), Op::ItemTrim(b)) => a.item == b.item,
                    (Op::ItemDelete(a), Op::ItemDelete(b)) => a.item == b.item,
                    _ => true,
                }
        })
}

/// `details {txId, rev, committedOps, committedOpsTotal}`: at most 20 of the other commit's ops
/// (readiness audit CLI-7, `error_bounds`).
fn idem_key_reused(committed: &CommittedTx) -> CoreError {
    let (ops, total) = crate::error_bounds::committed_ops(&committed.tx.ops);
    CoreError::new(
        "IDEM_KEY_REUSED",
        format!(
            "--idem-key {} already committed a different command at rev {}",
            committed.tx.tx_id, committed.rev
        ),
    )
    .with_details(json!({
        "txId": committed.tx.tx_id,
        "rev": committed.rev,
        "committedOps": ops,
        "committedOpsTotal": total,
    }))
    .with_fix("use a new --idem-key for a different command")
}

/// `IDEM_KEY_REUSED` for a key that committed to another branch than `requested` (the id this
/// attempt's branch reference resolves to): the store's answer to the same commit (D3, NODE-7),
/// `details {txId, rev, branch, requestedBranch}`.
pub(crate) fn idem_key_on_another_branch(committed: &CommittedTx, requested: &str) -> CoreError {
    CoreError::new(
        "IDEM_KEY_REUSED",
        format!(
            "--idem-key {} already committed to branch {} at rev {}, not to {requested}",
            committed.tx.tx_id, committed.tx.branch, committed.rev
        ),
    )
    .with_details(json!({
        "txId": committed.tx.tx_id,
        "rev": committed.rev,
        "branch": committed.tx.branch,
        "requestedBranch": requested,
    }))
    .with_fix("use a new --idem-key for a commit to another branch")
}

/// `blake3:<hex>` of the command input `inputs` (`[{cmd, args}]`, keys sorted): what
/// `Tx.argsHash` carries for an `--idem-key` commit. It hashes what the user asked for, not
/// the ops: a retry plans its ops against a newer snapshot (`end`, `after:` and rebases move
/// positions), and must still count as the same command.
pub fn args_hash(inputs: &[Value]) -> String {
    // `serde_json::Map` keeps keys sorted (no `preserve_order`), so this is canonical.
    let bytes = serde_json::to_vec(inputs).expect("JSON values serialize");
    format!("blake3:{}", blake3::hash(&bytes).to_hex())
}

/// One step's command input for [`args_hash`]: its args as given, defaults left out, except
/// that a media path is the file it names: canonical (`..` and symlinks resolved) when it
/// exists, else absolute. The same words from another directory name another file, and
/// other words (`../media/a.mov` inside `media/`) the same one.
pub(crate) fn input(step: &Write) -> Value {
    let (cmd, args) = match step {
        Write::AssetAdd(a) => ("asset.add", asset::add_input(a)),
        Write::AssetUpdate(a) => ("asset.update", asset_update::input(a)),
        Write::ClipInsert(a) => ("clip.insert", json!(a)),
        Write::ClipTrim(a) => ("clip.trim", json!(a)),
        Write::ClipDelete(a) => ("clip.delete", json!(a)),
        Write::Edit(e) => (e.name(), e.args()),
    };
    json!({ "cmd": cmd, "args": args })
}

/// What one step's input hashes to in `argsHash` ([`input`]): `--timeline` (the line's own,
/// else the outer call's) and `--branch` only when given (Decision 7: an equivalent 4B call is
/// unchanged). An explicit `--branch` names the target, so the same key on another branch is
/// another command (review #26); the default branch is not hashed: it may move between
/// attempts (`fin try`), and a retry then still answers from the log. Pure: a keyed run hashes
/// its input before planning anything, to look its key up first.
pub(crate) fn hashed_input(step: &Write, timeline: Option<&str>, branch: Option<&str>) -> Value {
    let mut hashed = input(step);
    if let Some(tl) = timeline {
        hashed["timeline"] = json!(tl);
    }
    if let Some(branch) = branch {
        hashed["branch"] = json!(branch);
    }
    hashed
}

/// Plans one write step; `n` numbers placeholders in a batch (`$clip3`), `None` for a single
/// command (`$clip`). Returns the step's resolved values.
pub fn plan(b: &mut Builder<'_>, step: &Write, n: Option<usize>) -> Result<Value, CoreError> {
    let hashed = hashed_input(step, b.timeline.as_deref(), b.explicit_branch.as_deref());
    crate::diag::note_input(&hashed);
    b.inputs.push(hashed);
    let suffix = n.map(|n| n.to_string()).unwrap_or_default();
    let held = b.holds_error();
    let resolved = match step {
        Write::AssetAdd(a) => asset::plan_add(b, a, &builder::suffixed("$asset", &suffix)),
        Write::AssetUpdate(a) => asset_update::plan(b, a),
        Write::ClipInsert(a) => clip::plan_insert(b, a, &suffix),
        Write::ClipTrim(a) => clip::plan_trim(b, a),
        Write::ClipDelete(a) => clip::plan_delete(b, a),
        Write::Edit(e) => e.plan(b, &suffix),
    }
    .map_err(fixes::for_cli);
    let resolved = match resolved {
        Ok(r) => r,
        Err(e) => {
            let e = match n {
                Some(n) => with_detail(e, "line", json!(n)),
                None => e,
            };
            b.defer_step(e)?;
            Value::Null
        }
    };
    b.tag_step(b.inputs.len() - 1);
    if let Some(n) = n {
        b.tag_line(n);
        // A lenient build holds an op's validation error for the server: it names its line too.
        if !held {
            b.detail_held("line", json!(n));
        }
    }
    Ok(resolved)
}

/// Runs one write command.
pub fn write(backend: &dyn Backend, globals: &Globals, step: Write) -> Result<Value, CoreError> {
    let mut b = Builder::new(backend, globals)?;
    let hashed = hashed_input(
        &step,
        globals.timeline.as_deref(),
        globals.branch.as_deref(),
    );
    b.look_up(globals, &[hashed])?;
    let resolved = plan(&mut b, &step, None)?;
    b.finish(globals, resolved)
}

/// A batch line's envelope, closed as its schema says (`registry::batch_line`: `cmd`, and an
/// object `args`; nothing else). An unknown field (a `dryRun`, a misspelt `arg`) is `USAGE` for
/// the whole batch, before anything is planned (review #44).
fn batch_envelope(entry: &Value, n: usize) -> Result<(String, Value), CoreError> {
    let fix = "send one {\"cmd\",\"args\"} object per line; flags such as --dry-run go on the command line";
    let Some(map) = entry.as_object() else {
        return Err(usage(
            format!("line {n} is not a JSON object"),
            json!({}),
            fix,
        ));
    };
    if let Some(field) = map.keys().find(|k| !matches!(k.as_str(), "cmd" | "args")) {
        return Err(usage(
            format!("line {n} has an unknown field {field:?}"),
            json!({ "field": field, "allowed": ["cmd", "args"] }),
            fix,
        ));
    }
    let Some(cmd) = map.get("cmd").and_then(Value::as_str) else {
        return Err(usage(
            format!("line {n} has no \"cmd\""),
            json!({}),
            "add \"cmd\": \"clip.insert\" or similar",
        ));
    };
    let args = match map.get("args") {
        None => json!({}),
        Some(a) if a.is_object() => a.clone(),
        Some(_) => {
            return Err(usage(
                format!("line {n}: \"args\" is not an object"),
                json!({ "field": "args", "cmd": cmd }),
                format!("see `fin schema {cmd}`"),
            ));
        }
    };
    Ok((cmd.to_string(), args))
}

/// `fin batch`: JSONL of `{ "cmd", "args" }` on stdin → one transaction for the whole input
/// (plan 7G OD1). A line may hold any composable command (the registry's `composable` rows),
/// parsed as its command line is (`lines.rs`); line `n` binds the ids it creates as `$clipN`,
/// `$trackN`, `$fxN`, …. Every line is parsed, then every line is planned, before anything is
/// sent: the first failure names its `line` and nothing is committed.
pub fn batch(backend: &dyn Backend, globals: &Globals, input: &str) -> Result<Value, CoreError> {
    let mut steps = Vec::new();
    for (i, line) in input.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let n = i + 1;
        let at_line = |e: CoreError| with_detail(e, "line", json!(n));
        let entry: Value = serde_json::from_str(line).map_err(|e| {
            at_line(usage(
                format!("line {n} is not JSON: {e}"),
                json!({}),
                "send one {\"cmd\",\"args\"} object per line",
            ))
        })?;
        let (cmd, args) = batch_envelope(&entry, n).map_err(at_line)?;
        let step = lines::parse(n, &cmd, &args, globals.project.as_deref()).map_err(at_line)?;
        steps.push((n, step));
    }
    if steps.is_empty() {
        return Err(usage(
            "batch received no commands",
            json!({}),
            "pipe JSONL to stdin: {\"cmd\":\"clip.delete\",\"args\":{\"clip\":\"c1\"}}",
        ));
    }
    let mut b = Builder::new(backend, globals)?;
    // A keyed batch looks its key up before planning a line: a committed key is answered from
    // its commit (Task 3 design, 2026-11-20).
    let hashed: Vec<Value> = (steps.iter())
        .map(|(_, l)| {
            let tl = l.timeline.as_deref().or(globals.timeline.as_deref());
            hashed_input(&l.step, tl, globals.branch.as_deref())
        })
        .collect();
    b.look_up(globals, &hashed)?;
    let mut resolved = Vec::with_capacity(steps.len());
    for (n, step) in &steps {
        // An error naming its line already (a failure an earlier line held) keeps it.
        let r = lines::plan(&mut b, step, Some(*n)).map_err(|e| match e.details.get("line") {
            Some(_) => e,
            None => with_detail(e, "line", json!(n)),
        })?;
        resolved.push(lines::result("line", *n, step, r));
    }
    b.finish(globals, Value::Array(resolved))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod builder_tests;

#[cfg(test)]
mod error_bound_tests;

#[cfg(test)]
mod idem_author_tests;
