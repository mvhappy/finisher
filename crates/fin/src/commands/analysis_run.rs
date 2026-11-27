//! Starting an analysis (plan 8C Task 20b; Decisions 11, 23): `fin transcript show|cut|keep`
//! read a transcript through [`crate::transcripts::fetch`], and on a miss ask `analysis.run`
//! for one, then read the artifact its answer names by ref; `fin analysis run` sends
//! `analysis.run` or `analysis.runLibrary` and prints the answer.
//!
//! - **`--no-wait`**: one `wait: false` call; its answer is printed as sent (`state: making` with
//!   the `job`, or `job: null` while the feed is made or the models download first).
//! - **Waiting** (fin's bound, [`crate::commands::bounded`]): one `wait: false` call learns the
//!   job (a hit answers `ready` at once), then the waiting call is sent for what is left of
//!   fin's wait (the server joins the same job, deduped by the artifact id). Past it the command
//!   ends `WAIT_TIMEOUT {jobs}` naming the job, with a fix that reads it once done; a waiting
//!   answer still `making` (the server's own wait ran out) is the same.
//! - **Models downloading** (`making` with `models`, Decision 11): nothing else starts until they
//!   are ready, so nothing is asked again. A waiting `fin transcript` ends `MODELS_FETCHING`
//!   (exit 5) naming each model's size, licence and attribution; `--no-wait` and `fin analysis
//!   run` print the answer.
//! - The server's refusals (`ARTIFACT_NOT_FOUND {reason: unverified}`, `ANALYZER_NOT_FOUND`,
//!   `ANALYSIS_LANGUAGE_UNSUPPORTED`, a failed job's error) come through as it sent them.

use std::time::Instant;

use fin_core::CoreError;
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::budget;
use crate::commands::bounded::{self, Follow};
use crate::transcripts::{Fetched, TranscriptOf, fetch};

/// How a run is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// `--no-wait`: one `wait: false` call.
    No,
    /// fin's bound; `no_wait_flag`: the command takes `--no-wait` (its fix may name it).
    Bounded { no_wait_flag: bool },
}

/// An answer that needs no waiting call: ready, or models to download first.
fn settled(answer: &Value) -> bool {
    answer["state"] == "ready" || answer.get("models").is_some_and(|m| !m.is_null())
}

/// `tag` with `req` (its `projectId` set here unless `server`), waited for as `wait` says
/// (module docs).
pub fn call(
    backend: &dyn Backend,
    tag: &str,
    mut req: Value,
    server: bool,
    wait: Wait,
) -> Result<Value, CoreError> {
    let Wait::Bounded { no_wait_flag } = wait else {
        req["wait"] = json!(false);
        return if server {
            backend.server_call(tag, req)
        } else {
            backend.project_call(tag, req)
        };
    };
    if !server {
        req["projectId"] = json!(backend.project_id()?);
    }
    let budget = budget::wait_default();
    let start = Instant::now();
    let ms = u64::try_from(budget.as_millis()).unwrap_or(u64::MAX);
    let rerun = bounded::rerun();
    let mut learn = req.clone();
    learn["wait"] = json!(false);
    let first = match bounded::long(tag, learn, budget) {
        Err(e) if e.code == "SERVER_TIMEOUT" => return Err(unlearned(ms, &rerun, no_wait_flag)),
        other => other?,
    };
    if settled(&first) {
        return Ok(first);
    }
    let learned = bounded::job_id(&first);
    let out = |id: Option<String>| waited_out(id.or(learned.clone()), ms, &rerun, no_wait_flag);
    let left = budget.saturating_sub(start.elapsed());
    // A spent wait asks nothing more (`bounded::long` answers `SERVER_TIMEOUT` for none left).
    match bounded::long(tag, req, left) {
        Err(e) if e.code == "SERVER_TIMEOUT" || e.code == "WAIT_TIMEOUT" => Err(out(None)),
        Ok(a) if settled(&a) => Ok(a),
        Ok(a) => Err(out(bounded::job_id(&a))),
        Err(e) => Err(e),
    }
}

/// `WAIT_TIMEOUT` for job `id`: [`bounded::waited_out`]'s, whose fix asks again with
/// `--no-wait`; a command without that flag (a paper edit) is run again once the job is done.
fn waited_out(id: Option<String>, ms: u64, rerun: &str, no_wait_flag: bool) -> CoreError {
    let e = bounded::waited_out(id.as_deref(), ms, rerun, Follow::Ask);
    if no_wait_flag {
        return e;
    }
    let fix = match id {
        Some(id) => format!(
            "the analysis keeps running: fin wait {id}, then fin {rerun} reads the transcript it made"
        ),
        None => format!(
            "the analysis keeps running: once fin analysis status no longer lists it as making, \
             fin {rerun} reads the transcript it made"
        ),
    };
    e.with_fix(fix)
}

/// `WAIT_TIMEOUT` when the first call learned nothing: [`bounded::unlearned`]'s, whose fix asks
/// with `--no-wait`; a command without that flag (a paper edit) is pointed at `fin analysis
/// status`, which lists the analysis once the server started it (review O1).
fn unlearned(ms: u64, rerun: &str, no_wait_flag: bool) -> CoreError {
    let e = bounded::unlearned(ms, rerun);
    if no_wait_flag {
        return e;
    }
    e.with_fix(format!(
        "the server did not say whether it started the analysis: fin analysis status lists it \
         as making once it has (fin wait <job> then waits for it); run fin {rerun} again once \
         it is no longer listed"
    ))
}

/// A size in bytes for people: `640 MB`, `1.2 GB`, `12 KB`.
fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{} MB", (b as f64 / 1e6).round()),
        b => format!("{} KB", b.div_ceil(1000)),
    }
}

/// `MODELS_FETCHING` from a run's `making` answer naming the `models` (Decision 11: each one's
/// size, licence and attribution, once).
pub fn models_fetching(answer: &Value) -> CoreError {
    let each: Vec<String> = answer["models"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            let mut s = format!(
                "{} ({}, {}",
                m["id"].as_str().unwrap_or("?"),
                size(m["bytes"].as_u64().unwrap_or(0)),
                m["licence"].as_str().unwrap_or("?")
            );
            if let Some(a) = m["attribution"].as_str() {
                s.push_str(&format!(", attribution: {a}"));
            }
            s.push(')');
            s
        })
        .collect();
    let analyzer = answer["analyzer"].as_str().unwrap_or("?");
    CoreError::new(
        "MODELS_FETCHING",
        format!(
            "the models analyzer {analyzer} needs are downloading: {}; nothing starts until they are ready",
            each.join(", ")
        ),
    )
    .with_details(json!({
        "asset": answer["asset"], "artifact": answer["artifact"], "analyzer": answer["analyzer"],
        "models": answer["models"],
    }))
    .with_fix(format!(
        "fin models ls shows their progress; run fin {} again once they are ready",
        bounded::rerun()
    ))
}

/// A transcript read, or (`--no-wait`) the run making one.
#[derive(Debug)]
pub enum Got {
    Read(Box<Fetched>),
    Making(Value),
}

/// The server's miss by asset (no `reason`: `unverified` and `feedMissing` are refusals).
fn missed(e: &CoreError) -> bool {
    e.code == "ARTIFACT_NOT_FOUND" && e.details.get("reason").is_none_or(Value::is_null)
}

/// The transcript of `asset` on `branch`: read, else made by `analysis.run` and read by its ref
/// (module docs).
pub fn transcript(
    backend: &dyn Backend,
    asset: &str,
    branch: &str,
    wait: Wait,
) -> Result<Got, CoreError> {
    match fetch(backend, TranscriptOf::Asset { asset, branch }) {
        Ok(f) => return Ok(Got::Read(Box::new(f))),
        Err(e) if missed(&e) => {}
        Err(e) => return Err(e),
    }
    let req = json!({ "asset": asset, "kind": "transcript", "branch": branch });
    let answer = call(backend, "analysis.run", req, false, wait)?;
    if answer["state"] == "ready" {
        let artifact = answer["artifact"].as_str().unwrap_or_default();
        return Ok(Got::Read(Box::new(fetch(
            backend,
            TranscriptOf::Ref(artifact),
        )?)));
    }
    match wait {
        Wait::No => Ok(Got::Making(answer)),
        Wait::Bounded { .. } => Err(models_fetching(&answer)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size(640_000_000), "640 MB");
        assert_eq!(size(1_230_000_000), "1.2 GB");
        assert_eq!(size(12_001), "13 KB");
    }

    #[test]
    fn a_refusal_naming_a_reason_is_no_miss() {
        let miss = CoreError::new("ARTIFACT_NOT_FOUND", "m")
            .with_details(json!({ "asset": "a1", "kind": "transcript" }));
        assert!(missed(&miss));
        let unverified = CoreError::new("ARTIFACT_NOT_FOUND", "m")
            .with_details(json!({ "asset": "a1", "kind": "transcript", "reason": "unverified" }));
        assert!(!missed(&unverified));
    }
}
