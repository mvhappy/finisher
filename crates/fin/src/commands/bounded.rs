//! fin's own bound on a call the server holds longer than an agent's tool may run (D4,
//! readiness audit CLI-2): `fin listen` and `fin media proxy|thumbs|pcm|wave` wait at most the
//! budget table's `finWaitDefaultMs` (90 s; the server may wait 10 minutes for other clients).
//!
//! The job is learned first, so a wait that runs out names it and never starts another (Batch Q
//! review: `media.listen` keeps no finished result and dedupes active jobs only, so re-running
//! `fin listen` measured again, and could run out again):
//!
//! 1. One `wait: false` call (read with the whole wait: the server may first wait for its
//!    capability answer) answers a cache hit (`state: ready`) at once, or the job it started.
//! 2. That job is followed for what is left of the wait: `media.listen`'s with `jobs.wait`
//!    (its result is the answer, [`Follow::Result`]); the cached kinds' with the waiting call
//!    itself ([`Follow::Ask`]: the server joins the same active job, and a job done meanwhile
//!    answers from the cache), which is also how a server's own background job (no `job` in
//!    the answer) is joined.
//! 3. Past the wait the command ends `WAIT_TIMEOUT {jobs, timeoutMs}` (exit 5) and the job runs
//!    on. Its fix reads that job's result: `fin wait <job>` (it answers the job with its
//!    result), then for a cached kind the command with `--no-wait`, which answers from the cache.

use std::time::{Duration, Instant};

use fin_core::CoreError;
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::budget;
use crate::client::Client;
use crate::endpoint;

/// How a learned job's answer is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// The job's own result is the answer (`media.listen`): `jobs.wait`, then its `result`.
    Result,
    /// The waiting call answers (`media.proxy|thumbs|pcm|waveform`): sent again with `wait`.
    Ask,
}

/// `tag` with `req` (its `projectId` set here), followed for at most fin's wait.
pub fn call(
    backend: &dyn Backend,
    tag: &str,
    mut req: Value,
    follow: Follow,
) -> Result<Value, CoreError> {
    req["projectId"] = json!(backend.project_id()?);
    let wait = budget::wait_default();
    let start = Instant::now();
    let left = || wait.saturating_sub(start.elapsed());
    let ms = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
    let rerun = rerun();
    let mut learn = req.clone();
    learn["wait"] = json!(false);
    // A long call with its own timeout: outside the overall deadline, as `fin wait`.
    let first = match long(tag, learn, wait) {
        Err(e) if e.code == "SERVER_TIMEOUT" => return Err(unlearned(ms, &rerun)),
        other => other?,
    };
    if first["state"] == "ready" {
        return Ok(first);
    }
    let id = job_id(&first);
    match (follow, &id) {
        (Follow::Result, Some(id)) => follow_job(id, left(), ms, &rerun),
        (Follow::Result, None) => Ok(first),
        (Follow::Ask, _) => match long(tag, req, left()) {
            Err(e) if e.code == "SERVER_TIMEOUT" => {
                Err(waited_out(id.as_deref(), ms, &rerun, follow))
            }
            Err(e) if e.code == "WAIT_TIMEOUT" => {
                Err(waited_out(id.as_deref(), ms, &rerun, follow))
            }
            other => other,
        },
    }
}

/// `tag` with `req` (its `projectId` set here) on its own connection, asking the server to wait
/// for its answer at most fin's wait (`wait: true`, `timeoutMs`): a call whose server-side wait
/// needs no access to the job it waits for (`asset.hash`, arch D40 review B2). Past the wait
/// the server answers `WAIT_TIMEOUT {jobs, timeoutMs}` and the job runs on.
pub fn waiting(backend: &dyn Backend, tag: &str, mut req: Value) -> Result<Value, CoreError> {
    req["projectId"] = json!(backend.project_id()?);
    let wait = budget::wait_default();
    req["wait"] = json!(true);
    req["timeoutMs"] = json!(u64::try_from(wait.as_millis()).unwrap_or(u64::MAX).max(1));
    long(tag, req, wait + budget::slack())
}

/// One call on its own connection, read for at most `timeout` (a spent wait asks nothing).
pub(crate) fn long(tag: &str, payload: Value, timeout: Duration) -> Result<Value, CoreError> {
    if timeout.is_zero() {
        return Err(CoreError::new("SERVER_TIMEOUT", "fin's wait is spent"));
    }
    Client::connect(&endpoint::resolve()?, timeout)?
        .without_deadline()
        .call(tag, payload)
}

/// The job a `wait: false` answer names: `{job: {id}}` (`media.listen`) or `{job: <id>}`.
pub(crate) fn job_id(answer: &Value) -> Option<String> {
    answer["job"]["id"]
        .as_str()
        .or_else(|| answer["job"].as_str())
        .map(str::to_string)
}

/// `jobs.wait` on `id` for `left`, then its result (or its error, as the server's waiting call
/// would answer it).
fn follow_job(id: &str, left: Duration, ms: u64, rerun: &str) -> Result<Value, CoreError> {
    let timed_out = || waited_out(Some(id), ms, rerun, Follow::Result);
    if left.is_zero() {
        return Err(timed_out());
    }
    let mut client =
        Client::connect(&endpoint::resolve()?, left + budget::slack())?.without_deadline();
    let left_ms = u64::try_from(left.as_millis()).unwrap_or(u64::MAX).max(1);
    let answer = match client.call("jobs.wait", json!({ "ids": [id], "timeoutMs": left_ms })) {
        Err(e) if e.code == "WAIT_TIMEOUT" || e.code == "SERVER_TIMEOUT" => {
            return Err(timed_out());
        }
        other => other?,
    };
    let view = &answer["jobs"][0];
    if view["state"] == "succeeded" {
        return Ok(view["result"].clone());
    }
    Err(job_error(view, id))
}

/// The error of a job that did not succeed: its own (its code, or for a code `fin` does not know
/// the class the server stamped on it, gives the exit code), else `JOB_FAILED`.
fn job_error(view: &Value, id: &str) -> CoreError {
    let e = &view["error"];
    match e["code"].as_str() {
        Some(code) => {
            let mut err = CoreError::new(
                "JOB_FAILED",
                e["message"].as_str().unwrap_or("the job failed"),
            );
            err.code = code.to_string();
            err.details = e["details"].clone();
            if let Some(fix) = e["fix"].as_str() {
                err.fix = Some(fix.to_string());
            }
            err.class = crate::output::wire_class(e);
            err
        }
        None => CoreError::new("JOB_FAILED", format!("the job ended {}", view["state"]))
            .with_details(json!({ "job": id, "state": view["state"] })),
    }
}

/// This run's own command line after `fin`, quoted: the re-run.
pub(crate) fn rerun() -> String {
    let words: Vec<String> = std::env::args()
        .skip(1)
        .map(|w| crate::follow::quote(&w))
        .collect();
    words.join(" ")
}

/// `rerun` asking without waiting (`--no-wait` added unless it is there).
fn no_wait(rerun: &str) -> String {
    if rerun.split(' ').any(|w| w == "--no-wait") {
        rerun.to_string()
    } else {
        format!("{rerun} --no-wait")
    }
}

/// The `WAIT_TIMEOUT` when the server did not even say which job it started.
pub(crate) fn unlearned(ms: u64, rerun: &str) -> CoreError {
    CoreError::new(
        "WAIT_TIMEOUT",
        format!("the server did not answer within {} s", ms / 1000),
    )
    .with_details(json!({ "jobs": [], "timeoutMs": ms }))
    .with_fix(format!(
        "run fin {} to learn the job without waiting, then fin wait <job>",
        no_wait(rerun)
    ))
}

/// The `WAIT_TIMEOUT` for job `id` (none: the server's own job), still running past fin's wait:
/// the fix reads that job's result, never a re-run that would start another.
pub fn waited_out(id: Option<&str>, ms: u64, rerun: &str, follow: Follow) -> CoreError {
    let jobs: Vec<&str> = id.into_iter().collect();
    let fix = match (id, follow) {
        (Some(id), Follow::Result) => format!(
            "the job keeps running: fin wait {id} waits for it and answers its result (fin job show {id} reads it later); running the command again would start another job"
        ),
        (Some(id), Follow::Ask) => format!(
            "the job keeps running: fin wait {id}, then fin {} answers from the cache",
            no_wait(rerun)
        ),
        (None, _) => format!(
            "the server's own job keeps running: fin {} answers ready once it is done",
            no_wait(rerun)
        ),
    };
    CoreError::new(
        "WAIT_TIMEOUT",
        format!(
            "the job did not finish within {} s; it keeps running",
            ms / 1000
        ),
    )
    .with_details(json!({ "jobs": jobs, "timeoutMs": ms }))
    .with_fix(fix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waited_out_job_names_its_id_and_how_to_read_its_result() {
        let e = waited_out(Some("01j"), 90_000, "media proxy a1", Follow::Ask);
        assert_eq!(e.code, "WAIT_TIMEOUT");
        assert_eq!(e.details, json!({ "jobs": ["01j"], "timeoutMs": 90_000 }));
        let fix = e.fix.unwrap();
        assert!(
            fix.contains("fin wait 01j") && fix.contains("fin media proxy a1 --no-wait"),
            "{fix}"
        );
        // A listen: its result is the job's, read by fin wait; no re-run of the measurement.
        let fix = waited_out(Some("01l"), 90_000, "listen --json", Follow::Result)
            .fix
            .unwrap();
        assert!(
            fix.contains("fin wait 01l") && !fix.contains("fin listen"),
            "{fix}"
        );
        // The server's own job (a join): no id to give, the no-wait ask answers it later.
        let e = waited_out(None, 90_000, "media wave a1 --no-wait", Follow::Ask);
        assert_eq!(e.details["jobs"], json!([]));
        assert!(
            e.fix
                .unwrap()
                .contains("fin media wave a1 --no-wait answers")
        );
        assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 5);
    }

    #[test]
    fn a_failed_job_exits_by_its_own_error_and_a_code_fin_does_not_know_by_its_class() {
        let view = |error: Value| json!({ "id": "01j", "state": "failed", "error": error });
        let exit = |e: &CoreError| crate::output::exit_code(&e.code, e.class.as_deref());
        // #323 Task 3b: the class the server stamped is kept; fin's own row wins for a code it knows.
        let newer = job_error(
            &view(
                json!({ "code": "A_NEWER_CODE", "message": "m", "details": {}, "class": "unavailable" }),
            ),
            "01j",
        );
        assert_eq!(
            (newer.code.as_str(), newer.class.as_deref(), exit(&newer)),
            ("A_NEWER_CODE", Some("unavailable"), 5)
        );
        let known = job_error(
            &view(
                json!({ "code": "WORKER_CRASHED", "message": "m", "details": {}, "class": "unavailable" }),
            ),
            "01j",
        );
        assert_eq!(exit(&known), 4);
        let bare = job_error(
            &view(json!({ "code": "A_NEWER_CODE", "message": "m", "details": {} })),
            "01j",
        );
        assert_eq!((bare.class.as_deref(), exit(&bare)), (None, 6));
        let none = job_error(&json!({ "id": "01j", "state": "cancelled" }), "01j");
        assert_eq!(none.code, "JOB_FAILED");
    }
}
