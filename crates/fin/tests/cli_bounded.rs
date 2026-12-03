//! fin's bounded waiters (D4, readiness audit CLI-2; Batch Q review): `fin listen` and `fin
//! media proxy|thumbs|pcm|wave` learn their job with one `wait: false` call, follow that job
//! for at most fin's wait (`FIN_TEST_WAIT_MS` shortens it here), and end `WAIT_TIMEOUT` naming
//! it, with a fix that reads its result. Nothing is submitted a second time after the wait ran
//! out, and the fix never re-runs `fin listen` (no finished-result cache: it would measure
//! again). Against a scripted fake server.

use crate::support;

use std::time::Duration;

use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, basics};

const WAIT_MS: &str = "1500";

fn listen_server(jobs_wait: Reply) -> Scripted {
    Scripted::start(move |tag, p| {
        if let Some(r) = basics(tag) {
            return r;
        }
        match tag {
            "media.listen" if p["wait"] == false => Reply::Ok(
                json!({ "job": { "id": "01listen", "kind": "media.listen", "state": "queued" } }),
            ),
            "jobs.wait" => jobs_wait.clone(),
            // A waiting listen would be a second measurement.
            _ => Reply::fail("NOT_FOUND", json!({ "unexpected": tag })),
        }
    })
}

fn run(fake: &Scripted, args: &[&str]) -> (i32, Value) {
    let out = fake
        .cmd(args)
        .env("FIN_TEST_WAIT_MS", WAIT_MS)
        .output()
        .unwrap();
    let doc = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)));
    (out.status.code().unwrap(), doc)
}

fn count(fake: &Scripted, tag: &str) -> usize {
    fake.tags().iter().filter(|t| *t == tag).count()
}

#[test]
fn a_listen_that_runs_out_names_its_job_and_never_measures_again() {
    let timed_out = Reply::After(
        Duration::from_millis(200),
        Box::new(Reply::fail("WAIT_TIMEOUT", json!({ "jobs": ["01listen"] }))),
    );
    let fake = listen_server(timed_out);
    let (code, doc) = run(&fake, &["listen"]);
    assert_eq!(code, 5, "{doc}");
    let e = &doc["error"];
    assert_eq!(e["code"], "WAIT_TIMEOUT", "{doc}");
    assert_eq!(e["details"]["jobs"], json!(["01listen"]));
    let fix = e["fix"].as_str().unwrap();
    assert!(fix.contains("fin wait 01listen"), "{fix}");
    assert!(
        !fix.contains("fin listen"),
        "the fix must not re-run the measurement: {fix}"
    );
    // One submit (wait: false), then that job followed; no second submit.
    assert_eq!(count(&fake, "media.listen"), 1, "{:?}", fake.tags());
    let wait = fake
        .requests()
        .into_iter()
        .find(|r| r["tag"] == "jobs.wait")
        .unwrap();
    assert_eq!(wait["payload"]["ids"], json!(["01listen"]));
    assert!(wait["payload"]["timeoutMs"].as_u64().unwrap() <= 1500);
}

#[test]
fn a_listen_that_finishes_answers_its_job_result() {
    let result = json!({
        "timeline": "tl1", "from": "0", "to": "3",
        "mix": { "integrated": -16.99, "range": 0.4, "truePeak": -1.2, "samplePeak": -1.3,
                 "clipped": { "samples": 0 }, "silences": [], "loudest": [] },
        "tracks": [], "notes": [],
    });
    let done = json!({ "jobs": [{ "id": "01listen", "state": "succeeded", "result": result }] });
    let fake = listen_server(Reply::Ok(done));
    let (code, doc) = run(&fake, &["listen"]);
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc["timeline"], "tl1");
    assert!(
        doc["lines"][0]
            .as_str()
            .unwrap()
            .starts_with("mix: -17.0 LUFS"),
        "{doc}"
    );
    assert_eq!(count(&fake, "media.listen"), 1);
    // A failed job is its error, as the server's waiting call answers it.
    let failed = json!({ "jobs": [{ "id": "01listen", "state": "failed",
        "error": { "code": "PLAN_MISMATCH", "message": "moved", "details": { "at": "1", "reason": "hash", "want": "a1", "got": "b2" } } }] });
    let fake = listen_server(Reply::Ok(failed));
    let (code, doc) = run(&fake, &["listen"]);
    assert_ne!(code, 0);
    assert_eq!(doc["error"]["code"], "PLAN_MISMATCH", "{doc}");
}

/// The cached kinds: the job is learned first, then the waiting call joins it; past fin's wait
/// the fix is `fin wait <job>` and the no-wait ask, which answers from the cache.
#[test]
fn a_proxy_that_runs_out_names_its_job_and_the_cached_read() {
    let fake = Scripted::start(|tag, p| {
        if let Some(r) = basics(tag) {
            return r;
        }
        match tag {
            "media.proxy" if p["wait"] == false => Reply::Ok(
                json!({ "asset": "a1", "tier": "540", "key": "k", "state": "making", "job": "01proxy" }),
            ),
            // The waiting call: held past fin's wait.
            "media.proxy" => Reply::Never,
            _ => Reply::fail("NOT_FOUND", json!({ "unexpected": tag })),
        }
    });
    let (code, doc) = run(&fake, &["media", "proxy", "a1"]);
    assert_eq!(code, 5, "{doc}");
    assert_eq!(doc["error"]["details"]["jobs"], json!(["01proxy"]));
    let fix = doc["error"]["fix"].as_str().unwrap();
    assert!(
        fix.contains("fin wait 01proxy") && fix.contains("fin media proxy a1 --no-wait"),
        "{fix}"
    );
    // The learning call and the join; nothing after the wait ran out.
    assert_eq!(count(&fake, "media.proxy"), 2, "{:?}", fake.tags());

    // A cache hit answers at once, from the first call (`levels`: the server's five).
    let hit = Scripted::start(|tag, _| {
        basics(tag).unwrap_or(Reply::Ok(json!({
            "asset": "a1", "key": "k", "levels": [256, 1024, 4096, 16384, 65536],
            "state": "ready", "cached": true, "job": null,
        })))
    });
    let (code, doc) = run(&hit, &["media", "wave", "a1"]);
    assert_eq!((code, &doc["state"]), (0, &json!("ready")), "{doc}");
    assert_eq!(count(&hit, "media.waveform"), 1);
}
