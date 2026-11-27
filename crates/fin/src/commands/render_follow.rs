//! Following a `media.render` job (plan 6E Decision 21): `jobs.watch {ids: [job]}` on its own
//! connection, outside fin's overall deadline, until the job ends (its result, the export
//! report, or its error is the command's answer) or for at most the budget table's fin wait
//! (90 s, D4, readiness audit CLI-2): then `WAIT_TIMEOUT {jobs, timeoutMs}`, the export runs on
//! (never cancelled) and `fin wait <job>` follows it further.
//!
//! - Progress goes to stderr, one JSON line each: `{"render": {job, state}}` once submitted (with
//!   `picked` when the server chose the template), then `{"render": {job, phase, done, total,
//!   unit, etaS?}}` at most once a second or when the phase changes, and each new state.
//! - `WATCH_LAGGING` (the watcher fell behind): read the job with `jobs.get`, then watch again.
//!   A stream that ends without the job ending is read and watched again the same way.
//! - A principal without `jobs.read` (`SCOPE_DENIED` on the first watch) cannot follow:
//!   [`Followed::CannotRead`], and the command answers the job id with a notice.
//! - Ctrl-C ([`crate::interrupt`]): the stream stops between frames, the job is cancelled
//!   through `jobs.cancel` and the command fails `JOB_CANCELLED` with exit 130 (`main`). A second
//!   Ctrl-C exits 130 at once from the handler. Every way the follow ends checks for a pending
//!   Ctrl-C first: a follow that fails (a closed connection, a refused read) after one still
//!   sends `jobs.cancel` on a fresh connection, best effort; a cancel that fails is said on
//!   stderr (`{"render": {job, cancel: "failed", error}}`) and the command fails with its error
//!   (fix: `fin job cancel <job>`). A job that had already ended when the Ctrl-C came is not
//!   cancelled: its answer (the report, or its error) is the command's, with a note on stderr
//!   (`{"render": {job, interrupted: true, note}}`), and the exit is 130.

use std::time::{Duration, Instant};

use fin_core::CoreError;
use serde_json::{Value, json};

use crate::client::{self, Client, Flow, StreamEnd};
use crate::endpoint;
use crate::interrupt;

/// How often a progress line is written at most (a phase change is written at once).
const PROGRESS_EVERY: Duration = Duration::from_secs(1);

/// How a followed job ended for the command.
#[derive(Debug)]
pub enum Followed {
    /// It succeeded: its result (`{report}`).
    Report(Value),
    /// This principal may not read jobs: the error that said so.
    CannotRead(CoreError),
}

const TERMINAL: &[&str] = &["succeeded", "failed", "cancelled", "interrupted"];

fn terminal(view: &Value) -> bool {
    view["state"]
        .as_str()
        .is_some_and(|s| TERMINAL.contains(&s))
}

fn eprint_line(v: &Value) {
    eprintln!("{}", json!({ "render": v }));
}

/// The progress lines of one follow: throttled, with an ETA from the phase's first progress.
struct Progress<'a> {
    job: &'a str,
    state: Option<String>,
    phase: Option<String>,
    since: Option<(Instant, f64)>,
    last: Option<Instant>,
}

impl Progress<'_> {
    fn state(&mut self, view: &Value) {
        let state = view["state"].as_str().unwrap_or("?").to_string();
        if self.state.as_deref() != Some(state.as_str()) {
            eprint_line(&json!({ "job": self.job, "state": state }));
            self.state = Some(state);
        }
    }

    fn progress(&mut self, p: &Value) {
        let phase = p["phase"].as_str().unwrap_or("render").to_string();
        let done = p["done"].as_f64().unwrap_or(0.0);
        let now = Instant::now();
        let changed = self.phase.as_deref() != Some(phase.as_str());
        if changed {
            self.phase = Some(phase.clone());
            self.since = Some((now, done));
        } else if self
            .last
            .is_some_and(|t| now.duration_since(t) < PROGRESS_EVERY)
        {
            return;
        }
        self.last = Some(now);
        let mut line =
            json!({ "job": self.job, "phase": phase, "done": p["done"], "unit": p["unit"] });
        if let Some(total) = p["total"].as_f64() {
            line["total"] = json!(total);
            if let Some((t0, d0)) = self.since {
                let secs = now.duration_since(t0).as_secs_f64();
                if done > d0 && secs > 0.0 {
                    line["etaS"] = json!(((total - done) * secs / (done - d0)).max(0.0).round());
                }
            }
        }
        eprint_line(&line);
    }
}

fn connect() -> Result<Client, CoreError> {
    Client::connect_unbounded(&endpoint::resolve()?, client::call_timeout())
        .map(Client::without_deadline)
}

/// The job's result, or its own error (its code, or for a code `fin` does not know the class the
/// server stamped on it, gives the exit code).
fn ended(view: &Value) -> Result<Followed, CoreError> {
    if view["state"] == "succeeded" {
        return Ok(Followed::Report(view["result"].clone()));
    }
    let id = view["id"].as_str().unwrap_or("?");
    let e = &view["error"];
    let mut details = e["details"].as_object().cloned().unwrap_or_default();
    // A code whose `job` names another job keeps it; every other code learns the export's job.
    details.entry("job").or_insert_with(|| json!(id));
    let code = e["code"].as_str().unwrap_or("JOB_FAILED");
    let message = e["message"].as_str().map_or_else(
        || format!("the export ended {}", view["state"]),
        str::to_string,
    );
    let fix = e["fix"].as_str().map_or_else(
        || format!("read the job with fin job show {id}, then run fin render again"),
        str::to_string,
    );
    Err(CoreError {
        code: code.to_string(),
        message,
        details: Value::Object(details),
        fix: Some(fix),
        class: crate::output::wire_class(e),
    })
}

/// Cancels `id` after Ctrl-C (a second Ctrl-C ends fin from the handler meanwhile), on a fresh
/// connection; a cancel that fails is said on stderr and is the command's error.
fn cancelled(id: &str) -> CoreError {
    match connect().and_then(|mut c| c.call("jobs.cancel", json!({ "job": id }))) {
        Ok(v) => CoreError::new("JOB_CANCELLED", "interrupted: the export was cancelled")
            .with_details(json!({ "job": id, "state": v["state"] }))
            .with_fix("run fin render again; fin render --no-wait leaves an export running"),
        Err(e) => {
            eprint_line(&json!({
                "job": id,
                "cancel": "failed",
                "error": { "code": e.code, "message": e.message },
            }));
            let mut details = e.details.as_object().cloned().unwrap_or_default();
            details.insert("job".into(), json!(id));
            CoreError {
                code: e.code,
                message: format!(
                    "interrupted, but the export could not be cancelled ({}): it may still be running",
                    e.message
                ),
                details: Value::Object(details),
                fix: Some(format!("cancel it with fin job cancel {id}")),
                class: e.class,
            }
        }
    }
}

/// How the watch loop ended.
enum Step {
    /// The job ended: its terminal view, with its result when it succeeded.
    Ended(Value),
    /// Ctrl-C while following.
    Interrupted,
    /// fin's wait ran out; the job runs on.
    TimedOut,
    /// This principal may not read jobs.
    CannotRead(CoreError),
}

/// Follows `id` (submitted as `job`) to its end.
pub fn follow(id: &str, job: &Value, picked: Option<&str>) -> Result<Followed, CoreError> {
    let mut first = json!({ "job": id, "state": job["state"] });
    if let Some(p) = picked {
        first["picked"] = json!(p);
    }
    interrupt::install(); // `run` installed it before submitting; once only.
    eprint_line(&first);
    let mut out = Progress {
        job: id,
        state: job["state"].as_str().map(str::to_string),
        phase: None,
        since: None,
        last: None,
    };
    let wait = crate::budget::wait_default();
    let step = watch(id, &mut out, Instant::now() + wait);
    if !interrupt::requested() {
        return match step? {
            Step::Ended(view) => ended(&view),
            Step::CannotRead(e) => Ok(Followed::CannotRead(e)),
            Step::Interrupted => Err(cancelled(id)),
            Step::TimedOut => Err(timed_out(id, wait)),
        };
    }
    match step {
        // Already over: nothing to cancel, but the Ctrl-C is not ignored (exit 130, `main`).
        Ok(Step::Ended(view)) => {
            eprint_line(&json!({
                "job": id,
                "interrupted": true,
                "note": format!("the export had already {} when interrupted; its answer follows", view["state"].as_str().unwrap_or("ended")),
            }));
            ended(&view)
        }
        // Interrupted, or the follow failed after the Ctrl-C: cancel the job.
        Ok(Step::Interrupted | Step::TimedOut | Step::CannotRead(_)) | Err(_) => Err(cancelled(id)),
    }
}

/// fin's wait ran out with the export still going: it runs on, and `fin wait` follows it.
pub fn timed_out(id: &str, wait: Duration) -> CoreError {
    let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
    CoreError::new(
        "WAIT_TIMEOUT",
        format!("the export did not finish within {} s; it keeps running", ms / 1000),
    )
    .with_details(json!({ "jobs": [id], "timeoutMs": ms }))
    .with_fix(format!(
        "wait for it with fin wait {id} (run it again until it ends), or read it with fin job show {id}"
    ))
}

/// Watches `id` until it ends, Ctrl-C or `until`; an error is the follow's own (a connection, a
/// read).
fn watch(id: &str, out: &mut Progress<'_>, until: Instant) -> Result<Step, CoreError> {
    let mut watched = false;
    loop {
        let mut done: Option<Value> = None;
        let end = connect()?.stream(
            "jobs.watch",
            json!({ "ids": [id] }),
            |ev| {
                let view = &ev["jobView"];
                // A member fin does not know is skipped (arch D39), not taken for a state.
                match ev["type"].as_str() {
                    Some("progress") if view.is_object() => out.progress(&view["progress"]),
                    Some("state" | "item") if view.is_object() => out.state(view),
                    _ => return Flow::Continue,
                }
                if terminal(view) {
                    done = Some(view.clone());
                    return Flow::Stop;
                }
                Flow::Continue
            },
            || !interrupt::requested() && Instant::now() < until,
        )?;
        let view = match end {
            StreamEnd::Stopped => done.take().unwrap_or(Value::Null),
            StreamEnd::Interrupted if !interrupt::requested() => return Ok(Step::TimedOut),
            StreamEnd::Interrupted => return Ok(Step::Interrupted),
            StreamEnd::Ended(Err(e)) if !watched && matches!(e.code.as_str(), "SCOPE_DENIED") => {
                return Ok(Step::CannotRead(e));
            }
            StreamEnd::Ended(Err(e)) if e.code != "WATCH_LAGGING" => return Err(e),
            // Lagging, or the stream ended with the job still going: read it, then watch again.
            StreamEnd::Ended(_) => connect()?.call("jobs.get", json!({ "job": id }))?,
        };
        watched = true;
        if terminal(&view) {
            // A view without its result (a state event may carry none): read the job.
            if view["state"] == "succeeded" && view.get("result").is_none_or(Value::is_null) {
                return Ok(Step::Ended(
                    connect()?.call("jobs.get", json!({ "job": id }))?,
                ));
            }
            return Ok(Step::Ended(view));
        }
        if interrupt::requested() {
            return Ok(Step::Interrupted);
        }
        if Instant::now() >= until {
            return Ok(Step::TimedOut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_export_exits_by_its_error_and_a_code_fin_does_not_know_by_its_class() {
        // #323 Task 3b: the job's error keeps the class the server stamped on it.
        let view = json!({ "id": "01j", "state": "failed", "error": { "code": "A_NEWER_CODE", "message": "m", "details": {}, "class": "unavailable" } });
        let Err(e) = ended(&view) else {
            panic!("a failed job is an error")
        };
        assert_eq!(
            (e.class.as_deref(), e.details["job"].as_str()),
            (Some("unavailable"), Some("01j"))
        );
        assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 5);
        let view = json!({ "id": "01j", "state": "failed", "error": { "code": "A_NEWER_CODE", "message": "m", "details": {} } });
        let Err(e) = ended(&view) else {
            panic!("a failed job is an error")
        };
        assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 6);
    }
}
