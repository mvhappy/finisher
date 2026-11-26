//! `Builder`: accumulates ops for one transaction while tracking the state they produce.

use std::collections::BTreeMap;

use fin_core::{CommittedTx, CoreError, MemIds, Op, Project, SCHEMA_VERSION, Tx, apply_tx};
use serde_json::{Value, json};

use super::{
    Globals, IN_FLIGHT_CODES, args_hash, author, echo, echo_owner, idem_key_reused, lookup,
    same_command, target_branch,
};
use crate::backend::{Backend, CommitOpts, Snapshot};
use crate::output::{USAGE, VALIDATION, exit_code, usage};

#[path = "dry_plan.rs"]
mod dry_plan;

/// Accumulates ops for one transaction while tracking the state they produce.
pub struct Builder<'a> {
    pub backend: &'a dyn Backend,
    base: Snapshot,
    /// The branch reference the tx is committed to.
    branch: String,
    author: String,
    /// `--idem-key`.
    tx_key: Option<String>,
    /// The base project with every planned op applied.
    pub work: Project,
    ids: MemIds,
    bound: BTreeMap<String, String>,
    ops: Vec<Op>,
    /// `--idem-key` with a server (also for `--dry-run`): an op that fails local validation is
    /// kept, because it may be a retry of a tx that already committed (that commit is then the
    /// answer); with nothing committed, a real commit sends it and a dry run returns the error.
    lenient: bool,
    /// The first local validation error a lenient build let through.
    deferred: Option<CoreError>,
    /// The first step a lenient build could not plan at all (it pushed no ops): answered from
    /// the log when the key already committed, else returned, never sent as a partial tx.
    unplanned: Option<CoreError>,
    /// Whether [`Builder::deferred`] was held before [`Builder::unplanned`] (the first failure
    /// is reported).
    deferred_first: bool,
    /// The batch line each planned op came from (empty for one command).
    lines: Vec<usize>,
    /// The step (index into [`Builder::inputs`]) each planned op came from.
    step_ops: Vec<usize>,
    /// [`Builder::look_up`] ran (a keyed run asks before planning; [`Builder::finish`] asks
    /// itself for a caller that did not).
    looked: bool,
    /// The input's `argsHash`, for a keyed run, computed before planning.
    hash: Option<String>,
    /// The commit the key already holds: the answer. Planning only shapes the echo then, and
    /// never fails the call (Task 3 design, 2026-11-20).
    replay: Option<CommittedTx>,
    /// Each planned step's command input, `{cmd, args}` ([`args_hash`]).
    pub(super) inputs: Vec<Value>,
    /// `--timeline`: the timeline commands that name none act on (default: the first).
    pub timeline: Option<String>,
    /// `--project`: the folder an agent session's file arguments are confined to (14c).
    pub project: Option<std::path::PathBuf>,
    /// `--branch` as given (hashed into `argsHash` when present).
    pub(super) explicit_branch: Option<String>,
    /// `fin apply`'s `expect.rev` when the snapshot is behind it ([`Builder::refuse_behind`]).
    behind: Option<u64>,
}

/// `$name` with a batch line's number: `$clip` → `$clip3`, `$split2` → `$split2_3`.
pub(super) fn suffixed(placeholder: &str, suffix: &str) -> String {
    if suffix.is_empty() {
        placeholder.to_string()
    } else if placeholder.ends_with(|c: char| c.is_ascii_digit()) {
        format!("{placeholder}_{suffix}")
    } else {
        format!("{placeholder}{suffix}")
    }
}

/// Replaces every string of `value` that `names` maps (echo data of a composed step).
pub fn rename_json(value: &mut Value, names: &BTreeMap<String, String>) {
    match value {
        Value::String(s) => {
            if let Some(n) = names.get(s.as_str()) {
                *s = n.clone();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rename_json(v, names)),
        Value::Object(map) => map.values_mut().for_each(|v| rename_json(v, names)),
        _ => {}
    }
}

#[path = "builder_expect.rs"]
mod expect;
#[path = "builder_fonts.rs"]
mod fonts_echo;
use fonts_echo::{put_echo, with_fonts};

pub(super) fn with_detail(mut e: CoreError, key: &str, value: Value) -> CoreError {
    if let Some(map) = e.details.as_object_mut() {
        map.insert(key.to_string(), value);
    }
    e
}

/// `IDEM_KEY_REUSED {compared: false}`: a commit without `argsHash` (an older fin, another
/// client) and a retry that could not be planned now, so nothing tells whether it is this
/// command's (#387).
fn not_compared(committed: &CommittedTx) -> CoreError {
    let (key, rev) = (&committed.tx.tx_id, committed.rev);
    let mut e = with_detail(idem_key_reused(committed), "compared", json!(false));
    e.message = format!(
        "--idem-key {key} committed at rev {rev} without an argsHash, and this command could not be planned now, so the two could not be compared"
    );
    e.with_fix(format!(
        "fin log {key} shows that commit: if it is this command, it already landed; for a different command use a new --idem-key"
    ))
}

impl<'a> Builder<'a> {
    /// The branch reference the tx is committed to.
    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub fn new(backend: &'a dyn Backend, globals: &Globals) -> Result<Builder<'a>, CoreError> {
        let branch = target_branch(backend, globals)?;
        let base = backend.snapshot(&branch)?;
        let ids = MemIds::after(&base.project);
        // A `--dry-run` with a key is lenient too: the key may have committed, and then that
        // commit is the answer, not a plan against the state it made (review #31).
        let lenient = globals.idem_key.is_some() && !backend.dry_run_only();
        Ok(Builder {
            backend,
            work: base.project.clone(),
            base,
            branch,
            author: author(),
            tx_key: globals.idem_key.clone(),
            ids,
            bound: BTreeMap::new(),
            ops: Vec::new(),
            lenient,
            deferred: None,
            unplanned: None,
            deferred_first: false,
            lines: Vec::new(),
            step_ops: Vec::new(),
            looked: false,
            hash: None,
            replay: None,
            inputs: Vec::new(),
            project: globals.project.clone(),
            timeline: globals.timeline.clone(),
            explicit_branch: globals.branch.clone(),
            behind: None,
        })
    }

    /// Keeps a step's planning error for [`Builder::finish`] when the build is lenient (a
    /// retry may find its tx committed: a composed command plans against a state its first
    /// attempt changed, e.g. `item unlink lk1` once lk1 is gone). Returns the error otherwise.
    pub(super) fn defer_step(&mut self, e: CoreError) -> Result<(), CoreError> {
        // A committed key: this plan only shapes the echo, whatever failed.
        if self.replay.is_some() {
            self.unplanned.get_or_insert(e);
            return Ok(());
        }
        if self.lenient && exit_code(&e.code, e.class.as_deref()) == VALIDATION {
            if self.unplanned.is_none() {
                self.deferred_first = self.deferred.is_some();
            }
            self.unplanned.get_or_insert(e);
            return Ok(());
        }
        // A step's bad input after a held failure: the held one came first, and is the answer
        // (no commit took this input, so no key can have committed it).
        let e = match self.first_held() {
            Some(first) if exit_code(&e.code, e.class.as_deref()) == USAGE => first.clone(),
            _ => e,
        };
        // The key may have committed since it was looked up (another attempt of this command):
        // that commit is the answer, not this plan's failure.
        if self.look_again()? {
            self.unplanned.get_or_insert(e);
            return Ok(());
        }
        Err(e)
    }

    /// A keyed run, before planning: rejects an empty key, hashes the input (`inputs`, each
    /// step's [`super::hashed_input`]) and asks what became of the key. A committed key is
    /// answered from its commit: another author's (#305), another command's (`argsHash`) or
    /// another branch's (D3) is `IDEM_KEY_REUSED` now, before any step is planned.
    pub(super) fn look_up(&mut self, globals: &Globals, inputs: &[Value]) -> Result<(), CoreError> {
        self.looked = true;
        match &globals.idem_key {
            Some(key) if key.trim().is_empty() => Err(usage(
                "--idem-key must not be empty",
                json!({ "field": "idem-key" }),
                "pass a non-empty key",
            )),
            Some(key) => {
                self.hash = Some(args_hash(inputs));
                if self.backend.dry_run_only() {
                    return Ok(());
                }
                match lookup(self.backend, key)? {
                    Some(c) => self.adopt(c),
                    None => Ok(()),
                }
            }
            None => Ok(()),
        }
    }

    /// Takes `committed`, the record the key names, as the answer, unless it is another
    /// author's, another command's or on another branch.
    fn adopt(&mut self, committed: CommittedTx) -> Result<(), CoreError> {
        if let Some(e) = super::another_authors(self.backend, &committed, &self.author)? {
            return Err(e);
        }
        if let (Some(ours), Some(theirs)) = (&self.hash, &committed.tx.args_hash)
            && ours != theirs
        {
            return Err(idem_key_reused(&committed));
        }
        if let Some(requested) = self.other_branch(&committed.tx.branch) {
            return Err(super::idem_key_on_another_branch(&committed, &requested));
        }
        self.replay = Some(committed);
        Ok(())
    }

    /// Before a keyed run returns a failure or a server plan: whether its key committed
    /// meanwhile (then [`Builder::replay`] holds that commit).
    fn look_again(&mut self) -> Result<bool, CoreError> {
        let Some(key) = self
            .tx_key
            .clone()
            .filter(|_| self.lenient && self.replay.is_none())
        else {
            return Ok(false);
        };
        match lookup(self.backend, &key) {
            Ok(Some(c)) => self.adopt(c).map(|()| true),
            Err(aside) if aside.code == "TX_SET_ASIDE" => Err(aside),
            _ => Ok(false),
        }
    }

    /// A keyed run's failure after planning (`fonts.plan`): the commit its key made meanwhile,
    /// which is then the answer (#386), else `e`.
    fn answer_or(&mut self, e: CoreError) -> Result<CommittedTx, CoreError> {
        match self.look_again()? {
            true => Ok(self.replay.take().expect("adopted")),
            false => Err(e),
        }
    }

    /// The first failure a lenient build held: an op's validation error or a step that could
    /// not be planned, whichever came first.
    fn first_held(&self) -> Option<&CoreError> {
        match (&self.deferred, &self.unplanned) {
            (Some(d), Some(_)) if self.deferred_first => Some(d),
            (_, Some(u)) => Some(u),
            (d, None) => d.as_ref(),
        }
    }

    /// Whether a local validation error is held for [`Builder::finish`] (a lenient build).
    pub(super) fn holds_error(&self) -> bool {
        self.deferred.is_some()
    }

    /// Marks the ops planned since the last call as step `i`'s.
    pub(super) fn tag_step(&mut self, i: usize) {
        self.step_ops.resize(self.ops.len(), i);
    }

    /// Marks the ops planned since the last call as batch line `n`'s.
    pub(super) fn tag_line(&mut self, n: usize) {
        self.lines.resize(self.ops.len(), n);
    }

    /// Adds `line` to an error naming the op it failed on (`details.opIndex`, in a tx whose
    /// first `pins` ops are planned font pins), unless it names one already.
    fn at_line(&self, e: CoreError, pins: usize) -> CoreError {
        if e.details.get("line").is_some() {
            return e;
        }
        let line = (e.details.get("opIndex").and_then(Value::as_u64))
            .and_then(|i| (i as usize).checked_sub(pins))
            .and_then(|i| self.lines.get(i).copied());
        match line {
            Some(n) => with_detail(e, "line", json!(n)),
            None => e,
        }
    }

    /// Adds `key: value` to the held validation error (the batch line whose op made it).
    pub(super) fn detail_held(&mut self, key: &str, value: Value) {
        if let Some(e) = self.deferred.take() {
            self.deferred = Some(with_detail(e, key, value));
        }
    }

    /// Pushes the ops of a `fin_core::compose` builder, planned against [`Builder::work`] (so
    /// naming working ids): ids this tx bound go back to the placeholders that bound them, and
    /// the builder's own placeholders (`$clip`, `$split`, …) gain `suffix` (a batch line's
    /// number; empty for one command). Returns the renaming, for the step's echo
    /// ([`rename_json`]).
    pub fn push_composed(
        &mut self,
        ops: Vec<Op>,
        suffix: &str,
    ) -> Result<BTreeMap<String, String>, CoreError> {
        let mut names: BTreeMap<String, String> = self
            .bound
            .iter()
            .map(|(placeholder, id)| (id.clone(), placeholder.clone()))
            .collect();
        if !suffix.is_empty() {
            for op in &ops {
                if let Some(p) = op.allocates() {
                    names.insert(p.to_string(), suffixed(p, suffix));
                }
            }
        }
        for mut op in ops {
            op.for_each_ref(|r| {
                if let Some(n) = names.get(r.as_str()) {
                    *r = n.clone();
                }
            });
            self.push(op)?;
        }
        Ok(names)
    }

    /// The id a reference names in the working copy: placeholders bound by earlier steps map to
    /// their working ids, anything else is returned unchanged.
    pub fn id(&self, reference: &str) -> String {
        self.bound
            .get(reference)
            .cloned()
            .unwrap_or_else(|| reference.to_string())
    }

    /// Validates `op` against the working copy and appends it to the transaction.
    pub fn push(&mut self, op: Op) -> Result<(), CoreError> {
        let mut local = op.clone();
        // New-entity placeholders stay as written: the work copy binds them itself.
        // A placeholder an earlier step bound names that entity (a later `keyframe.set` of it).
        let allocated = local
            .allocates()
            .filter(|p| !self.bound.contains_key(*p))
            .map(str::to_string);
        local.for_each_ref(|r| {
            if allocated.as_deref() != Some(r.as_str()) {
                *r = self.id(r);
            }
        });
        let tx = self.tx(vec![local]);
        let applied = match apply_tx(&self.work, &tx, &mut self.ids) {
            Ok(applied) => applied,
            Err(e) => {
                let e = with_detail(e, "opIndex", json!(self.ops.len()));
                if !self.lenient {
                    return Err(e);
                }
                self.deferred.get_or_insert(e);
                self.ops.push(op);
                return Ok(());
            }
        };
        self.bound.extend(applied.bindings);
        self.work = applied.project;
        self.ops.push(op);
        Ok(())
    }

    /// Whether `id` (a commit's branch, always an id) is the branch this plan read.
    /// The branch this attempt's reference resolves to when that is another branch than `id`
    /// (the one its key committed to, D3, review of NODE-7): a keyed retry after the default
    /// branch moved. A reference the listing cannot resolve (renamed or archived since, or no
    /// listing) leaves the key's own branch standing, as the store does.
    fn other_branch(&self, id: &str) -> Option<String> {
        if id == self.branch {
            return None;
        }
        let views = super::branch::list(self.backend, true).ok()?;
        let view = super::branch::find(&views, &self.branch).ok()?;
        let mine = view["id"].as_str()?;
        (mine != id).then(|| mine.to_string())
    }

    fn names_branch(&self, id: &str) -> bool {
        id == self.branch
            || super::branch::list(self.backend, true)
                .ok()
                .and_then(|views| super::branch::find(&views, &self.branch).ok())
                .is_some_and(|v| v["id"] == id)
    }

    fn tx(&self, ops: Vec<Op>) -> Tx {
        Tx {
            tx_id: String::new(),
            author: self.author.clone(),
            branch: self.branch.clone(),
            base_rev: self.base.rev,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops,
        }
    }

    /// Commits (or dry-runs) the planned ops and builds the write document.
    pub fn finish(self, globals: &Globals, resolved: Value) -> Result<Value, CoreError> {
        self.finish_with(globals, resolved, CommitOpts::default())
    }

    /// [`Builder::finish`] with `opts` (`expect_rev`, sent with the commit or the server's
    /// plan; [`Builder::expect_head`] checks it against the snapshot before planning).
    pub fn finish_with(
        mut self,
        globals: &Globals,
        resolved: Value,
        mut opts: CommitOpts,
    ) -> Result<Value, CoreError> {
        if !self.looked {
            let inputs = self.inputs.clone();
            self.look_up(globals, &inputs)?;
        }
        if let Some(doc) = (self.unchanged_repin(globals, &resolved)).or(self.noop(&resolved)) {
            return Ok(doc);
        }
        let mut tx = self.tx(self.ops.clone());
        tx.tx_id = (globals.idem_key.clone()).unwrap_or_else(|| ulid::Ulid::new().to_string());
        tx.args_hash = self.hash.clone();
        opts.min_schema_version = self.base.served_schema.and_then(crate::backend::send_floor);
        crate::seen::write::for_write(self.backend, &self.branch, &self.base, &mut tx, &mut opts)?;
        let dry = globals.dry_run || self.backend.dry_run_only();
        // Nothing committed under the key when it was looked up: the first failure (a held op
        // error or a step that could not be planned, whichever came first) is the answer,
        // unless the key committed since.
        if self.replay.is_none()
            && self.unplanned.is_some()
            && let Some(first) = self.first_held().cloned()
            && !self.look_again()?
        {
            return Err(self.moved_or(globals, first));
        }
        if dry && self.replay.is_none() && self.deferred.is_some() && !self.look_again()? {
            // Nothing committed under the key: the plan must hold locally after all.
            return Err(self.deferred.take().expect("held"));
        }
        // A retry (`--idem-key`) whose key committed (spec §3.11: also for a `--dry-run`, which
        // then answers that commit, without `dryRun`): that commit, with the pins it was
        // planned with, is the answer, as [`Builder::look_up`] found it, a failure of
        // `fonts.plan` finds it ([`Builder::answer_or`]), or the dry run's plan finds or
        // answers it ([`Builder::dry_answer`], #601, #617).
        let mut earlier = self.replay.take();
        let mut fonts = None;
        if earlier.is_none() {
            match self.plan_fonts(opts.min_schema_version) {
                Ok((pins, echo)) => {
                    fonts = echo;
                    tx.ops.splice(0..0, pins);
                }
                Err(e) => earlier = Some(self.answer_or(self.at_line(e, 0))?),
            }
        }
        let pins = tx.ops.len() - self.ops.len();
        let mut resolved = resolved;
        if dry && earlier.is_none() {
            let planned = with_fonts(resolved.clone(), &fonts);
            // The commit that landed meanwhile holds its own pins: this attempt's are not what
            // it planned, so they are not echoed (the commit's are, as for any replay, #682).
            // `dry_answer` looked the key up on a planning failure already (#617).
            earlier = Some(
                match self.dry_answer(&tx, pins, planned, fonts.clone(), &opts)? {
                    Some(doc) => return Ok(doc),
                    None => self.replay.take().expect("adopted"),
                },
            );
        }
        let replayed = earlier.is_some();
        let generation = self.base.generation.as_ref();
        // Whether the answer is the commit this attempt just sent (so on its branch).
        let mut fresh = earlier.is_none();
        let sent = match earlier {
            Some(c) => Ok(c),
            None => {
                (self.backend.commit(&tx, generation, &opts)).map_err(|e| self.at_line(e, pins))
            }
        };
        let committed = match (sent, &self.deferred) {
            (Ok(committed), _) => committed,
            // The answer was lost (timeout, dropped connection): ask whether it landed.
            (Err(e), _) if IN_FLIGHT_CODES.contains(&e.code.as_str()) => {
                fresh = false;
                match lookup(self.backend, &tx.tx_id) {
                    // Found: this attempt's commit, or another principal's that claimed the key
                    // first (D3, #305, #339). Its author unknown (`auth.whoami` failed): the
                    // outcome stays the in-flight error.
                    Ok(Some(c)) => match super::another_authors(self.backend, &c, &self.author) {
                        Ok(Some(theirs)) => return Err(theirs),
                        Ok(None) => c,
                        Err(_) => return Err(e),
                    },
                    Err(aside) if aside.code == "TX_SET_ASIDE" => return Err(aside),
                    _ => return Err(e),
                }
            }
            // The server also rejected it as invalid, so it was not a retry after all: report the
            // local error, which names the failing input. Any other server answer (conflict,
            // shutting down, internal, transport) is the more useful one and keeps its exit code,
            // and so is the store's verdict on the key (`IDEM_KEY_REUSED`: another command or
            // another principal holds it, maybe claimed after this attempt looked, #305).
            (Err(e), Some(local))
                if e.code != "IDEM_KEY_REUSED"
                    && exit_code(&e.code, e.class.as_deref()) == VALIDATION =>
            {
                return Err(local.clone());
            }
            (Err(e), _) => return Err(e),
        };
        // The command input's hash decides when both have one; a commit without one (an older
        // fin, another client) is compared by its ops.
        let reused = match (&tx.args_hash, &committed.tx.args_hash) {
            (Some(ours), Some(theirs)) => ours != theirs,
            _ => !same_command(&tx.ops, &committed.tx.ops),
        };
        if reused {
            // Without a hash only the ops tell, and a retry that could not plan has none to
            // compare: fail closed, saying so (#387).
            if committed.tx.args_hash.is_none() && self.unplanned.is_some() {
                return Err(not_compared(&committed));
            }
            return Err(idem_key_reused(&committed));
        }
        // A lost answer found under the key is bound to its branch too, as the store binds it
        // (D3): the default branch is not hashed, so a retry after it moved hashes the same but
        // is another command. (A replayed commit was checked before planning.)
        if !fresh
            && !replayed
            && let Some(requested) = self.other_branch(&committed.tx.branch)
        {
            return Err(super::idem_key_on_another_branch(&committed, &requested));
        }
        // A commit answered from the log echoes its own pins, as its first answer did (#682).
        let fonts = self.answered_fonts(replayed, &committed.tx.ops, fonts);
        // Which committed op is which step's: this attempt's own record for a commit it sent,
        // else what the commit proves (`echo_owner`).
        let sent = (!replayed).then_some((tx.ops.as_slice(), pins, self.step_ops.as_slice()));
        let owner = echo_owner::owner(resolved.is_array(), sent, &committed.tx.ops, &self.inputs);
        // A retry answered from the log, a lost answer found again or a rebased commit: the
        // plan's values are not the commit's (review #48). Revs are per branch, so the plan's
        // base says nothing of a commit on another branch (the default moved since).
        let ours = fresh || self.names_branch(&committed.tx.branch);
        let canonical = || {
            fin_core::canonicalize(&self.base.project, &tx)
                .map_or_else(|_| tx.ops.clone(), |t| t.ops)
        };
        if !(ours && echo::planned_is_committed(&canonical(), self.base.rev, &committed)) {
            let after = if ours && committed.rev == self.base.rev {
                Some(self.base.project)
            } else if !ours || committed.rev > self.base.rev {
                (self.backend.snapshot(&committed.tx.branch).ok())
                    .filter(|s| s.rev == committed.rev)
                    .map(|s| s.project)
            } else {
                None
            };
            echo::from_commit(
                &mut resolved,
                &self.inputs,
                &committed,
                after.as_ref(),
                &owner,
            );
        }
        super::keyframe::echo_key(&mut resolved, &committed, &owner);
        let mut doc = json!({
            "kind": "committed",
            "rev": committed.rev,
            "txId": committed.tx.tx_id,
            "bindings": committed.bindings,
            "diff": committed.diff,
        });
        put_echo(&mut doc, with_fonts(resolved, &fonts), fonts);
        Ok(doc)
    }
}
