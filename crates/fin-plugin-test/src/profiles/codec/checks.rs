//! The checks of the `codec` profile (module docs of [`super`]), run fixture by fixture.
//!
//! Each finding names its check (`caps`, `ids`, `bitExact`, `seek`, `robust`, `cancel`,
//! `ring`) and the fixture in `command`. A failure that ends a check early is reported once,
//! as the check it broke, and the rest of the fixture's checks still run on fresh sessions.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_jobs::worker::CancelToken;
use fin_jobs::{CancelReason, JobError};
use fin_plugin_api::manifest::SeekCost;
use serde_json::{Value, json};

use super::fixtures::{corrupt, truncated};
use super::{Declared, Fixture, Frame, Outcome, Packet, Session, Subject, finding};
use crate::Finding;

/// The cancel bound (media §13.5).
pub const CANCEL_LIMIT: Duration = Duration::from_secs(2);
/// When, after a session starts receiving, the cancel lands.
const CANCEL_AFTER: Duration = Duration::from_millis(20);
/// Seek targets tried per fixture, at most.
const SEEKS: usize = 8;
/// Empty, unended reads after a flush before a session is taken as never ending.
pub(super) const DRAIN_READS: usize = 64;

/// Codes that mean the backend broke rather than refused: a crash, a hang, a protocol break,
/// output the host refuses (a frame of the wrong size), a panic, an internal error.
const BROKEN: &[&str] = &[
    "WORKER_CRASHED",
    "WORKER_HUNG",
    "PLUGIN_PROTOCOL",
    "PLUGIN_OUTPUT_INVALID",
    "INTERNAL",
];

/// The code of the failure underneath `e` (a helper's own, inside `HELPER_FAILED`).
pub(super) fn root_code(e: &JobError) -> &str {
    if e.code == "HELPER_FAILED"
        && let Some(c) = e.details.get("code").and_then(Value::as_str)
    {
        return c;
    }
    &e.code
}

/// A typed refusal, as opposed to a broken backend or a ring breach.
pub(super) fn broken(e: &JobError) -> bool {
    BROKEN.contains(&root_code(e)) || e.code.is_empty() || ring_breach(e)
}

/// `SHM_REFUSED` for anything but the harness's own over-cap request: the backend wrote
/// outside its ring or past a slot, linked or resized a ring file.
pub(super) fn ring_breach(e: &JobError) -> bool {
    e.code == "SHM_REFUSED" && e.details.get("reason").and_then(Value::as_str) != Some("overCap")
}

pub(super) fn error_details(e: &JobError) -> Value {
    json!({ "error": { "code": e.code, "rootCode": root_code(e), "message": e.message } })
}

/// Runs `f` on the session, a panic as `WORKER_CRASHED` (a helper process that panics dies).
pub(super) fn guarded<T>(f: impl FnOnce() -> Result<T, JobError>) -> Result<T, JobError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(JobError::new(
            "WORKER_CRASHED",
            "the backend panicked during the call",
        ))
    })
}

/// A whole decode: the frames in output order and the most packets ever held.
pub(super) struct Decoded {
    pub(super) frames: Vec<Frame>,
    held: u64,
}

/// Feeds `packets` one at a time (draining after each), flushes, drains to the end.
pub(super) fn decode(s: &mut dyn Session, packets: &[Packet]) -> Result<Decoded, JobError> {
    let mut frames = Vec::new();
    let mut held = 0u64;
    for (i, p) in packets.iter().enumerate() {
        guarded(|| s.send(std::slice::from_ref(p)))?;
        let (got, _) = guarded(|| s.receive())?;
        frames.extend(got);
        held = held.max((i as u64 + 1).saturating_sub(frames.len() as u64));
    }
    guarded(|| s.flush())?;
    let mut idle = 0;
    loop {
        let (got, eos) = guarded(|| s.receive())?;
        idle = if got.is_empty() { idle + 1 } else { 0 };
        frames.extend(got);
        if eos {
            return Ok(Decoded { frames, held });
        }
        if idle > DRAIN_READS {
            return Err(JobError::new(
                "PLUGIN_PROTOCOL",
                format!("no end of stream after a flush and {DRAIN_READS} empty reads"),
            ));
        }
    }
}

struct Run<'a> {
    subject: &'a mut dyn Subject,
    declared: &'a Declared,
    out: Outcome,
}

/// Runs every check of the profile on `subject` over `fixtures`. A fixture no `decode` entry
/// covers is skipped (and named); a declared entry no fixture covers is named too.
pub fn check(subject: &mut dyn Subject, declared: &Declared, fixtures: &[Fixture]) -> Outcome {
    let mut run = Run {
        subject,
        declared,
        out: Outcome::default(),
    };
    for c in &declared.decode {
        if !fixtures.iter().any(|f| {
            f.stream.codec == c.codec
                && c.bit_depths.contains(&f.stream.bit_depth)
                && c.chroma.contains(&f.stream.chroma)
        }) {
            run.out.skipped.push(format!(
                "{} {:?}-bit {:?}: no fixture",
                c.codec, c.bit_depths, c.chroma
            ));
        }
    }
    if declared.seek_cost.is_none() && !declared.decode.is_empty() {
        run.push(finding(
            "caps",
            "CODEC_CAPS_UNTRUTHFUL",
            None,
            "a decoder declares no seekCost",
            Value::Null,
        ));
    }
    for f in fixtures {
        if !declared.covers(&f.stream) {
            run.out.skipped.push(format!("{}: not declared", f.name));
            continue;
        }
        run.out.fixtures.push(f.name.clone());
        run.fixture(f);
    }
    let mut seen = Vec::new();
    run.out.findings.retain(|f| {
        let key = (
            f.check,
            f.code.clone(),
            f.command.clone(),
            f.message.clone(),
        );
        let new = !seen.contains(&key);
        seen.push(key);
        new
    });
    run.out
}

impl Run<'_> {
    fn push(&mut self, f: Finding) {
        self.out.findings.push(f);
    }

    fn audit(&mut self) {
        let found = self.subject.audit();
        self.out.findings.extend(found);
    }

    /// A failure as the check it broke: a ring breach is always `ring`, a broken backend
    /// `robust` (a crash or hang is never a typed refusal), anything else `check`'s own.
    fn failed(&mut self, check: &'static str, code: &str, f: &Fixture, what: &str, e: &JobError) {
        let (check, code) = if ring_breach(e) {
            ("ring", "SHM_REFUSED")
        } else if broken(e) {
            ("robust", root_code(e))
        } else {
            (check, code)
        };
        let message = format!("{what}: {}: {}", e.code, e.message);
        self.push(finding(
            check,
            code,
            Some(&f.name),
            message,
            error_details(e),
        ));
    }

    fn fixture(&mut self, f: &Fixture) {
        if let Some(decoded) = self.full(f) {
            self.ids(f, &decoded);
        }
        self.audit();
        self.seek(f);
        self.audit();
        self.robust(f);
        self.audit();
        self.cancel(f);
        self.audit();
    }

    /// Opens a session and decodes `packets`; a failure is pushed as `check`'s.
    fn session_decode(
        &mut self,
        f: &Fixture,
        packets: &[Packet],
        check: &'static str,
        code: &str,
    ) -> Option<(Decoded, super::CodecCaps)> {
        let cancel = CancelToken::new();
        let opened = self.subject.open(f, &cancel);
        let result = opened.and_then(|mut s| {
            let caps = s.caps();
            decode(s.as_mut(), packets).map(|d| (d, caps))
        });
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                let what = format!("the declared {} stream did not decode", f.stream.codec);
                self.failed(check, code, f, &what, &e);
                None
            }
        }
    }

    /// The whole fixture: it decodes (caps), with the caps the manifest declares.
    fn full(&mut self, f: &Fixture) -> Option<Decoded> {
        let (d, caps) = self.session_decode(f, &f.packets, "caps", "CODEC_CAPS_UNTRUTHFUL")?;
        if caps.bit_exact != self.declared.bit_exact {
            self.push(finding(
                "caps",
                "CODEC_CAPS_UNTRUTHFUL",
                Some(&f.name),
                format!(
                    "the session reports bitExact {} where the backend declares {}",
                    caps.bit_exact, self.declared.bit_exact
                ),
                json!({ "reported": caps.bit_exact, "declared": self.declared.bit_exact }),
            ));
        }
        if d.held > u64::from(caps.delay) {
            self.push(finding(
                "caps",
                "CODEC_CAPS_UNTRUTHFUL",
                Some(&f.name),
                format!(
                    "the session held {} packets without a frame; it reports a delay of {}",
                    d.held, caps.delay
                ),
                json!({ "held": d.held, "delay": caps.delay }),
            ));
        }
        Some(d)
    }

    /// Every frame, in order, carries its id; where bit-exactness is claimed, its bytes are
    /// the T3 reference's.
    fn ids(&mut self, f: &Fixture, d: &Decoded) {
        let n = f.packets.len();
        let wrong: Vec<Value> = d
            .frames
            .iter()
            .enumerate()
            .filter_map(|(i, fr)| {
                let id = f.id_of(fr);
                (fr.info.pts != i as i64 || id != Some(i as u32))
                    .then(|| json!({ "index": i, "pts": fr.info.pts, "id": id }))
            })
            .collect();
        if d.frames.len() != n || !wrong.is_empty() {
            self.push(finding(
                "ids",
                "CODEC_FRAME_ID",
                Some(&f.name),
                format!(
                    "{} frames for {n} packets, {} not at their frame id",
                    d.frames.len(),
                    wrong.len()
                ),
                json!({ "frames": d.frames.len(), "packets": n, "wrong": first(wrong) }),
            ));
        }
        self.t3(f, &d.frames, "full");
    }

    /// Where `bitExact` is declared and the fixture has a reference: each frame's digest is
    /// the reference's for its pts (T3).
    fn t3(&mut self, f: &Fixture, frames: &[Frame], at: &str) {
        let Some(r) = f.reference.as_ref().filter(|_| self.declared.bit_exact) else {
            return;
        };
        let differ: Vec<Value> = frames
            .iter()
            .filter(|fr| {
                let want = usize::try_from(fr.info.pts)
                    .ok()
                    .and_then(|i| r.frames.get(i));
                want != Some(&(r.digest)(&fr.data))
            })
            .map(|fr| json!(fr.info.pts))
            .collect();
        if !differ.is_empty() {
            self.push(finding(
                "bitExact",
                "CODEC_NOT_BIT_EXACT",
                Some(&f.name),
                format!(
                    "it declares bitExact; {} frame(s) differ from the T3 reference ({at})",
                    differ.len()
                ),
                json!({ "pts": first(differ), "decode": at }),
            ));
        }
    }

    /// The frames tried: each key frame and the one after it, the middle and the last.
    fn targets(f: &Fixture) -> Vec<usize> {
        let n = f.packets.len();
        let mut t: Vec<usize> = f
            .packets
            .iter()
            .enumerate()
            .filter(|(_, p)| p.info.keyframe)
            .flat_map(|(i, _)| [i, i + 1])
            .chain([n / 2, n.saturating_sub(1)])
            .filter(|i| *i < n)
            .collect();
        t.sort_unstable();
        t.dedup();
        if t.len() > SEEKS {
            // Keep the spread: the first, the last and evenly between.
            let step = t.len() as f64 / SEEKS as f64;
            t = (0..SEEKS).map(|k| t[(k as f64 * step) as usize]).collect();
            t.push(n - 1);
            t.dedup();
        }
        t
    }

    /// Where a session must start to show frame `k` at the declared cost.
    fn start(f: &Fixture, cost: SeekCost, k: usize) -> usize {
        match cost {
            SeekCost::Frame => k,
            SeekCost::Keyframe => (0..=k)
                .rev()
                .find(|&i| f.packets[i].info.keyframe)
                .unwrap_or(0),
            SeekCost::Stream => 0,
        }
    }

    fn seek(&mut self, f: &Fixture) {
        let Some(cost) = self.declared.seek_cost else {
            return;
        };
        let mut over = Vec::new();
        for k in Self::targets(f) {
            let from = Self::start(f, cost, k);
            let Some((d, _)) =
                self.session_decode(f, &f.packets[from..=k], "seek", "CODEC_SEEK_OVER_COST")
            else {
                return;
            };
            let shown = d.frames.iter().find(|fr| fr.info.pts == k as i64);
            let id = shown.and_then(|fr| f.id_of(fr));
            if id != Some(k as u32) {
                over.push(json!({ "frame": k, "from": from, "id": id }));
            } else if let Some(fr) = shown {
                self.t3(f, std::slice::from_ref(fr), "seek");
            }
        }
        if !over.is_empty() {
            self.push(finding(
                "seek",
                "CODEC_SEEK_OVER_COST",
                Some(&f.name),
                format!(
                    "{} frame(s) did not decode from where seekCost {cost:?} starts",
                    over.len()
                ),
                json!({ "seekCost": cost, "frames": first(over) }),
            ));
        }
    }

    /// Truncated and corrupt input: frames or a typed error, never a crash, hang or protocol
    /// break; and the backend decodes the fixture again afterwards.
    fn robust(&mut self, f: &Fixture) {
        for bad in [truncated(f), corrupt(f)] {
            let cancel = CancelToken::new();
            let result = self
                .subject
                .open(&bad, &cancel)
                .and_then(|mut s| decode(s.as_mut(), &bad.packets).map(|_| ()));
            match result {
                Err(e) if broken(&e) => {
                    let what = format!("{} input was not survived", bad.name);
                    self.failed("robust", &e.code, &bad, &what, &e);
                }
                _ => {
                    // The first GOP of the good fixture, on a fresh session.
                    let again = f.packets.len().min(super::fixtures::GOP as usize);
                    if self
                        .session_decode(f, &f.packets[..again], "robust", "CODEC_NOT_SURVIVED")
                        .is_none()
                    {
                        return;
                    }
                }
            }
        }
    }

    /// A session receiving when the cancel lands answers `JOB_CANCELLED` within 2 s; then the
    /// backend stops within 2 s.
    fn cancel(&mut self, f: &Fixture) {
        let cancel = CancelToken::new();
        let at: Arc<Mutex<Option<Instant>>> = Arc::default();
        let opened = self
            .subject
            .open(f, &cancel)
            .map(|mut s| cancelled_in(s.as_mut(), f, &cancel, &at));
        let slow = match opened {
            Ok(slow) => slow,
            Err(e) => {
                self.failed("cancel", "JOB_NOT_CANCELLED", f, "no session to cancel", &e);
                return;
            }
        };
        if let Some(why) = slow {
            self.push(finding(
                "cancel",
                "JOB_NOT_CANCELLED",
                Some(&f.name),
                why,
                json!({ "limitMs": CANCEL_LIMIT.as_millis() as u64 }),
            ));
        }
        let t = Instant::now();
        let stopped = self.subject.stop();
        let took = t.elapsed();
        if stopped.is_err() || took > CANCEL_LIMIT {
            let why = stopped.err().map(|e| e.message).unwrap_or_default();
            self.push(finding(
                "cancel",
                "JOB_NOT_CANCELLED",
                Some(&f.name),
                format!(
                    "the backend did not stop within 2 s of its shutdown ({} ms) {why}",
                    took.as_millis()
                ),
                json!({ "ms": took.as_millis() as u64, "limitMs": CANCEL_LIMIT.as_millis() as u64 }),
            ));
        }
    }
}

/// Cancels `cancel` [`CANCEL_AFTER`] into the receiving and reads until the session answers
/// `JOB_CANCELLED`: `Some(why)` when that took over [`CANCEL_LIMIT`] from the cancel or the
/// session never answered it.
fn cancelled_in(
    s: &mut dyn Session,
    f: &Fixture,
    cancel: &CancelToken,
    at: &Arc<Mutex<Option<Instant>>>,
) -> Option<String> {
    let half = &f.packets[..f.packets.len().div_ceil(2)];
    if let Err(e) = guarded(|| s.send(half)) {
        return (!cancelled(&e)).then(|| format!("the session failed before the cancel: {e}"));
    }
    let (token, stamp) = (cancel.clone(), Arc::clone(at));
    let timer = std::thread::spawn(move || {
        // wall-clock: the cancel lands while the session is receiving.
        std::thread::sleep(CANCEL_AFTER);
        *stamp.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
        token.cancel(CancelReason::Cancel);
    });
    let since = || {
        at.lock()
            .unwrap_or_else(|p| p.into_inner())
            .map(|t| t.elapsed())
    };
    let outcome = loop {
        let got = guarded(|| s.receive());
        let after = since();
        match got {
            Err(e) if cancelled(&e) => {
                let took = after.unwrap_or_default();
                break (took > CANCEL_LIMIT)
                    .then(|| format!("the cancel took {} ms to answer", took.as_millis()));
            }
            Err(e) => break Some(format!("the cancelled session failed otherwise: {e}")),
            Ok(_) => {}
        }
        if after.is_some_and(|t| t > CANCEL_LIMIT) {
            let ms = after.unwrap_or_default().as_millis();
            break Some(format!("no JOB_CANCELLED {ms} ms after the cancel"));
        }
        // wall-clock: polls the session between reads until the cancel is answered.
        std::thread::sleep(Duration::from_millis(1));
    };
    let _ = timer.join();
    outcome
}

fn cancelled(e: &JobError) -> bool {
    root_code(e) == "JOB_CANCELLED"
}

/// The first few of a list (a finding's details stay small).
pub(super) fn first(v: Vec<Value>) -> Value {
    Value::Array(v.into_iter().take(4).collect())
}
