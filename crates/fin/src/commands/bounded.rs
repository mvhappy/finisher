//! fin's own bound on a call the server holds longer than an agent's tool may run (D4,
//! readiness audit CLI-2): `fin listen` and `fin media proxy|thumbs|pcm|wave` wait at most the
//! budget table's `finWaitDefaultMs` (90 s; the server may wait 10 minutes for other clients).
//! Past it, one `wait: false` call learns the job (a finished one answers at once) and the
//! command ends `WAIT_TIMEOUT {jobs, timeoutMs}` with a re-run fix; the job keeps running.

use fin_core::CoreError;
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::budget;
use crate::client::Client;
use crate::endpoint;

/// `tag` with `req` (its `projectId` set here), read for at most fin's wait.
pub fn call(backend: &dyn Backend, tag: &str, mut req: Value) -> Result<Value, CoreError> {
    req["projectId"] = json!(backend.project_id()?);
    let wait = budget::wait_default();
    // A long call with its own timeout: outside the overall deadline, as `fin wait`.
    let mut client = Client::connect(&endpoint::resolve()?, wait)?.without_deadline();
    match client.call(tag, req.clone()) {
        Err(e) if e.code == "SERVER_TIMEOUT" => {
            req["wait"] = json!(false);
            let answer =
                Client::connect(&endpoint::resolve()?, budget::call_timeout())?.call(tag, req)?;
            // Finished meanwhile: its answer.
            if answer["state"] == "ready" {
                return Ok(answer);
            }
            Err(waited_out(
                &answer,
                u64::try_from(wait.as_millis()).unwrap_or(u64::MAX),
                &rerun(),
            ))
        }
        other => other,
    }
}

/// This run's own command line after `fin`, quoted: the re-run.
fn rerun() -> String {
    let words: Vec<String> = std::env::args()
        .skip(1)
        .map(|w| crate::follow::quote(&w))
        .collect();
    words.join(" ")
}

/// The `WAIT_TIMEOUT` for the job `answer` (a `wait: false` answer) says is still making.
pub fn waited_out(answer: &Value, ms: u64, rerun: &str) -> CoreError {
    let id = answer["job"]["id"]
        .as_str()
        .or_else(|| answer["job"].as_str());
    let jobs: Vec<&str> = id.into_iter().collect();
    let again = format!("fin {rerun}");
    let fix = match id {
        Some(id) => format!(
            "the job keeps running: run {again} again (it answers at once when the job is done), or fin wait {id}"
        ),
        None => format!(
            "the server's own job keeps running: run {again} again (it answers at once when the job is done)"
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
    fn a_waited_out_job_names_its_id_and_the_rerun() {
        let e = waited_out(
            &json!({ "state": "making", "job": { "id": "01j" } }),
            90_000,
            "media proxy a1",
        );
        assert_eq!(e.code, "WAIT_TIMEOUT");
        assert_eq!(e.details, json!({ "jobs": ["01j"], "timeoutMs": 90_000 }));
        let fix = e.fix.unwrap();
        assert!(
            fix.contains("fin media proxy a1 again") && fix.contains("fin wait 01j"),
            "{fix}"
        );
        // The server's own job (a join): no id to give, the re-run still answers.
        let e = waited_out(&json!({ "state": "making" }), 90_000, "media wave a1");
        assert_eq!(e.details["jobs"], json!([]));
        assert_eq!(crate::output::exit_code(&e.code), 5);
    }
}
