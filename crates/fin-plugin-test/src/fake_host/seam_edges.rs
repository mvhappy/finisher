//! Seam tests of the verdict-timing rule (#922), continued: a cancel never removes the
//! deadline and runs from the enqueue, the reader's last stamps, deadlines that pass outside the
//! job loop, and settles judged by `ready` or exit status. Scripted links only: no sleeps, no
//! elapsed time.

use std::sync::{Arc, Mutex};

use super::seam_tests::{T, cancel_times, decode, progress, result, run_job, value};
use super::*;
use crate::process::past;
use crate::process::script::{Log, Script, ms as at};

// -- A cancel never removes the deadline -----------------------------------------------------

fn call() -> WorkerMsg {
    decode(r#""t":"call","id":1,"method":"project.snapshot","params":{"page":0}"#)
}

fn cancelled_error() -> WorkerMsg {
    decode(r#""t":"error","job":"j1","error":{"code":"JOB_CANCELLED","message":"cancelled"}"#)
}

/// `"t":"cancel"`, as the host's `cancel` line carries it.
const CANCEL: &str = r#""t":"cancel""#;

/// A first call at 50 ms triggers the cancel at once, but D (100 ms) stays the deciding cutoff:
/// a result stamped at 150 ms, past D, with the leader running, is a sticky timeout.
#[test]
fn a_first_call_cancel_keeps_the_deadline() {
    let t0 = Instant::now();
    let script = Script::new(t0)
        .msg(at(t0, 50), call())
        .msg(at(t0, 150), result());
    let (run, log) = run_job(t0, script, Duration::from_millis(100), true);
    assert_eq!(log.lock().unwrap().cancelled(), Some(at(t0, 50)));
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert_eq!(run.ms, 100);
    assert!(!run.cancel_ignored, "{run:?}");
}

/// The cancel reaches the writer queue only at 1 s: C is then, L is 3 s, and a result stamped
/// at 2.5 s is the verdict.
#[test]
fn the_cancel_limit_runs_from_when_the_cancel_was_queued() {
    let t0 = Instant::now();
    let script = Script::new(t0)
        .on_write(CANCEL, Some(at(t0, 1000)), Sent::Ok)
        .msg(at(t0, 2500), result());
    let (run, log) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(log.lock().unwrap().cancelled(), Some(at(t0, 1000)));
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert_eq!(run.after_cancel_ms, Some(1500));
    assert!(!run.cancel_ignored && !run.cancel_unsent, "{run:?}");
}

/// The cancel enters the writer queue at 300 ms, but the send path returns only at 350 ms: C is
/// the enqueue, so L is 2.3 s and a result stamped 2325 ms, the leader running, is past it, an
/// ignored cancel (C taken on return would put L at 2.35 s and accept the result).
#[test]
fn the_cancel_limit_runs_from_the_enqueue_not_from_the_send_returning() {
    let t0 = Instant::now();
    let script = Script::new(t0)
        .on_write_queued(CANCEL, at(t0, 300), at(t0, 350))
        .msg(at(t0, 2325), result());
    let (run, log) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(log.lock().unwrap().cancelled(), Some(at(t0, 300)));
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert!(run.cancel_ignored && !run.cancel_unsent, "{run:?}");
}

/// The `seq` of every line the host queued.
fn seqs(log: &Log) -> Vec<u64> {
    log.sent
        .iter()
        .map(|(_, l)| {
            serde_json::from_str::<Value>(l).unwrap()["seq"]
                .as_u64()
                .unwrap()
        })
        .collect()
}

/// The reply to a call at 50 ms cannot be queued by D (stdin blocked): it expires unsent with
/// `seq` unchanged, so the cancel queued at D follows `start` with no gap (the scripted half of
/// `profile_ui_runtime`'s full-writer-queue `seq` smoke check).
#[test]
fn a_reply_that_expires_leaves_no_gap_in_seq() {
    let t0 = Instant::now();
    let script =
        Script::new(t0)
            .msg(at(t0, 50), call())
            .on_write(r#""t":"reply""#, None, Sent::TimedOut);
    let (run, log) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    let log = log.lock().unwrap();
    assert_eq!(log.cancelled(), Some(past(t0 + T)), "{:?}", log.sent);
    assert_eq!(seqs(&log), [1, 2], "{:?}", log.sent);
}

/// `start` cannot be queued by D (stdin blocked), the reader idle and the leader running: the
/// job is a timeout at D with no cancel tried, so there was no cleanup (`profile_ui_runtime`'s
/// full-writer-queue smoke check skips its cleanup timing on this record).
#[test]
fn a_start_that_cannot_be_queued_tries_no_cancel() {
    let t0 = Instant::now();
    let script = Script::new(t0).on_write(r#""t":"start""#, None, Sent::TimedOut);
    let (run, log) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert_eq!(run.ms, 2000);
    assert!(!run.cancel_tried && !run.cancel_unsent, "{run:?}");
    assert!(log.lock().unwrap().sent.is_empty());
}

/// A cancel that cannot be queued by its limit sets no L: the result at 2.5 s still counts
/// under D (10 s), and the unsent cancel is recorded.
#[test]
fn a_cancel_that_cannot_be_queued_sets_no_limit() {
    let t0 = Instant::now();
    let script = Script::new(t0)
        .on_write(CANCEL, None, Sent::TimedOut)
        .msg(at(t0, 2500), result());
    let (run, log) = run_job(t0, script, Duration::from_secs(10), true);
    assert_eq!(log.lock().unwrap().cancelled(), None);
    assert_eq!(run.ended, Ended::Result(value()), "{run:?}");
    assert!(run.cancel_unsent, "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
    assert_eq!(run.after_cancel_ms, None);
}

/// `JOB_CANCELLED` stamped exactly at L (inclusive) is the honoured cancel, 2000 ms after it.
#[test]
fn a_cancelled_error_stamped_at_the_cancel_limit_is_accepted() {
    let t0 = Instant::now();
    let (_, l) = cancel_times(t0);
    let script = Script::new(t0).msg(l, cancelled_error());
    let (run, _) = run_job(t0, script, Duration::from_secs(10), true);
    assert!(
        matches!(&run.ended, Ended::Error(e) if e.code == "JOB_CANCELLED"),
        "{run:?}"
    );
    assert!(!run.cancel_ignored, "{run:?}");
    // The real-process profile tests hold `after_cancel_ms` to this inclusive bound.
    assert_eq!(run.after_cancel_ms, Some(2000));
    assert!(run.after_cancel_ms.unwrap() <= ms(CANCEL_LIMIT));
}

/// The worker resumes reading stdin too late: its cancel progress and error are stamped past
/// L. The timeout stands, with no progress recorded (`profile_ui_runtime` asserts no more).
#[test]
fn a_worker_that_resumes_past_the_cleanup_leaves_a_timeout_without_progress() {
    let t0 = Instant::now();
    let d = t0 + T;
    let l = past(d) + CANCEL_LIMIT;
    let script = Script::new(t0)
        .msg(past(l), progress())
        .msg(past(l), cancelled_error());
    let (run, log) = run_job(t0, script, T, false);
    assert!(log.lock().unwrap().cancelled().is_some_and(|c| c > d));
    assert_eq!(run.ended, Ended::Timeout, "{run:?}");
    assert!(run.progress.is_empty(), "{run:?}");
    assert!(!run.cancel_ignored, "{run:?}");
}

// -- The reader's last stamps ----------------------------------------------------------------

/// A `Read` of scripted chunks (a chunk of `n` bytes: `n` copies of `x` when it has no text),
/// then EOF; it counts its reads.
struct Reads {
    chunks: std::collections::VecDeque<Vec<u8>>,
    reads: Arc<Mutex<u32>>,
}

impl std::io::Read for Reads {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        *self.reads.lock().unwrap() += 1;
        let Some(mut c) = self.chunks.pop_front() else {
            return Ok(0);
        };
        if c.len() > buf.len() {
            let rest = c.split_off(buf.len());
            self.chunks.push_front(rest);
        }
        buf[..c.len()].copy_from_slice(&c);
        Ok(c.len())
    }
}

/// Runs the stamping reader over `chunks`, the clock giving `stamps` in turn (then the last
/// one): the events it queued and how many reads it made.
fn read_events(chunks: Vec<Vec<u8>>, stamps: Vec<Instant>) -> (Vec<(Event, Instant)>, u32) {
    let reads = Arc::new(Mutex::new(0));
    let src = Reads {
        chunks: chunks.into(),
        reads: Arc::clone(&reads),
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut i = 0;
    let last = *stamps.last().expect("a stamp");
    crate::process::read_worker(src, &tx, busy, move || {
        i += 1;
        stamps.get(i - 1).copied().unwrap_or(last)
    });
    let n = *reads.lock().unwrap();
    (rx.try_iter().collect(), n)
}

/// A progress line without its newline, a 0-byte read at D, then another at D + 1 ns: the line
/// and the EOF are both stamped D (the read that ended the stream), so the job ends at D in a
/// crash with the leader still running, not in a timeout.
#[test]
fn a_final_line_without_its_newline_shares_the_eofs_stamp() {
    let t0 = Instant::now();
    let d = t0 + T;
    let mut line = fin_jobs::codec::encode(1, &progress()).unwrap();
    assert_eq!(line.pop(), Some(b'\n'));
    let (events, _) = read_events(vec![line], vec![d - Duration::from_millis(10), d, past(d)]);
    assert_eq!(
        events,
        vec![(Event::Msg(progress()), d), (Event::Eof, d)],
        "{events:?}"
    );
    let script = events
        .into_iter()
        .fold(Script::new(t0), |s, (e, stamp)| s.at(stamp, e));
    let (run, log) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Crashed(None), "{run:?}");
    assert_eq!(run.ms, 2000);
    assert_eq!(run.progress.len(), 1, "{run:?}");
    assert!(log.lock().unwrap().cancelled().is_none());
}

/// An endless line with no newline: the read that takes it over 1 MiB (the 129th of 8 KiB, at
/// 129 ms, before D at 200 ms) ends it as a bad line, stamped then, and nothing more is read; the
/// verdict is the protocol breach, without waiting for a newline that never comes.
#[test]
fn an_endless_line_is_bad_at_the_read_that_crossed_the_cap() {
    let t0 = Instant::now();
    let chunk = vec![b'x'; 8192];
    let chunks = vec![chunk; 400];
    let stamps: Vec<Instant> = (1..=401).map(|i| at(t0, i)).collect();
    let (events, reads) = read_events(chunks, stamps);
    assert_eq!(reads, 129, "{events:?}");
    let [(Event::Bad(m), stamp)] = events.as_slice() else {
        panic!("one bad line: {events:?}");
    };
    assert_eq!(*stamp, at(t0, 129), "{m}");
    let script = Script::new(t0).at(*stamp, Event::Bad(m.clone()));
    let (run, _) = run_job(t0, script, Duration::from_millis(200), false);
    assert!(matches!(run.ended, Ended::Protocol(_)), "{run:?}");
    assert_eq!(run.ms, 129);
}

// -- Deadlines that pass outside the job loop ------------------------------------------------

/// `run` entered only at D + 1 ns (an on-time `hello` consumed late) with exit 7 visible: D is
/// settled and the exit sampled there, a crash.
#[test]
fn a_deadline_passed_before_the_start_is_settled_and_sampled() {
    let t0 = Instant::now();
    let d = t0 + T;
    let (run, log) = run_job(t0, Script::new(past(d)).exit(past(d), 7), T, false);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert_eq!(run.ms, 2000);
    let log = log.lock().unwrap();
    assert!(log.polls.iter().any(|t| *t > d), "{:?}", log.polls);
    assert!(log.sent.is_empty(), "no start: {:?}", log.sent);
}

/// The `shutdown` write gives up at its limit, and the poll made after it sees exit 0: a clean
/// shutdown, nothing killed.
#[test]
fn a_shutdown_that_cannot_be_queued_is_judged_by_the_exit() {
    let t0 = Instant::now();
    let limit = t0 + SETTLE_WAIT;
    let (mut p, log) = Script::new(t0)
        .on_write(r#""t":"shutdown""#, None, Sent::TimedOut)
        .exit(past(limit), 0)
        .process(true);
    assert_eq!(FakeHost::shutdown(&mut p), Ok(()));
    assert!(log.lock().unwrap().kills.is_empty());
    // With the leader running at the limit it fails, and is killed.
    let (mut p, log) = Script::new(t0)
        .on_write(r#""t":"shutdown""#, None, Sent::TimedOut)
        .process(true);
    let err = FakeHost::shutdown(&mut p).unwrap_err();
    assert!(err.contains("stdin stayed blocked"), "{err}");
    assert_eq!(log.lock().unwrap().kills.len(), 1);
}

/// A warm settle with no `ready`, an idle reader and exit 0 first visible to the poll after the
/// limit: judged by that exit, it passes; another exit fails.
#[test]
fn a_warm_settle_with_a_clean_exit_at_the_limit_passes() {
    let t0 = Instant::now();
    let limit = t0 + SETTLE_WAIT;
    let (mut p, _) = Script::new(t0).exit(past(limit), 0).process(true);
    assert_eq!(FakeHost::settle(&mut p), Ok(()));
    let (mut p, _) = Script::new(t0).exit(past(limit), 3).process(true);
    let err = FakeHost::settle(&mut p).unwrap_err();
    assert!(err.contains("exited Some(3)"), "{err}");
}

/// A warm settle: a diagnostic stamped at 50 ms is not the settle's verdict; the `ready`
/// stamped at 100 ms, within the limit, is.
#[test]
fn a_warm_settle_reads_past_a_diagnostic_to_its_ready() {
    let t0 = Instant::now();
    let (mut p, _) = Script::new(t0)
        .msg(at(t0, 50), diag())
        .msg(at(t0, 100), WorkerMsg::Ready {})
        .process(true);
    assert_eq!(FakeHost::settle(&mut p), Ok(()));
}

/// A warm settle: a diagnostic stamped at 50 ms, then no `ready`, and exit 0 first visible to
/// the poll just after the limit: judged by that exit, it passes.
#[test]
fn a_warm_settle_reads_past_a_diagnostic_to_a_clean_exit() {
    let t0 = Instant::now();
    let limit = t0 + SETTLE_WAIT;
    let (mut p, _) = Script::new(t0)
        .msg(at(t0, 50), diag())
        .exit(past(limit), 0)
        .process(true);
    assert_eq!(FakeHost::settle(&mut p), Ok(()));
}

fn diag() -> WorkerMsg {
    decode(r#""t":"diag","kind":"note","payload":{}"#)
}

// -- Coverage --------------------------------------------------------------------------------

/// The leader exits at 1.9 s (G = 2.4 s, past D): a descendant's result just past D does not
/// count, and D decides, as a crash.
#[test]
fn a_descendants_result_just_past_the_deadline_leaves_the_crash() {
    let t0 = Instant::now();
    let d = t0 + T;
    let script = Script::new(t0).exit(at(t0, 1900), 7).msg(past(d), result());
    let (run, _) = run_job(t0, script, T, false);
    assert_eq!(run.ended, Ended::Crashed(Some(7)), "{run:?}");
    assert_eq!(run.ms, 2000);
}

/// An event stamped past one cutoff is held; when the next, wider window opens it comes first,
/// before events queued after it.
#[test]
fn a_held_event_comes_before_later_ones_when_the_window_widens() {
    let t0 = Instant::now();
    let (a, b) = (Event::Unknown("a".into()), Event::Unknown("b".into()));
    let (mut p, _) = Script::new(t0)
        .at(at(t0, 300), a.clone())
        .at(at(t0, 310), b.clone())
        .process(true);
    assert!(matches!(
        p.next_by(at(t0, 200)),
        Step::Cutoff { exit: None, .. }
    ));
    assert_eq!(p.next_by(at(t0, 1000)), Step::Event(a, at(t0, 300)));
    assert_eq!(p.next_by(at(t0, 1000)), Step::Event(b, at(t0, 310)));
    assert!(matches!(p.next_by(at(t0, 1000)), Step::Cutoff { .. }));
}

// -- A job that never starts ends its per-job state -------------------------------------------

/// The deadline passed before the start: the job ends without a `start`, and the per-job state a
/// caller set for it (`no_egress`, `media`) does not reach the next job.
#[test]
fn a_job_that_never_starts_ends_its_per_job_state() {
    use super::tests::{native_ui_plugin, ui_job};
    let t0 = Instant::now();
    let d = t0 + T;
    let pkg = tempfile::TempDir::new().unwrap();
    let exe = native_ui_plugin(pkg.path(), "exit 0\n", "@exit /b 0\r\n");
    let plugin = crate::plugin::load(pkg.path(), Some(&exe), None).unwrap();
    let work = tempfile::TempDir::new().unwrap();
    let dirs = RunDirs {
        tmp: work.path().to_path_buf(),
        data: None,
        job: None,
    };
    let snap = crate::fixtures::Snapshot::builtin();
    let mut host = FakeHost::new(&plugin, dirs, Calls::new(Vec::new(), snap.clone(), None));
    host.calls.no_egress = true;
    let (mut p, log) = Script::new(past(d)).process(true);
    let run = host.run(&mut p, &ui_job(&snap, Some(t0), T, false));
    assert!(log.lock().unwrap().sent.is_empty(), "no start: {run:?}");
    assert!(!host.calls.no_egress, "{run:?}");
    assert!(!host.calls.surface_job, "{run:?}");
}
