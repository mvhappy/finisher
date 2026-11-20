//! `Builder`: accumulates ops for one transaction while tracking the state they produce.

use std::collections::BTreeMap;

use fin_core::{CoreError, ItemBody, MemIds, Op, Project, SCHEMA_VERSION, Tx, apply_tx};
use serde_json::{Value, json};

use super::{
    Globals, IN_FLIGHT_CODES, args_hash, author, echo, idem_key_reused, lookup, same_command,
    target_branch,
};
use crate::backend::{Backend, Snapshot};
use crate::output::{USAGE, VALIDATION, exit_code, usage};

/// Accumulates ops for one transaction while tracking the state they produce.
pub struct Builder<'a> {
    pub backend: &'a dyn Backend,
    base: Snapshot,
    /// The branch reference the tx is committed to.
    branch: String,
    author: String,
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
    /// Each planned step's command input, `{cmd, args}` ([`args_hash`]).
    pub(super) inputs: Vec<Value>,
    /// `--timeline`: the timeline commands that name none act on (default: the first).
    pub timeline: Option<String>,
    /// `--project`: the folder an agent session's file arguments are confined to (14c).
    pub project: Option<std::path::PathBuf>,
    /// `--branch` as given (hashed into `argsHash` when present).
    pub(super) explicit_branch: Option<String>,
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

/// Whether `ops` may need font pins (plan 4C Decision 35): caption text or styles. Other ops
/// add no face and no script, so they are not sent to `fonts.plan`.
fn needs_fonts(ops: &[Op]) -> bool {
    ops.iter().any(|op| {
        let name = op.name();
        name.starts_with("caption.")
            || name.starts_with("style.")
            || match op {
                Op::ItemInsert(i) => matches!(i.body, ItemBody::Caption { .. }),
                Op::ItemRestore(r) => matches!(r.item.body, ItemBody::Caption { .. }),
                _ => false,
            }
    })
}

/// What `resolved.fonts` says about one planned pin: its op, key and source.
fn pin_echo(op: &Op) -> Value {
    let v = serde_json::to_value(op).unwrap_or(Value::Null);
    json!({ "op": op.name(), "key": v.get("key"), "source": v.pointer("/pin/source") })
}

pub(super) fn with_detail(mut e: CoreError, key: &str, value: Value) -> CoreError {
    if let Some(map) = e.details.as_object_mut() {
        map.insert(key.to_string(), value);
    }
    e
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
            ids,
            bound: BTreeMap::new(),
            ops: Vec::new(),
            lenient,
            deferred: None,
            unplanned: None,
            deferred_first: false,
            lines: Vec::new(),
            inputs: Vec::new(),
            project: globals.project.clone(),
            timeline: globals.timeline.clone(),
            explicit_branch: globals.branch.clone(),
        })
    }

    /// Keeps a step's planning error for [`Builder::finish`] when the build is lenient (a
    /// retry may find its tx committed: a composed command plans against a state its first
    /// attempt changed, e.g. `item unlink lk1` once lk1 is gone). Returns the error otherwise.
    pub(super) fn defer_step(&mut self, e: CoreError) -> Result<(), CoreError> {
        if self.lenient && exit_code(&e.code) == VALIDATION {
            if self.unplanned.is_none() {
                self.deferred_first = self.deferred.is_some();
            }
            self.unplanned.get_or_insert(e);
            return Ok(());
        }
        // A step's bad input after a held failure: the held one came first, and is the answer
        // (no commit took this input, so no key can have committed it).
        if exit_code(&e.code) == USAGE
            && let Some(first) = self.first_held()
        {
            return Err(first.clone());
        }
        Err(e)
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

    /// The `font.pin` ops the server plans for this tx (Decision 35), and what
    /// `resolved.fonts` says. Nothing for a tx without caption text or styles, or for a
    /// lenient build that already failed locally (a retry: its commit holds its pins);
    /// offline, nothing is planned and `measured` is false.
    fn plan_fonts(&self) -> Result<(Vec<Op>, Option<Value>), CoreError> {
        if !needs_fonts(&self.ops) || self.deferred.is_some() || self.unplanned.is_some() {
            return Ok((Vec::new(), None));
        }
        if self.backend.dry_run_only() {
            return Ok((
                Vec::new(),
                Some(json!({ "planned": [], "measured": false })),
            ));
        }
        let plan = self.backend.fonts_plan(&self.branch, &self.ops)?;
        let planned: Vec<Value> = plan.ops.iter().map(pin_echo).collect();
        Ok((
            plan.ops,
            Some(json!({ "planned": planned, "notes": plan.notes })),
        ))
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
            ops,
        }
    }

    /// Commits (or dry-runs) the planned ops and builds the write document.
    pub fn finish(self, globals: &Globals, resolved: Value) -> Result<Value, CoreError> {
        let tx_id = match &globals.idem_key {
            Some(key) if key.trim().is_empty() => {
                return Err(usage(
                    "--idem-key must not be empty",
                    json!({ "field": "idem-key" }),
                    "pass a non-empty key",
                ));
            }
            Some(key) => key.clone(),
            None => ulid::Ulid::new().to_string(),
        };
        let mut tx = self.tx(self.ops.clone());
        tx.tx_id = tx_id;
        if globals.idem_key.is_some() {
            tx.args_hash = Some(args_hash(&self.inputs));
        }
        let dry = globals.dry_run || self.backend.dry_run_only();
        // A retry (`--idem-key`): ask what became of the key first, for a `--dry-run` too
        // (spec §3.11: a committed key answers that commit, without `dryRun`). Already
        // committed: that commit is the answer (with the pins it was planned with). Set aside
        // (lost to another server's history, salvaged): it is reported, never sent again
        // blindly.
        let earlier = match &globals.idem_key {
            Some(_) if !self.backend.dry_run_only() => lookup(self.backend, &tx.tx_id)?,
            _ => None,
        };
        // The key is bound to its author too (D3, #305), when fin knows its own: without a
        // credential. Under one the server stamps the author, and the record is answered as it
        // was before #305 (an open question for the owner, #339).
        if let Some(e) = earlier
            .as_ref()
            .and_then(|c| super::another_authors(c, &self.author))
        {
            return Err(e);
        }
        // Nothing committed under the key: the first failure (a held op error or a step that
        // could not be planned, whichever came first) is the answer.
        if let (None, Some(_)) = (&earlier, &self.unplanned)
            && let Some(first) = self.first_held()
        {
            return Err(first.clone());
        }
        let mut fonts = None;
        if earlier.is_none() {
            let (pins, echo) = self.plan_fonts().map_err(|e| self.at_line(e, 0))?;
            fonts = echo;
            tx.ops.splice(0..0, pins);
        }
        let pins = tx.ops.len() - self.ops.len();
        let resolved = with_fonts(resolved, &fonts);
        if dry && earlier.is_none() {
            // Nothing committed under the key: the plan must hold locally after all.
            if let Some(e) = self.deferred {
                return Err(e);
            }
            let applied = apply_tx(
                &self.base.project,
                &tx,
                &mut MemIds::after(&self.base.project),
            )?;
            let mut doc = json!({
                "dryRun": true,
                "txId": tx.tx_id,
                "bindings": applied.bindings,
                "diff": applied.diff,
                "resolved": resolved,
            });
            batch_fonts(&mut doc, fonts);
            return Ok(doc);
        }
        let generation = self.base.generation.as_ref();
        // Whether the answer is the commit this attempt just sent (so on its branch).
        let mut fresh = earlier.is_none();
        let sent = match earlier {
            Some(c) => Ok(c),
            None => (self.backend.commit(&tx, generation)).map_err(|e| self.at_line(e, pins)),
        };
        let committed = match (sent, &self.deferred) {
            (Ok(committed), _) => committed,
            // The answer was lost (timeout, dropped connection): ask whether it landed.
            (Err(e), _) if IN_FLIGHT_CODES.contains(&e.code.as_str()) => {
                fresh = false;
                match lookup(self.backend, &tx.tx_id) {
                    // Found: this attempt's commit, or another principal's that claimed the key
                    // first (D3, #305), when fin knows its own author.
                    Ok(Some(c)) => match super::another_authors(&c, &self.author) {
                        Some(theirs) => return Err(theirs),
                        None => c,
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
                if e.code != "IDEM_KEY_REUSED" && exit_code(&e.code) == VALIDATION =>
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
            return Err(idem_key_reused(&committed));
        }
        // A commit found under the key (not the one just sent) is bound to its branch too, as
        // the store binds it (D3): the default branch is not hashed, so a retry after it moved
        // hashes the same but is another command.
        if !fresh && let Some(requested) = self.other_branch(&committed.tx.branch) {
            return Err(super::idem_key_on_another_branch(&committed, &requested));
        }
        let mut resolved = resolved;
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
            echo::from_commit(&mut resolved, &self.inputs, &committed, after.as_ref());
        }
        super::keyframe::echo_key(&mut resolved, &committed);
        let mut doc = json!({
            "rev": committed.rev,
            "txId": committed.tx.tx_id,
            "bindings": committed.bindings,
            "diff": committed.diff,
            "resolved": resolved,
        });
        batch_fonts(&mut doc, fonts);
        Ok(doc)
    }
}

/// `resolved.fonts` on a single command's echo (an object).
fn with_fonts(mut resolved: Value, fonts: &Option<Value>) -> Value {
    if let (Some(f), Some(map)) = (fonts, resolved.as_object_mut()) {
        map.insert("fonts".into(), f.clone());
    }
    resolved
}

/// A batch's echo is a list of steps: its fonts go on the document.
fn batch_fonts(doc: &mut Value, fonts: Option<Value>) {
    if let Some(f) = fonts
        && doc["resolved"].is_array()
    {
        doc["fonts"] = f;
    }
}
