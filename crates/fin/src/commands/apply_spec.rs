//! The `fin apply` spec, version 1 (plan 7G Decision 5): `{version: 1, edits: [{cmd, args}],
//! expect?: {rev}}`, at most [`MAX_SPEC_BYTES`] and [`MAX_EDITS`] edits. The document is read
//! and checked here (its size before it is parsed, its edit count before any edit is), each
//! edit's envelope too; what an edit means is `lines.rs`'s, as for a `batch` line.
//!
//! The one edit kind is a line (`{cmd, args}`, any composable command). Paper edits (`{cmd:
//! "paper", clip, quotes | words, mode, noFillers?}`, Decision 8) are Task 5's: until then
//! `paper` names no command, and the edit is refused like any unknown one.

use std::io::Read;
use std::path::Path;

use fin_core::CoreError;
use serde_json::{Map, Value, json};

use crate::output::usage;

/// The largest spec `fin apply` reads, in bytes.
pub const MAX_SPEC_BYTES: usize = 16 * 1024 * 1024;
/// The most edits one spec holds.
pub const MAX_EDITS: usize = 4096;
/// The spec version this `fin` reads.
pub const VERSION: u64 = 1;

/// A spec, read and checked: its edits in order and the head they were written against.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub edits: Vec<Edit>,
    /// `expect.rev`: the branch head the edits were written against.
    pub expect_rev: Option<u64>,
}

/// One edit of a spec.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// `{cmd, args}`: a composable command, parsed as its command line is (`lines.rs`).
    Line { cmd: String, args: Value },
    // Task 5 (8C's `compose::paper_edit`): `Paper { clip, quotes | words, mode, no_fillers }`.
}

/// The spec's text: from stdin for `-`, else from the file `source` names (relative to the
/// working directory; an agent session's path was confined when the command line was parsed).
/// Over [`MAX_SPEC_BYTES`] is `FILE_TOO_LARGE {path, size, limit}`, before anything is parsed.
pub fn read(source: &str) -> Result<String, CoreError> {
    let (bytes, path) = if source == "-" {
        (bounded(std::io::stdin().lock(), "-")?, "-".to_string())
    } else {
        let path = crate::paths::resolve(&crate::paths::expand_home(Path::new(source)));
        let shown = path.display().to_string();
        let file = std::fs::File::open(&path).map_err(|e| unreadable(&shown, &e))?;
        let size = file.metadata().map_err(|e| unreadable(&shown, &e))?.len();
        if size > MAX_SPEC_BYTES as u64 {
            return Err(too_large(&shown, size));
        }
        (bounded(file, &shown)?, shown)
    };
    String::from_utf8(bytes).map_err(|_| {
        usage(
            format!("the spec {path} is not UTF-8 text"),
            json!({ "field": "spec", "path": path }),
            "write the spec as UTF-8 JSON",
        )
    })
}

/// At most [`MAX_SPEC_BYTES`] + 1 bytes of `r`: one over is the refusal.
fn bounded(r: impl Read, path: &str) -> Result<Vec<u8>, CoreError> {
    let mut bytes = Vec::new();
    r.take(MAX_SPEC_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| unreadable(path, &e))?;
    if bytes.len() > MAX_SPEC_BYTES {
        return Err(too_large(path, bytes.len() as u64));
    }
    Ok(bytes)
}

fn unreadable(path: &str, e: &std::io::Error) -> CoreError {
    usage(
        format!("cannot read the spec {path}: {e}"),
        json!({ "field": "spec", "path": path }),
        "name a readable spec file, or pipe it to fin apply -",
    )
}

/// `size`: the file's, or for stdin the bytes read (one over the limit: at least that).
fn too_large(path: &str, size: u64) -> CoreError {
    CoreError::new(
        "FILE_TOO_LARGE",
        format!("the spec {path} is over {MAX_SPEC_BYTES} bytes"),
    )
    .with_details(json!({ "path": path, "size": size, "limit": MAX_SPEC_BYTES }))
    .with_fix("split the edits into several specs, each its own fin apply")
}

fn shape(message: String, details: Value) -> CoreError {
    usage(
        message,
        details,
        "send {\"version\": 1, \"edits\": [{\"cmd\", \"args\"}], \"expect\"?: {\"rev\"}} (fin schema apply)",
    )
}

/// The spec in `text`: the document's shape, its version and its edit count are checked
/// before any edit's envelope (`USAGE {field}`); an edit's envelope that is wrong is
/// `Err((index, error))`, for `APPLY_INVALID`.
pub fn parse(text: &str) -> Result<Result<Spec, (usize, CoreError)>, CoreError> {
    let doc: Value = serde_json::from_str(text).map_err(|e| {
        shape(
            format!("the spec is not JSON: {e}"),
            json!({ "field": "spec" }),
        )
    })?;
    let Some(map) = doc.as_object() else {
        return Err(shape(
            "the spec is not a JSON object".into(),
            json!({ "field": "spec" }),
        ));
    };
    if let Some(field) = map
        .keys()
        .find(|k| !matches!(k.as_str(), "version" | "edits" | "expect"))
    {
        return Err(shape(
            format!("the spec has an unknown field {field:?}"),
            json!({ "field": field, "allowed": ["version", "edits", "expect"] }),
        ));
    }
    match map.get("version") {
        Some(v) if v.as_u64() == Some(VERSION) => {}
        v => {
            return Err(shape(
                match v {
                    None => "the spec has no \"version\"".into(),
                    Some(v) => format!("spec version {v} is not one this fin reads"),
                },
                json!({ "field": "version", "supported": [VERSION] }),
            ));
        }
    }
    let expect_rev = expect(map.get("expect"))?;
    let Some(edits) = map.get("edits").and_then(Value::as_array) else {
        return Err(shape(
            "the spec has no \"edits\" list".into(),
            json!({ "field": "edits" }),
        ));
    };
    if edits.is_empty() || edits.len() > MAX_EDITS {
        return Err(shape(
            format!(
                "the spec holds {} edits: 1 to {MAX_EDITS} are taken",
                edits.len()
            ),
            json!({ "field": "edits", "count": edits.len(), "max": MAX_EDITS }),
        ));
    }
    let mut out = Vec::with_capacity(edits.len());
    for (index, edit) in edits.iter().enumerate() {
        match envelope(edit) {
            Ok(e) => out.push(e),
            Err(e) => return Ok(Err((index, e))),
        }
    }
    Ok(Ok(Spec {
        edits: out,
        expect_rev,
    }))
}

/// `expect`: absent, or `{rev}` with a revision number.
fn expect(v: Option<&Value>) -> Result<Option<u64>, CoreError> {
    let Some(v) = v else {
        return Ok(None);
    };
    let rev = v
        .as_object()
        .filter(|m| m.len() == 1)
        .and_then(|m| m.get("rev"));
    match rev.and_then(Value::as_u64) {
        Some(rev) => Ok(Some(rev)),
        None => Err(shape(
            format!("\"expect\" is not {{\"rev\": <head rev>}}: {v}"),
            json!({ "field": "expect" }),
        )),
    }
}

/// One edit's envelope: an object with a `cmd` and, for a line, an object `args` and nothing
/// else.
fn envelope(edit: &Value) -> Result<Edit, CoreError> {
    let fix = "send each edit as {\"cmd\": \"clip.trim\", \"args\": {…}} (fin schema apply)";
    let Some(map) = edit.as_object() else {
        return Err(usage("the edit is not a JSON object", json!({}), fix));
    };
    let Some(cmd) = map.get("cmd").and_then(Value::as_str) else {
        return Err(usage(
            "the edit has no \"cmd\"",
            json!({ "field": "cmd" }),
            fix,
        ));
    };
    // Task 5 matches `"paper"` here, before the line's envelope.
    line(cmd, map, fix)
}

fn line(cmd: &str, map: &Map<String, Value>, fix: &str) -> Result<Edit, CoreError> {
    if let Some(field) = map.keys().find(|k| !matches!(k.as_str(), "cmd" | "args")) {
        return Err(usage(
            format!("the edit has an unknown field {field:?}"),
            json!({ "field": field, "cmd": cmd, "allowed": ["cmd", "args"] }),
            fix,
        ));
    }
    let args = match map.get("args") {
        None => json!({}),
        Some(a) if a.is_object() => a.clone(),
        Some(_) => {
            return Err(usage(
                "the edit's \"args\" is not an object",
                json!({ "field": "args", "cmd": cmd }),
                format!("see `fin schema {cmd}`"),
            ));
        }
    };
    Ok(Edit::Line {
        cmd: cmd.to_string(),
        args,
    })
}

#[cfg(test)]
#[path = "apply_spec_tests.rs"]
mod tests;
