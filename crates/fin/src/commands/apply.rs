//! `fin apply <spec.json|->` (plan 7G Decisions 5–7): a declarative edit list as one
//! transaction. Every edit is parsed as its command line is (`lines.rs`) and planned into one
//! [`Builder`] before anything is sent; the first failure is `APPLY_INVALID {index, error}`
//! (exit 3; a denial such as `PATH_NOT_ALLOWED` keeps its code, with `index`) and nothing is
//! committed. The answer is the commit's delta plus `resolved: [{index,
//! cmd, resolved}]`; edit `i` binds the ids it creates as `$clip<i>`, `$track<i>`, ….
//!
//! `expect.rev` is the branch head the spec was written against: the commit is sent with
//! `expectRev`, and the server refuses another head with `CONFLICT {reason: headMoved,
//! expected, head}` (exit 4) instead of rebasing; a `--dry-run` compares it with the snapshot's
//! head and answers the same. It is part of the args hash, so a keyed retry with another
//! `expect` is `IDEM_KEY_REUSED`; a keyed retry of a commit that landed answers that commit.
//! `fin apply` and `fin batch` share the planner: they differ in input, `expect` and (Task 5)
//! paper edits.

use clap::Args;
use fin_core::{CoreError, Tx};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Builder, Globals, hashed_input, lines};
use crate::backend::{Backend, CommitOpts};
use crate::output::{USAGE, VALIDATION, exit_code};

#[path = "apply_spec.rs"]
pub mod apply_spec;
use apply_spec::Edit;

#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyArgs {
    /// The spec file (`{version: 1, edits: [{cmd, args}], expect?: {rev}}`), or `-` for stdin.
    #[arg(value_name = "spec-file")]
    pub spec: String,
}

/// `fin apply`.
pub fn run(backend: &dyn Backend, globals: &Globals, a: &ApplyArgs) -> Result<Value, CoreError> {
    let text = apply_spec::read(&a.spec)?;
    let spec = apply_spec::parse(&text)?.map_err(|(index, e)| at_edit(index, e))?;
    let project = globals.project.as_deref();
    let mut parsed = Vec::with_capacity(spec.edits.len());
    for (index, edit) in spec.edits.iter().enumerate() {
        let Edit::Line { cmd, args } = edit;
        let line = lines::parse(index, cmd, args, project).map_err(|e| at_edit(index, e))?;
        parsed.push((index, cmd.as_str(), line));
    }
    let mut b = Builder::new(backend, globals)?;
    let mut hashed: Vec<Value> = (parsed.iter())
        .map(|(_, _, l)| {
            let tl = l.timeline.as_deref().or(globals.timeline.as_deref());
            hashed_input(&l.step, tl, globals.branch.as_deref())
        })
        .collect();
    // The head the spec expects is part of what was asked for (Decision 6).
    if let Some(rev) = spec.expect_rev {
        hashed.push(json!({ "expect": { "rev": rev } }));
    }
    // A committed key is answered from its commit, before an edit is planned (Task 3 design).
    b.look_up(globals, &hashed)?;
    let mut resolved = Vec::with_capacity(parsed.len());
    for (index, cmd, line) in &parsed {
        // An edit's failure names its edit (`line`); one without (the key's verdict) is not
        // an edit's.
        let r = lines::plan(&mut b, line, Some(*index)).map_err(by_edit)?;
        resolved.push(json!({ "index": index, "cmd": cmd, "resolved": r }));
    }
    let opts = CommitOpts {
        expect_rev: spec.expect_rev,
    };
    b.finish_with(globals, Value::Array(resolved), opts)
        .map_err(by_edit)
}

/// The edit an error names (`details.line`: the builder numbers an edit by its index).
fn line_of(e: &CoreError) -> Option<usize> {
    e.details
        .get("line")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
}

/// A failure the builder numbered by its edit (`line`), as [`at_edit`]: a step's own, a local
/// error a keyed build held for the server, a server's that names an op; one without a `line`
/// (the key's verdict, the server's) is the answer as it is.
fn by_edit(e: CoreError) -> CoreError {
    match line_of(&e) {
        Some(i) => at_edit(i, e),
        None => e,
    }
}

/// Edit `index`'s failure: a usage or validation error is `APPLY_INVALID` ([`invalid`]); any
/// other (`PATH_NOT_ALLOWED`, a denial an agent must not retry; a conflict; the server
/// unavailable) keeps its code and exit, with `details.index`.
fn at_edit(index: usize, mut e: CoreError) -> CoreError {
    if matches!(exit_code(&e.code), USAGE | VALIDATION) {
        return invalid(index, e);
    }
    if let Some(map) = e.details.as_object_mut() {
        map.remove("line");
        map.insert("index".into(), json!(index));
    }
    e
}

/// `APPLY_INVALID {index, error}` (exit 3): `error` is edit `index`'s own `{code, message,
/// details, fix?}`, without the `line` the builder numbered it by.
fn invalid(index: usize, mut e: CoreError) -> CoreError {
    if let Some(map) = e.details.as_object_mut() {
        map.remove("line");
    }
    let mut error = json!({ "code": e.code, "message": e.message, "details": e.details });
    if let Some(fix) = &e.fix {
        error["fix"] = json!(fix);
    }
    let fix = e
        .fix
        .clone()
        .unwrap_or_else(|| format!("fix edit {index} of the spec and run fin apply again"));
    CoreError::new(
        "APPLY_INVALID",
        format!("edit {index} is invalid: {}", e.message),
    )
    .with_details(json!({ "index": index, "error": error }))
    .with_fix(fix)
}

/// `CONFLICT {reason: headMoved, expected, head, txId, branch}` (exit 4), as the store answers
/// a commit whose `expectRev` is not the head: here for a dry run, against the snapshot's head.
pub(super) fn head_moved(tx: &Tx, expected: u64, head: u64) -> CoreError {
    CoreError::new(
        "CONFLICT",
        format!("the branch head is rev {head}, not the expected rev {expected}"),
    )
    .with_details(json!({
        "reason": "headMoved",
        "expected": expected,
        "head": head,
        "txId": tx.tx_id,
        "branch": tx.branch,
    }))
    .with_fix(format!(
        "read the branch at rev {head} (fin log), check the edits still hold, and send them with expect rev {head}; or leave expect out to rebase them"
    ))
}

/// The spec's schema, for `fin schema apply` (the registry row).
pub fn spec_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "apply",
        "description": "fin apply's spec: edits planned into one transaction (each edit's args as fin schema <cmd>)",
        "type": "object",
        "additionalProperties": false,
        "required": ["version", "edits"],
        "properties": {
            "version": { "const": apply_spec::VERSION },
            "expect": {
                "type": "object",
                "additionalProperties": false,
                "required": ["rev"],
                "properties": { "rev": { "type": "integer", "minimum": 0 } },
            },
            "edits": {
                "type": "array",
                "minItems": 1,
                "maxItems": apply_spec::MAX_EDITS,
                "items": crate::registry::batch_line(),
            },
        },
    })
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
