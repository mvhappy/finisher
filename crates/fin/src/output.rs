//! The output contract: exactly one JSON document on stdout, stable exit codes, nothing on
//! stderr on success. Errors are `{ "error": { code, message, details, fix? } }` (spec §19).

use std::io::Write;

use fin_core::CoreError;
use serde_json::{Value, json};

pub const OK: i32 = 0;
pub const USAGE: i32 = 2;
pub const VALIDATION: i32 = 3;
pub const CONFLICT: i32 = 4;
pub const UNAVAILABLE: i32 = 5;
pub const INTERNAL: i32 = 6;
/// "This needs a different principal, usually a person" (spec §3.5): an agent must not retry.
pub const DENIED: i32 = 7;
/// "A person has been asked; wait, then repeat" (sub-project 7 §7.3, §15): never a denial.
pub const PENDING: i32 = 8;

// The code tables, one per exit (split out when 6B-1 merged integration, to keep this file
// under the size limit; `exit_code` below reads them).
#[path = "output_codes.rs"]
mod codes;
#[path = "output_codes_agent.rs"]
mod codes_agent;
#[path = "output_codes_analysis.rs"]
mod codes_analysis;
#[path = "output_codes_media.rs"]
mod codes_media;
pub use codes::DENIED_CODES;
use codes::*;
use codes_agent::*;
use codes_analysis::*;
use codes_media::*;

/// The one place error codes become exit codes.
pub fn exit_code(code: &str) -> i32 {
    match code {
        c if DENIED_CODES.contains(&c) || AGENT_DENIED_CODES.contains(&c) => DENIED,
        c if PENDING_CODES.contains(&c) => PENDING,
        c if USAGE_CODES.contains(&c) || AGENT_USAGE_CODES.contains(&c) => USAGE,
        c if CONFLICT_CODES.contains(&c)
            || AGENT_CONFLICT_CODES.contains(&c)
            || JOB_RESULT_CODES.contains(&c)
            || ANALYSIS_CONFLICT_CODES.contains(&c) =>
        {
            CONFLICT
        }
        c if UNAVAILABLE_CODES.contains(&c)
            || AGENT_UNAVAILABLE_CODES.contains(&c)
            || MEDIA_UNAVAILABLE_CODES.contains(&c)
            || ANALYSIS_UNAVAILABLE_CODES.contains(&c) =>
        {
            UNAVAILABLE
        }
        c if VALIDATION_CODES.contains(&c)
            || AGENT_VALIDATION_CODES.contains(&c)
            || MEDIA_VALIDATION_CODES.contains(&c) =>
        {
            VALIDATION
        }
        _ => INTERNAL,
    }
}

pub fn usage(message: impl Into<String>, details: Value, fix: impl Into<String>) -> CoreError {
    CoreError::new("USAGE", message)
        .with_details(details)
        .with_fix(fix)
}

pub fn internal(message: impl Into<String>, details: Value) -> CoreError {
    CoreError::new("INTERNAL", message).with_details(details)
}

pub fn unavailable(details: Value) -> CoreError {
    CoreError::new("SERVER_UNAVAILABLE", "the Finisher server is not reachable")
        .with_details(details)
        .with_fix("start finisherd")
}

fn print(doc: &Value) {
    let mut out = std::io::stdout().lock();
    // A closed stdout (e.g. `| head`) is not worth a second error; the exit code still tells.
    let _ = writeln!(out, "{doc}");
    let _ = out.flush();
}

static STREAMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From here the command's answer is JSONL lines ([`stream_line`], none at all when empty):
/// [`ok`] prints no document of its own.
pub fn streaming() {
    STREAMED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Prints one JSONL line of a streamed answer (`fin diagnostics export`).
pub fn stream_line(line: &Value) {
    print(line);
}

static DEPRECATED: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

/// The command ran through a live alias (arch D54): its success document carries `notice` as
/// `deprecated`. Set before dispatch; a streamed answer carries none (no line changes shape).
pub fn deprecated(notice: Value) {
    *DEPRECATED.lock().unwrap_or_else(|e| e.into_inner()) = Some(notice);
}

/// Prints a success document and returns exit code 0.
pub fn ok(doc: &Value) -> i32 {
    if !STREAMED.load(std::sync::atomic::Ordering::Relaxed) {
        let notice = DEPRECATED.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match (notice, doc) {
            (Some(n), Value::Object(map)) => {
                let mut map = map.clone();
                map.insert("deprecated".into(), n);
                print(&Value::Object(map));
            }
            _ => print(doc),
        }
    }
    OK
}

/// Prints the error document and returns its exit code.
pub fn error(e: &CoreError) -> i32 {
    print(&json!({ "error": e }));
    exit_code(&e.code)
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
