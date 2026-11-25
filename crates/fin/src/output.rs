//! The output contract: exactly one JSON document on stdout, stable exit codes, nothing on
//! stderr on success. Errors are `{ "error": { code, message, details, fix?, class? } }` (spec §19).

use std::io::Write;

use fin_core::CoreError;
use fin_errors::Class;
use serde_json::{Value, json};

use crate::registry_output::Output;

pub const OK: i32 = 0;
pub const USAGE: i32 = Class::Usage.exit();
pub const VALIDATION: i32 = Class::Validation.exit();

/// The one place error codes become exit codes: the code's class in the error catalogue
/// (`fin-errors`, arch D51). A code it does not list takes `class`, the class the server stamped
/// on the wire (#323 Task 3b); an unknown class name, or none, is internal.
pub fn exit_code(code: &str, class: Option<&str>) -> i32 {
    match fin_errors::find(code) {
        Some(row) => row.class.exit(),
        None => class
            .and_then(|c| c.parse::<Class>().ok())
            .unwrap_or(Class::Internal)
            .exit(),
    }
}

/// The class the server stamped on an error nested in an answer (a job's `error`, a preflight's
/// refusal; #323 Task 3b), for a command that exits by that error: `exit_code` uses it only for
/// a code `fin` does not know.
pub fn wire_class(error: &Value) -> Option<String> {
    error.get("class").and_then(Value::as_str).map(str::to_string)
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

/// Whether the document was written out. A closed stdout (e.g. `| head`) is not worth a
/// second error; the exit code still tells.
fn print(doc: &Value) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{doc}").and_then(|()| out.flush()).is_ok()
}

static STREAMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From here the command's answer is JSONL lines ([`stream_line`], none at all when empty):
/// [`ok`] prints no document of its own.
pub fn streaming() {
    STREAMED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Prints one JSONL line of a streamed answer (`fin diagnostics export`). In tests a line that
/// does not match the command's declared output is not printed, nor any after it, and the run
/// ends with the mismatch ([`ok`]).
pub fn stream_line(line: &Value) {
    let mut failed = lock(&FAILED);
    if failed.is_some() {
        return;
    }
    let n = LINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if let Some(e) = mismatch(line, true, &format!("line {n}")) {
        *failed = Some(e);
        return;
    }
    let _ = print(line);
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The running command's id and declared output, while the check is on (arch D54, #325).
static DECLARED: std::sync::Mutex<Option<(String, Output)>> = std::sync::Mutex::new(None);
/// A streamed line's mismatch: the run's answer.
static FAILED: std::sync::Mutex<Option<CoreError>> = std::sync::Mutex::new(None);
static LINES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The check switch: `FIN_TEST_CHECK_OUTPUT` under `test-hooks` (never in a release build).
fn checking() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::backend::test_hook("FIN_TEST_CHECK_OUTPUT").is_some())
}

/// Before dispatch: the command `name` (a registry name) is running, so its answer is checked
/// against its declared output while the check is on. Under the check a command with no
/// registry row is `INTERNAL`: its answer would otherwise go unchecked.
pub fn begin(name: Option<&str>) -> Result<(), CoreError> {
    if let Some((id, declared)) = declaration(name, checking())? {
        begin_with(id, declared);
    }
    Ok(())
}

/// The id and declared output [`begin`] records for `name`, if any.
fn declaration(
    name: Option<&str>,
    checking: bool,
) -> Result<Option<(&'static str, Output)>, CoreError> {
    let Some(name) = name else { return Ok(None) };
    match crate::registry::find(name) {
        Some(c) => Ok(Some((c.id(), c.output))),
        None if checking => Err(internal(
            "the running command has no registry row, so its output cannot be checked",
            json!({ "command": name }),
        )
        .with_fix("give the command a registry row with its declared output (arch D54)")),
        None => Ok(None),
    }
}

/// [`begin`] with an explicit declaration (the check's own fixtures).
pub fn begin_with(id: &str, declared: Output) {
    if checking() {
        *lock(&DECLARED) = Some((id.to_string(), declared));
    }
}

/// `INTERNAL {command, at, reason}` when `v` (a line or the document) is not what the running
/// command declares.
fn mismatch(v: &Value, line: bool, at: &str) -> Option<CoreError> {
    let declared = lock(&DECLARED);
    let (id, output) = declared.as_ref()?;
    let reason = match (output, line) {
        (Output::Document(s), false) | (Output::Lines(s), true) => (s.check)(v).err()?,
        (Output::Document(_), true) => "declared one document, streamed a line".to_string(),
        (Output::Lines(_), false) => "declared JSONL lines, answered a document".to_string(),
        (Output::Untyped | Output::Dynamic, _) => return None,
    };
    Some(
        internal(
            "the answer does not match the command's declared output",
            json!({ "command": id, "at": at, "reason": reason }),
        )
        .with_fix("make the answer and its declared type agree (`fin schema <cmd> --output`)"),
    )
}

static DEPRECATED: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

/// The command ran through a live alias (arch D54): its success document carries `notice` as
/// `deprecated`. Set before dispatch; a streamed answer carries none (no line changes shape).
pub fn deprecated(notice: Value) {
    *DEPRECATED.lock().unwrap_or_else(|e| e.into_inner()) = Some(notice);
}

/// Prints a success document and returns exit code 0.
/// In tests a document that does not match the command's declared output is `INTERNAL`
/// instead (exit 6), as is a streamed answer one of whose lines did not.
pub fn ok(doc: &Value) -> i32 {
    if let Some(e) = lock(&FAILED).take() {
        return error(&e);
    }
    if STREAMED.load(std::sync::atomic::Ordering::Relaxed) {
        return OK;
    }
    let notice = lock(&DEPRECATED).clone();
    let doc = match (notice, doc) {
        (Some(n), Value::Object(map)) => {
            let mut map = map.clone();
            map.insert("deprecated".into(), n);
            Value::Object(map)
        }
        _ => doc.clone(),
    };
    if let Some(e) = mismatch(&doc, false, "document") {
        return error(&e);
    }
    // A read is acknowledged only once its answer was written out (arch D41).
    if print(&doc) {
        crate::seen::delivered();
    }
    OK
}

/// Prints the error document and returns its exit code.
pub fn error(e: &CoreError) -> i32 {
    let _ = print(&json!({ "error": e }));
    exit_code(&e.code, e.class.as_deref())
}

#[cfg(test)]
#[path = "output_tests.rs"]
mod tests;
