//! Seam tests of the verdict-timing rule (#922): [`FakeHost::run`], `hello` and `settle` fed
//! scripted stamped events, a scripted exit probe and an injected clock. No sleeps, no elapsed
//! time: every instant below is the script's.

use std::sync::{Arc, Mutex};

use fin_jobs::Hello;
use serde_json::json;
use tempfile::TempDir;

use super::tests::{native_ui_plugin, ui_job};
use super::*;
use crate::fixtures::Snapshot;
use crate::process::script::{Log, Script, ms as at};
use crate::process::{EXIT_GRACE, past};

/// The job's timeout: D = t0 + 2 s.
pub(super) const T: Duration = Duration::from_secs(2);

pub(super) fn value() -> Value {
    json!({ "state": { "ok": true } })
}

/// The first job's `result`.
pub(super) fn result() -> WorkerMsg {
    WorkerMsg::Result {
        job: "j1".into(),
        value: value(),
    }
}

fn alive() -> Event {
    Event::Msg(WorkerMsg::Alive {})
}

/// A worker message decoded from its JSON fields (`seq` 1).
pub(super) fn decode(fields: &str) -> WorkerMsg {
    let line = format!(r#"{{"v":1,"seq":1,{fields}}}"#);
    match fin_jobs::codec::decode_worker(line.as_bytes(), 1, false).unwrap() {
        fin_jobs::codec::Decoded::Msg(m) => m,
        other => panic!("{other:?}"),
    }
}

fn hello_msg() -> WorkerMsg {
    decode(
        r#""t":"hello","pid":1,"minor":0,"role":"worker","family":"plugin","plugin":{"protocol":"1.0"},"kinds":[{"kind":"plugin.command","version":1},{"kind":"plugin.ui","version":1}],"warm":true"#,
    )
}

pub(super) fn progress() -> WorkerMsg {
    decode(r#""t":"progress","job":"j1","done":1,"total":2,"unit":"items""#)
}

/// Runs one warm `ui` job submitted at `t0` on the scripted process.
pub(super) fn run_job(
    t0: Instant,
    script: Script,
    timeout: Duration,
    cancel: bool,
) -> (JobRun, Arc<Mutex<Log>>) {
    let pkg = TempDir::new().unwrap();
    let exe = native_ui_plugin(pkg.path(), "exit 0\n", "@exit /b 0\r\n");
    let plugin = crate::plugin::load(pkg.path(), Some(&exe), None).unwrap();
    let work = TempDir::new().unwrap();
    let dirs = RunDirs {
        tmp: work.path().to_path_buf(),
        data: None,
        job: None,
    };
    let snap = Snapshot::builtin();
    let mut host = FakeHost::new(&plugin, dirs, Calls::new(Vec::new(), snap.clone(), None));
    let (mut p, log) = script.process(true);
    let run = host.run(&mut p, &ui_job(&snap, Some(t0), timeout, cancel));
    (run, log)
}

/// A cancel run's cutoffs from `t0`: C (the host acts on the checkpoint, and queues the
/// cancel, as its clock first reads past it) and L.
pub(super) fn cancel_times(t0: Instant) -> (Instant, Instant) {
    let c = past(t0 + CANCEL_AFTER);
    (c, c + CANCEL_LIMIT)
}

// -- The deadline D and the cancel's limit L: inclusive ties --------------------------------

#[test]
fn a_result_stamped_at_the_deadline_counts() {
    let t0 = Instant::now();
    let (run, _) = run_job(t0, Script::new(t0).msg(t0 + T, result()), T, false);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert_eq!(run.ms, 2000);
}

#[test]
fn a_result_stamped_a_nanosecond_past_the_deadline_is_a_timeout() {
    let t0 = Instant::now();
    let d = t0 + T;
    let (run, log) = run_job(t0, Script::new(t0).msg(past(d), result()), T, false);
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert_eq!(run.ms, 2000);
    assert!(!run.cancel_ignored, "{run:?}");
    // Cancelled for cleanup once the clock passed D.
    assert!(log.lock().unwrap().cancelled().is_some_and(|c| c > d));
}

#[test]
fn a_result_stamped_at_the_cancel_limit_counts() {
    let t0 = Instant::now();
    let (c, l) = cancel_times(t0);
    let script = Script::new(t0).msg(l, result());
    let (run, log) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(log.lock().unwrap().cancelled(), Some(c));
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert_eq!(run.after_cancel_ms, Some(2000));
    assert!(!run.cancel_ignored, "{run:?}");
}

#[test]
fn a_result_stamped_a_nanosecond_past_the_cancel_limit_is_an_ignored_cancel() {
    let t0 = Instant::now();
    let (c, l) = cancel_times(t0);
    let script = Script::new(t0).msg(past(l), result());
    let (run, log) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(log.lock().unwrap().cancelled(), Some(c));
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert!(run.cancel_ignored, "{run:?}");
}

// -- Stamped on time, consumed late ---------------------------------------------------------

/// The reader read the result 1 ms before D and queued it 300 ms after: the worker is live, the
/// host waits on the busy reader, and the result is the verdict.
#[test]
fn a_result_stamped_by_the_deadline_and_queued_after_it_is_the_result() {
    let t0 = Instant::now();
    let d = t0 + T;
    let script = Script::new(t0).event(
        d - Duration::from_millis(1),
        d + Duration::from_millis(300),
        Event::Msg(result()),
    );
    let (run, log) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert_eq!(run.ms, 1999);
    assert!(log.lock().unwrap().cancelled().is_none());
}

#[test]
fn a_result_stamped_by_the_cancel_limit_and_queued_after_it_is_not_an_ignored_cancel() {
    let t0 = Instant::now();
    let (_, l) = cancel_times(t0);
    let script = Script::new(t0).event(
        l - Duration::from_millis(1),
        l + Duration::from_millis(300),
        Event::Msg(result()),
    );
    let (run, _) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert_eq!(run.after_cancel_ms, Some(1999));
}

/// A result read and an exit both before the cancel checkpoint, the result queued only after
/// it: the result is consumed before the checkpoint is acted on, so no cancel is sent.
#[test]
fn a_result_queued_across_the_cancel_checkpoint_is_recorded() {
    let t0 = Instant::now();
    let script = Script::new(t0)
        .event(at(t0, 10), at(t0, 350), Event::Msg(result()))
        .exit(at(t0, 20), 0);
    let (run, log) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert_eq!(run.ms, 10);
    assert!(log.lock().unwrap().cancelled().is_none());
}

/// A progress message's time is its stamp, not when the host consumed it.
#[test]
fn progress_times_are_stamps() {
    let t0 = Instant::now();
    let script = Script::new(t0)
        .event(at(t0, 100), at(t0, 900), Event::Msg(progress()))
        .msg(at(t0, 950), result());
    let (run, _) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    let times: Vec<u64> = run.progress.iter().map(|(t, _)| *t).collect();
    assert_eq!(times, vec![100]);
    assert_eq!(run.ms, 950);
}

// -- Settling --------------------------------------------------------------------------------

/// The reader is busy across D (a read returned, its events not yet queued): the host waits
/// for it before acting on D.
#[test]
fn a_busy_reader_at_the_deadline_makes_the_host_wait() {
    let t0 = Instant::now();
    let d = t0 + T;
    let busy_until = d + Duration::from_millis(400);
    let script = Script::new(t0).busy(d - Duration::from_millis(5), busy_until);
    let (run, log) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert!(
        log.lock()
            .unwrap()
            .cancelled()
            .is_some_and(|c| c >= busy_until)
    );
}

/// The reader stays busy past D, but a flood of lines stamped past D settles it at the first.
#[test]
fn a_flood_stamped_past_the_deadline_ends_the_settle() {
    let t0 = Instant::now();
    let d = t0 + T;
    let (c, l) = (past(d), past(d) + CANCEL_LIMIT);
    let mut script = Script::new(t0).busy(at(t0, 1000), t0 + Duration::from_secs(3000));
    // `alive` from 1 s on, every millisecond, to past the cleanup's limit.
    let mut t = at(t0, 1000);
    while t <= l + Duration::from_millis(10) {
        script = script.at(t, alive());
        t += Duration::from_millis(1);
    }
    let (run, log) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    let log = log.lock().unwrap();
    assert!(
        log.cancelled()
            .is_some_and(|x| x > d && x < d + Duration::from_millis(2))
    );
    assert!(
        log.now.is_some_and(|n| n < l + Duration::from_millis(10)),
        "{c:?}"
    );
}

#[test]
fn a_flood_stamped_past_hellos_deadline_ends_the_settle() {
    let t0 = Instant::now();
    let d = t0 + T;
    let mut script = Script::new(t0).busy(t0, t0 + Duration::from_secs(3000));
    let mut t = t0;
    while t <= d + Duration::from_millis(50) {
        script = script.at(t, alive());
        t += Duration::from_millis(1);
    }
    let (mut p, log) = script.process(true);
    let err = FakeHost::hello_by(&mut p, d, T).unwrap_err();
    assert_eq!(err.0, "PLUGIN_TIMEOUT", "{err:?}");
    assert!(
        log.lock()
            .unwrap()
            .now
            .is_some_and(|n| n < d + Duration::from_millis(2))
    );
}

// -- Exit samples ----------------------------------------------------------------------------

/// The exit becomes visible only to the poll made after acting on D: a crash, not a timeout.
#[test]
fn an_exit_seen_at_the_cutoff_poll_is_a_crash() {
    let t0 = Instant::now();
    let d = t0 + T;
    let (run, log) = run_job(t0, Script::new(t0).exit(past(d), 7), T, false);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert_eq!(run.ms, 2000);
    let log = log.lock().unwrap();
    assert!(log.polls.iter().any(|t| *t > d));
    assert!(log.cancelled().is_none());
}

/// The leader exits at 100 ms (seen by the poll then, so G = 600 ms) and a descendant writes a
/// result at 700 ms: stamped past G, it never counts.
#[test]
fn a_descendants_result_past_the_grace_leaves_the_crash() {
    let t0 = Instant::now();
    let g = at(t0, 100) + EXIT_GRACE;
    let script = Script::new(t0)
        .exit(at(t0, 100), 7)
        .msg(at(t0, 700), result());
    let (run, _) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert_eq!(run.ms, ms(g - t0));
    // Stamped at G it counts.
    let script = Script::new(t0).exit(at(t0, 100), 7).msg(g, result());
    let (run, _) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
}

/// The worker ignores the cancel and exits at 2 s, inside L; a descendant writes a result just
/// past L. The cutoff is L (G is later): the crash.
#[test]
fn a_descendants_result_past_the_cancel_limit_leaves_the_crash() {
    let t0 = Instant::now();
    let (_, l) = cancel_times(t0);
    let script = Script::new(t0).exit(at(t0, 2000), 7).msg(past(l), result());
    let (run, _) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert_eq!(run.after_cancel_ms, Some(2000));
}

/// The leader exits at 50 ms while a descendant holds the pipe; its grace would end past the
/// 400 ms deadline, so D decides, as a crash.
#[test]
fn a_crash_before_the_deadline_is_not_a_timeout() {
    let t0 = Instant::now();
    let timeout = Duration::from_millis(400);
    let (run, _) = run_job(t0, Script::new(t0).exit(at(t0, 50), 7), timeout, false);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert_eq!(run.ms, 400);
}

#[test]
fn a_crash_before_the_cancel_limit_is_not_an_ignored_cancel() {
    let t0 = Instant::now();
    let (_, l) = cancel_times(t0);
    let script = Script::new(t0).exit(l - Duration::from_millis(50), 7);
    let (run, _) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert!(run.after_cancel_ms.is_some(), "{run:?}");
}

/// After D with the leader running, a result is cleanup only: the timeout is sticky.
#[test]
fn a_timeout_is_sticky() {
    let t0 = Instant::now();
    let d = t0 + T;
    let script = Script::new(t0).msg(d + Duration::from_millis(100), result());
    let (run, _) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
}

// -- hello, ready and exit waits -------------------------------------------------------------

fn hello_ok(r: Result<Hello, (&'static str, String)>) {
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn a_hello_stamped_on_time_and_consumed_late_passes() {
    let t0 = Instant::now();
    let d = t0 + T;
    let script = Script::new(t0).event(
        d - Duration::from_millis(1),
        d + Duration::from_millis(500),
        Event::Msg(hello_msg()),
    );
    let (mut p, _) = script.process(true);
    hello_ok(FakeHost::hello_by(&mut p, d, T));
    // Stamped past the deadline it is a timeout (the worker running), or a crash once exited.
    let (mut p, _) = Script::new(t0).msg(past(d), hello_msg()).process(true);
    assert_eq!(
        FakeHost::hello_by(&mut p, d, T).unwrap_err().0,
        "PLUGIN_TIMEOUT"
    );
    let script = Script::new(t0).msg(past(d), hello_msg()).exit(past(d), 3);
    let (mut p, _) = script.process(true);
    let err = FakeHost::hello_by(&mut p, d, T).unwrap_err();
    assert_eq!(err.0, "PLUGIN_CRASHED", "{err:?}");
    assert!(err.1.contains("exit Some(3)"), "{err:?}");
}

#[test]
fn a_ready_stamped_on_time_and_consumed_late_passes() {
    let t0 = Instant::now();
    let limit = t0 + SETTLE_WAIT;
    let ready = Event::Msg(WorkerMsg::Ready {});
    let script = Script::new(t0).event(
        limit - Duration::from_millis(1),
        limit + Duration::from_millis(500),
        ready.clone(),
    );
    let (mut p, _) = script.process(true);
    assert_eq!(FakeHost::settle(&mut p), Ok(()));
    let (mut p, _) = Script::new(t0).at(past(limit), ready).process(true);
    let err = FakeHost::settle(&mut p).unwrap_err();
    assert!(err.starts_with("no ready within"), "{err}");
}

/// `hello` after the output closed: the exit is awaited to the deadline, never past it, and
/// the poll made after it counts.
#[test]
fn hello_after_eof_waits_for_the_exit_only_to_its_deadline() {
    let t0 = Instant::now();
    let (mut p, log) = Script::new(t0)
        .at(t0, Event::Eof)
        .exit(at(t0, 1000), 3)
        .process(true);
    let err = FakeHost::hello_by(&mut p, t0, T).unwrap_err();
    assert_eq!(err.0, "PLUGIN_CRASHED", "{err:?}");
    assert!(err.1.contains("before hello (exit None)"), "{err:?}");
    assert_eq!(log.lock().unwrap().now, Some(past(t0)));
    // An exit visible to the poll after the deadline is reported.
    let (mut p, _) = Script::new(t0)
        .at(t0, Event::Eof)
        .exit(past(t0), 3)
        .process(true);
    let err = FakeHost::hello_by(&mut p, t0, T).unwrap_err();
    assert!(err.1.contains("before hello (exit Some(3))"), "{err:?}");
}

/// `wait_exit_by` makes one final poll after its limit: an exit it sees is reported; with
/// none, it returns as the clock passes the limit.
#[test]
fn wait_exit_by_polls_once_after_its_limit() {
    let t0 = Instant::now();
    let limit = t0 + SETTLE_WAIT;
    let (mut p, _) = Script::new(t0).exit(past(limit), 0).process(false);
    assert_eq!(p.wait_exit_by(limit).map(|e| e.code), Some(Some(0)));
    let (mut p, log) = Script::new(t0).process(false);
    assert_eq!(p.wait_exit_by(limit), None);
    let log = log.lock().unwrap();
    assert_eq!(log.polls.last(), Some(&past(limit)));
    assert_eq!(log.now, Some(past(limit)));
    // A cold settle is judged by that exit.
    drop(log);
    let (mut p, _) = Script::new(t0).exit(past(limit), 0).process(false);
    assert_eq!(FakeHost::settle(&mut p), Ok(()));
}
