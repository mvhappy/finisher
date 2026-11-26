//! `fin apply <spec.json|->` (plan 7G Decisions 5–7): a declarative edit list as one
//! transaction. Every edit is parsed as its command line is (`lines.rs`) and planned into one
//! [`Builder`] before anything is sent; the first failure is `APPLY_INVALID {index, error}`
//! (exit 3; a denial such as `PATH_NOT_ALLOWED` keeps its code, with `index`) and nothing is
//! committed. The answer is the commit's delta plus `steps: [{index,
//! cmd, resolved}]`; edit `i` binds the ids it creates as `$clip<i>`, `$track<i>`, ….
//!
//! `expect.rev` is the branch head the spec was written against: the commit is sent with
//! `expectRev`, and the server refuses another head with `CONFLICT {reason: headMoved,
//! expected, head}` (exit 4) instead of rebasing; a head the snapshot shows moved is refused
//! the same way before any edit is planned (a `--dry-run` compares the snapshot's head with
//! `!=`), and so is an edit that fails locally, before anything is sent, against a snapshot
//! behind `expect.rev` (a server's rejection of a commit it took with `expectRev` is the edit's
//! `APPLY_INVALID`). It is part of the args hash, so a keyed retry with another `expect` is
//! `IDEM_KEY_REUSED`; a keyed retry of a commit that landed answers that commit.
//! `fin apply` and `fin batch` share the planner: they differ in input, `expect` and paper
//! edits (Task 5, `apply_paper.rs`: `{cmd: "paper", clip, quotes | words, mode, noFillers?}`,
//! `fin transcript cut|keep` by another spelling, planned into the same transaction).

use clap::Args;
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Builder, Globals, hashed_input, lines};
use crate::backend::{Backend, CommitOpts};
use crate::output::{USAGE, VALIDATION, exit_code};

#[path = "apply_paper.rs"]
pub mod apply_paper;
#[path = "apply_spec.rs"]
pub mod apply_spec;
use apply_spec::{Edit, Paper};

/// An edit parsed for planning: a line, or a paper edit (its envelope already checked).
enum Parsed<'s> {
    Line(Box<lines::Line>),
    Paper(&'s Paper),
}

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
    // Read once: a refusal only the caller's own records caused is planned again (arch D41).
    crate::seen::write::replanned(backend, || planned(backend, globals, &text))
}

/// The spec `text` planned from a fresh snapshot and sent as one transaction.
fn planned(backend: &dyn Backend, globals: &Globals, text: &str) -> Result<Value, CoreError> {
    let spec = apply_spec::parse(text)?.map_err(|(index, e)| at_edit(index, e))?;
    let project = globals.project.as_deref();
    let mut parsed = Vec::with_capacity(spec.edits.len());
    for (index, edit) in spec.edits.iter().enumerate() {
        let p = match edit {
            Edit::Line { cmd, args } => Parsed::Line(Box::new(
                lines::parse(index, cmd, args, project).map_err(|e| at_edit(index, e))?,
            )),
            Edit::Paper(p) => Parsed::Paper(p),
        };
        parsed.push((index, p));
    }
    let mut b = Builder::new(backend, globals)?;
    let branch = globals.branch.as_deref();
    let mut hashed: Vec<Value> = (parsed.iter())
        .map(|(_, p)| match p {
            Parsed::Line(l) => {
                let tl = l.timeline.as_deref().or(globals.timeline.as_deref());
                hashed_input(&l.step, tl, branch)
            }
            Parsed::Paper(p) => apply_paper::hashed(p, branch),
        })
        .collect();
    // The head the spec expects is part of what was asked for (Decision 6).
    if let Some(rev) = spec.expect_rev {
        hashed.push(json!({ "expect": { "rev": rev } }));
    }
    // A committed key is answered from its commit, before an edit is planned (Task 3 design).
    b.look_up(globals, &hashed)?;
    // A moved head is the answer before an edit it may have broken is planned (Decision 6).
    b.expect_head(globals, spec.expect_rev)?;
    // A snapshot behind `expect.rev`: an edit failing against it before anything is sent is
    // answered as the dry run answers, `headMoved` (#477); the builder maps a held failure.
    b.refuse_behind(globals, spec.expect_rev);
    let mut resolved = Vec::with_capacity(parsed.len());
    for (index, p) in &parsed {
        // An edit's failure names its edit (`line`); one without (the key's verdict) is not
        // an edit's.
        let r = match p {
            Parsed::Line(line) => lines::plan(&mut b, line, Some(*index))
                .map(|r| lines::result("index", *index, line, r)),
            Parsed::Paper(paper) => apply_paper::plan(&mut b, paper, *index)
                .map(|r| json!({ "index": index, "cmd": "paper", "resolved": r })),
        };
        resolved.push(r.map_err(|e| by_edit(b.moved_or(globals, e)))?);
    }
    let opts = CommitOpts {
        expect_rev: spec.expect_rev,
        ..CommitOpts::default()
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
    if matches!(exit_code(&e.code, e.class.as_deref()), USAGE | VALIDATION) {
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
                "items": { "oneOf": [crate::registry::batch_line(), paper_schema()] },
            },
        },
    })
}

/// A paper edit's schema (Decision 8): one of `quotes` and `words`.
fn paper_schema() -> Value {
    // Not blank: the envelope refuses an empty or all-space string.
    let text = json!({ "type": "string", "pattern": "\\S" });
    let strings = json!({ "type": "array", "minItems": 1, "items": text });
    json!({
        "title": "paper",
        "description": "words of one clip cut or kept by its transcript, as fin transcript cut|keep",
        "type": "object",
        "additionalProperties": false,
        "required": ["cmd", "clip", "mode"],
        "oneOf": [{ "required": ["quotes"] }, { "required": ["words"] }],
        "properties": {
            "cmd": { "const": "paper" },
            "clip": text,
            "quotes": strings,
            "words": { "type": "array", "minItems": 1, "items": { "type": "string", "pattern": "^w:[0-9]+(\\.\\.w:[0-9]+)?$" } },
            "mode": { "enum": ["cut", "keep"] },
            "noFillers": { "type": "boolean" },
        },
    })
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
