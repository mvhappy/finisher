//! `fin note <text>|-` (plan 7G Task 7, Decision 17; spec 7 §11.2): keep a short note of the
//! session's own, at most 16 KiB (`-` reads it from stdin). The server appends a `note` node to
//! the session's run and writes `workspace/<session>/notes/<seq>.md` (the server writes it, so a
//! `plan` session can note); the answer is `{node, file}`. Notes show in `fin context` and in the
//! session's `agent.watch`.
//!
//! A session only: a person is `SCOPE_DENIED {reason: noSession}`. It changes something, but no
//! project write (`mutates`, not `write`): `--idem-key` and `--dry-run` are refused by the flag
//! guard (a note is not keyed, and there is no plan to show). Offline it is `SERVER_UNAVAILABLE`.

use std::io::Read;

use clap::Args;
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::output::{unavailable, usage};

/// The longest note the server takes, in bytes (`NOTE_MAX_BYTES` in `@finisher/contracts`).
/// `fin` reads at most one byte more from stdin, so the server's refusal names the size.
pub const NOTE_MAX_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteArgs {
    /// The note (at most 16 KiB), or `-` to read it from stdin.
    #[arg(value_name = "text")]
    pub text: String,
}

/// `fin note`.
pub fn run(backend: &dyn Backend, a: &NoteArgs) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "agent.note" }))
                .with_fix("notes are the server's: start finisherd and run fin note again"),
        );
    }
    let text = if a.text == "-" {
        stdin()?
    } else {
        a.text.clone()
    };
    backend.project_call("agent.note", json!({ "text": text }))
}

/// Stdin as the note, at most [`NOTE_MAX_BYTES`] + 1 bytes (one over is the server's refusal).
fn stdin() -> Result<String, CoreError> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(NOTE_MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            usage(
                format!("cannot read the note from stdin: {e}"),
                json!({ "command": "note" }),
                "pipe the text to fin note -, or pass it as the argument",
            )
        })?;
    // Past the cap the server refuses the size (`INVALID_REQUEST {field: text}`); the cut may
    // split a character, which is no reason to answer USAGE instead.
    if bytes.len() > NOTE_MAX_BYTES {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    String::from_utf8(bytes).map_err(|_| {
        usage(
            "the note on stdin is not UTF-8 text",
            json!({ "command": "note" }),
            "pipe UTF-8 text to fin note -",
        )
    })
}
