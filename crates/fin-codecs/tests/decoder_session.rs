//! Hardware decoder sessions and `DECODER_HUNG` (6B-2 plan Decisions 3a and 9, Task 5), with
//! fakes: a non-`Send` decoder kept on its thread, a hang or a removed device falling back with
//! the packets since the last sync sample replayed, the replay buffer's caps answering a typed
//! `Restart` (and `FrameReader` re-seeking), a second hang, cancel, drop, the retire flag, and
//! which decoders open inside a session at all.

use std::io::Cursor;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::testing::fake::{DecodeBehaviour, FakeDecoderBackend};
use fin_codecs::{
    AdapterBinding, BackendId, DeadlineRule, DecodedFrame, DecoderBackend, DecoderConfig,
    DecoderFactory, DecoderHangs, DecoderSession, EncoderBackend, FrameReader, LocalDecoder, Plane,
    ProbeResult, VideoDecoder, open_decoder, opens_in_session,
};
use fin_container::{Demuxer, Limits, VideoTrack};
use fin_core::{CoreError, Rational};
use fin_media::jobs::AdapterId;
use fin_media::{ColourTags, PixelFormat, Size, VideoCodec};

/// Short enough for tests, long enough for a loaded host's healthy calls.
const SHORT: DeadlineRule = DeadlineRule {
    floor: Duration::from_millis(400),
    frames: 0,
};
const LONG: DeadlineRule = DeadlineRule {
    floor: Duration::from_secs(60),
    frames: 0,
};

fn clip(frames: u32, rate: i64) -> Vec<u8> {
    pattern_clip(&ClipSpec {
        frames,
        rate: Rational::from_int(rate),
        keyint: 10,
        ..ClipSpec::default()
    })
    .unwrap()
}

fn track() -> VideoTrack {
    let demux = Demuxer::open(Cursor::new(clip(2, 30)), &Limits::default()).unwrap();
    demux.video().cloned().unwrap()
}

fn fake(name: &'static str, b: DecodeBehaviour) -> Arc<FakeDecoderBackend> {
    FakeDecoderBackend::new(name, name != "dav1d", &[VideoCodec::Av1])
        .behaving(b)
        .arc()
}

fn factories(fakes: &[&Arc<FakeDecoderBackend>]) -> Vec<DecoderFactory> {
    fakes
        .iter()
        .map(|f| DecoderFactory::of((*f).clone() as Arc<dyn DecoderBackend>))
        .collect()
}

fn session_with(
    fakes: &[&Arc<FakeDecoderBackend>],
    rule: DeadlineRule,
    hangs: &DecoderHangs,
) -> DecoderSession {
    let t = track();
    DecoderSession::spawn_for_test(factories(fakes), &DecoderConfig::new(&t), rule, hangs).unwrap()
}

fn session(fakes: &[&Arc<FakeDecoderBackend>], rule: DeadlineRule) -> DecoderSession {
    session_with(fakes, rule, &DecoderHangs::default())
}

fn sent_pts(f: &FakeDecoderBackend) -> Vec<i64> {
    f.sent.lock().unwrap().iter().map(|(_, p)| *p).collect()
}

/// Sends packets `range` (a sync sample every `key_every`), draining after each; the pts out.
fn run(
    s: &mut DecoderSession,
    range: std::ops::Range<i64>,
    key_every: i64,
) -> Result<Vec<i64>, CoreError> {
    let mut out = Vec::new();
    for pts in range {
        s.send_sync(&[0], pts, pts % key_every == 0)?;
        while let Some(f) = s.receive()? {
            out.push(f.pts);
        }
    }
    Ok(out)
}

/// A decoder that is not `Send` (an `Rc`), recording the thread of every call.
struct RcDecoder {
    _not_send: Rc<()>,
    threads: Arc<Mutex<Vec<ThreadId>>>,
    queue: Vec<i64>,
}

fn frame(pts: i64) -> DecodedFrame {
    let plane = |w: u32, h: u32| Plane {
        data: vec![0; (w * h) as usize],
        stride: w as usize,
        width: w,
        height: h,
    };
    DecodedFrame {
        pts,
        format: PixelFormat::I420,
        size: Size::new(2, 2),
        planes: [plane(2, 2), plane(1, 1), plane(1, 1)],
        colour: ColourTags::BT709,
        hw: true,
        tone_mapped: None,
    }
}

impl RcDecoder {
    fn note(&self) {
        self.threads
            .lock()
            .unwrap()
            .push(std::thread::current().id());
    }
}

impl LocalDecoder for RcDecoder {
    fn send(&mut self, _data: &[u8], pts: i64) -> Result<(), CoreError> {
        self.note();
        self.queue.push(pts);
        Ok(())
    }
    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        self.note();
        Ok(self.queue.pop().map(frame))
    }
    fn finish(&mut self) -> Result<(), CoreError> {
        self.note();
        Ok(())
    }
    fn flush(&mut self) -> Result<(), CoreError> {
        self.note();
        self.queue.clear();
        Ok(())
    }
    fn backend(&self) -> BackendId {
        BackendId("d3d11va")
    }
}

#[test]
fn non_send_decoder_runs_on_its_thread() {
    let threads = Arc::new(Mutex::new(Vec::new()));
    let t = threads.clone();
    let f = DecoderFactory::new("d3d11va", true, move |_cfg| {
        t.lock().unwrap().push(std::thread::current().id());
        Ok(Box::new(RcDecoder {
            _not_send: Rc::new(()),
            threads: t.clone(),
            queue: Vec::new(),
        }) as Box<dyn LocalDecoder>)
    });
    let tr = track();
    let hangs = DecoderHangs::default();
    let mut s =
        DecoderSession::spawn_for_test(vec![f], &DecoderConfig::new(&tr), SHORT, &hangs).unwrap();
    // The session itself is `Send`: drive it from another thread.
    let out = std::thread::spawn(move || {
        let out = run(&mut s, 0..5, 5).unwrap();
        s.finish().unwrap();
        s.flush().unwrap();
        out
    })
    .join()
    .unwrap();
    assert_eq!(out, [0, 1, 2, 3, 4]);
    let seen = threads.lock().unwrap();
    assert!(seen.len() > 10);
    assert!(
        seen.iter().all(|&id| id == seen[0]),
        "every call on the session's thread"
    );
    assert_ne!(seen[0], std::thread::current().id());
}

#[test]
fn hang_falls_back_and_resumes_at_keyframe() {
    let hw = fake("d3d11va", DecodeBehaviour::HangAfter(5));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let hangs = DecoderHangs::default();
    let mut s = session_with(&[&hw, &sw], SHORT, &hangs);
    let started = Instant::now();
    // Sync samples at 0, 3, 6, 9: packet 5 hangs; 3, 4 and 5 are replayed into dav1d.
    let out = run(&mut s, 0..10, 3).unwrap();
    assert_eq!(
        out,
        (0..10).collect::<Vec<_>>(),
        "every frame once, in order"
    );
    assert_eq!(s.backend().0, "dav1d");
    assert_eq!(
        sent_pts(&sw),
        [3, 4, 5, 6, 7, 8, 9],
        "replay from the last sync sample"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(hangs.hung("d3d11va") && !hangs.hung("dav1d"));
}

#[test]
fn device_removed_falls_back_like_a_hang() {
    let hw = fake("d3d11va", DecodeBehaviour::RemovedAfter(2));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let mut s = session(&[&hw, &sw], LONG);
    let started = Instant::now();
    assert_eq!(run(&mut s, 0..6, 2).unwrap(), (0..6).collect::<Vec<_>>());
    assert_eq!(sent_pts(&sw), [2, 3, 4, 5]);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "no deadline to wait for"
    );
    // A removal on the fallback too is the session's second hang.
    let hw = fake("d3d11va", DecodeBehaviour::RemovedAfter(0));
    let sw = fake("dav1d", DecodeBehaviour::RemovedAfter(0));
    let mut s = session(&[&hw, &sw], LONG);
    let e = run(&mut s, 0..2, 2).unwrap_err();
    assert_eq!(e.code, "DECODER_HUNG", "{e:?}");
    assert_eq!(e.details["backend"], "dav1d");
}

#[test]
fn stall_falls_back_like_a_hang() {
    // A backend whose own wait on the GPU ran out (`GPU_UNAVAILABLE {reason: stalled}`, its
    // deadline shorter than the session's) is a hang: fallback and replay, no deadline waited.
    let hw = fake("d3d11va", DecodeBehaviour::StalledAfter(2));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let hangs = DecoderHangs::default();
    let mut s = session_with(&[&hw, &sw], LONG, &hangs);
    let started = Instant::now();
    assert_eq!(run(&mut s, 0..6, 2).unwrap(), (0..6).collect::<Vec<_>>());
    assert_eq!(sent_pts(&sw), [2, 3, 4, 5]);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(hangs.hung("d3d11va"), "recorded: the worker retires");
    // Any other `GPU_UNAVAILABLE` is the decoder's error, not a hang.
    let e = fin_codecs::stalled("d3d11va", Duration::from_millis(7));
    assert!(fin_codecs::is_gpu_hang(&e) && !fin_codecs::is_device_removed(&e));
    assert_eq!(e.details["stalledMs"], 7);
    assert!(fin_codecs::is_gpu_hang(&fin_codecs::device_removed(
        "d3d11va"
    )));
    let other = CoreError::new("GPU_UNAVAILABLE", "x")
        .with_details(serde_json::json!({ "reason": "adapterChanged" }));
    assert!(!fin_codecs::is_gpu_hang(&other));
}

#[test]
fn replay_buffer_cap_answers_restart() {
    // 600 packets past the sync sample: the buffer gives up, the hang answers `Restart`.
    let hw = fake("d3d11va", DecodeBehaviour::HangAfter(650));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let mut s = session(&[&hw, &sw], SHORT);
    let out = run(&mut s, 0..651, 1000).unwrap();
    assert_eq!(out.len(), 650, "packet 650 was never decoded");
    assert_eq!(
        s.take_restart(),
        Some(0),
        "send again from the sync sample at pts 0"
    );
    assert_eq!(s.take_restart(), None, "taken once");
    assert_eq!(s.backend().0, "dav1d");
    assert_eq!(sent_pts(&sw), Vec::<i64>::new(), "nothing replayed");
    // The caller sends again from the sync sample: every frame comes out again.
    let again = run(&mut s, 0..651, 1000).unwrap();
    assert_eq!(again, (0..651).collect::<Vec<_>>());
}

#[test]
fn replay_byte_cap_answers_restart() {
    // 64 MiB past the sync sample (three 30 MiB packets): the buffer gives up, the hang
    // answers `Restart` from the sync sample.
    let hw = fake("d3d11va", DecodeBehaviour::HangAfter(4));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let mut s = session(&[&hw, &sw], SHORT);
    let big = vec![0u8; 30 << 20];
    s.send_sync(&[0], 0, true).unwrap();
    for pts in 1..4 {
        s.send_sync(&big, pts, false).unwrap();
    }
    while s.receive().unwrap().is_some() {}
    s.send_sync(&[0], 4, false).unwrap();
    assert_eq!(s.take_restart(), Some(0));
    assert_eq!(sent_pts(&sw), Vec::<i64>::new(), "nothing replayed");
}

/// Frames handed out before a hang come out once, also when the replay passes a hidden frame
/// (no output) and a shown-again one (its own pts).
#[test]
fn replay_dedupes_over_hidden_and_shown_again_frames() {
    let hw = fake("d3d11va", DecodeBehaviour::HangAfter(5));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let mut s = session(&[&hw, &sw], SHORT);
    // 0 key, 1 hidden, 2 shows it again, 3 and 4 inter; packet 5 hangs.
    let packets: [&[u8]; 7] = [b"K", b"H", b"S", b"I", b"I", b"I", b"I"];
    let mut out = Vec::new();
    for (pts, p) in packets.iter().enumerate() {
        s.send_sync(p, pts as i64, pts == 0).unwrap();
        while let Some(f) = s.receive().unwrap() {
            out.push(f.pts);
        }
    }
    assert_eq!(out, [0, 2, 3, 4, 5, 6], "every shown frame once, in order");
    assert_eq!(
        sent_pts(&sw),
        [0, 1, 2, 3, 4, 5, 6],
        "replayed from the sync sample"
    );
}

#[test]
fn frame_reader_reseeks_on_restart() {
    // A 700-frame clip with one sync sample: the hardware fake hangs at packet 650.
    let caps = |b| {
        ProbeResult::new(
            vec![
                fake("d3d11va", b) as Arc<dyn DecoderBackend>,
                fake("dav1d", DecodeBehaviour::Correct) as Arc<dyn DecoderBackend>,
            ],
            Vec::<Arc<dyn EncoderBackend>>::new(),
        )
    };
    let file = pattern_clip(&ClipSpec {
        frames: 700,
        rate: Rational::from_int(240),
        keyint: 1000,
        preset: 12,
        ..ClipSpec::default()
    })
    .unwrap();
    for b in [
        DecodeBehaviour::HangAfter(650),
        DecodeBehaviour::HangAfter(20),
    ] {
        let mut r =
            FrameReader::open(Cursor::new(file.clone()), &Limits::default(), &caps(b)).unwrap();
        let mut last = None;
        for i in 0..700 {
            let f = r.frame(i).unwrap_or_else(|e| panic!("frame {i}: {e:?}"));
            assert!(
                last < Some(f.pts),
                "frame {i}: pts {} after {last:?}",
                f.pts
            );
            last = Some(f.pts);
        }
        assert_eq!(r.backend().0, "dav1d");
    }
}

#[test]
fn second_hang_is_decoder_hung() {
    let hw = fake("d3d11va", DecodeBehaviour::HangAfter(1));
    let sw = fake("dav1d", DecodeBehaviour::HangAfter(1));
    let mut s = session(&[&hw, &sw], SHORT);
    let e = run(&mut s, 0..4, 4).unwrap_err();
    assert_eq!(e.code, "DECODER_HUNG");
    assert_eq!(e.details["backend"], "dav1d");
    assert_eq!(e.details["adapter"], serde_json::Value::Null);
    assert_eq!(
        s.send(&[0], 9).unwrap_err().code,
        "DECODER_HUNG",
        "the session stays failed"
    );
}

#[test]
fn hang_without_candidate_is_decoder_hung() {
    let hw = fake("d3d11va", DecodeBehaviour::Hang);
    let t = track();
    let mut cfg = DecoderConfig::new(&t);
    let id = AdapterId {
        vendor_id: 0x1002,
        device_id: 0x7550,
        driver_major: None,
    };
    cfg.adapter = Some(AdapterBinding { id, luid: Some(7) });
    let hangs = DecoderHangs::default();
    let mut s = DecoderSession::spawn_for_test(factories(&[&hw]), &cfg, SHORT, &hangs).unwrap();
    let started = Instant::now();
    let e = s.send_sync(&[0], 0, true).unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(400));
    assert_eq!(e.code, "DECODER_HUNG");
    assert_eq!(e.details["backend"], "d3d11va");
    assert_eq!(
        e.details["adapter"],
        serde_json::json!({ "vendorId": 0x1002, "deviceId": 0x7550 })
    );
    assert!(e.fix.is_some());
}

#[test]
fn cancel_within_2s() {
    let hw = fake("d3d11va", DecodeBehaviour::Hang);
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let mut s = session(&[&hw, &sw], LONG);
    let token = Arc::new(AtomicBool::new(false));
    s.set_cancel(token.clone());
    let t = token.clone();
    let setter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        t.store(true, Ordering::SeqCst);
        Instant::now()
    });
    let e = s.send_sync(&[0], 0, true).unwrap_err();
    let took = setter.join().unwrap().elapsed();
    assert_eq!(e.code, "JOB_CANCELLED");
    assert!(
        took < Duration::from_secs(2),
        "answered {took:?} after the cancel"
    );
    assert_eq!(
        sent_pts(&sw),
        Vec::<i64>::new(),
        "a cancel is no hang: no fallback"
    );
}

/// A decoder whose drop blocks (a driver that never returns).
struct StuckDrop;

impl Drop for StuckDrop {
    fn drop(&mut self) {
        std::thread::sleep(Duration::from_secs(30));
    }
}

#[test]
fn drop_never_waits_on_a_hung_thread() {
    // A session whose thread is stuck in a call (the cancel ended the wait, not the call).
    let hw = fake("d3d11va", DecodeBehaviour::Hang);
    let mut s = session(&[&hw], LONG);
    let token = Arc::new(AtomicBool::new(true));
    s.set_cancel(token);
    assert_eq!(s.send(&[0], 0).unwrap_err().code, "JOB_CANCELLED");
    let at = Instant::now();
    drop(s);
    assert!(at.elapsed() < Duration::from_millis(200));
    // A decoder that blocks in its drop: the session's drop does not join its thread.
    let f = DecoderFactory::new("d3d11va", true, |_cfg| {
        struct D(#[allow(dead_code)] StuckDrop, Vec<i64>);
        impl LocalDecoder for D {
            fn send(&mut self, _d: &[u8], pts: i64) -> Result<(), CoreError> {
                self.1.push(pts);
                Ok(())
            }
            fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
                Ok(self.1.pop().map(frame))
            }
            fn finish(&mut self) -> Result<(), CoreError> {
                Ok(())
            }
            fn flush(&mut self) -> Result<(), CoreError> {
                Ok(())
            }
            fn backend(&self) -> BackendId {
                BackendId("d3d11va")
            }
        }
        Ok(Box::new(D(StuckDrop, Vec::new())) as Box<dyn LocalDecoder>)
    });
    let t = track();
    let hangs = DecoderHangs::default();
    let mut s =
        DecoderSession::spawn_for_test(vec![f], &DecoderConfig::new(&t), SHORT, &hangs).unwrap();
    s.send(&[0], 0).unwrap();
    let at = Instant::now();
    drop(s);
    assert!(at.elapsed() < Duration::from_millis(200));
}

#[test]
fn hang_sets_retire_flag() {
    let hw = fake("d3d11va", DecodeBehaviour::Hang);
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let hangs = DecoderHangs::default();
    assert!(!hangs.any());
    let mut s = session_with(&[&hw, &sw], SHORT, &hangs);
    assert_eq!(run(&mut s, 0..2, 2).unwrap(), [0, 1]);
    assert!(
        hangs.any(),
        "a worker in which a decoder hung retires after its job"
    );
    // A hang while opening counts too.
    let hw = fake("d3d11va", DecodeBehaviour::Correct);
    let hangs = DecoderHangs::default();
    let t = track();
    let stuck = DecoderFactory::new("d3d11va", true, |_cfg| {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
    let mut rest = factories(&[&hw]);
    rest.insert(0, stuck);
    let s = DecoderSession::spawn_for_test(rest, &DecoderConfig::new(&t), SHORT, &hangs).unwrap();
    assert_eq!(s.backend().0, "d3d11va", "the next candidate opened");
    assert!(hangs.any());
}

/// Open item of Task 5's review: after a hang, later decoders opened from the same caps (one
/// worker) skip the decoder that hung; caps of their own (another worker) do not.
#[test]
fn hung_session_decoder_not_opened_again() {
    let hw = fake("d3d11va", DecodeBehaviour::HangAfter(1));
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let caps = ProbeResult::new(
        vec![
            hw.clone() as Arc<dyn DecoderBackend>,
            sw.clone() as Arc<dyn DecoderBackend>,
        ],
        Vec::<Arc<dyn EncoderBackend>>::new(),
    );
    let t = track();
    // Opened from a derived `ProbeResult` (as a worker's job opens from its avoid set).
    let derived = caps.preferring(fin_media::backend::VendorClass::Gpu);
    let mut d = open_decoder(&DecoderConfig::new(&t), &derived).unwrap();
    d.send_sync(&[0], 0, true).unwrap();
    d.send_sync(&[0], 1, false).unwrap();
    assert_eq!(d.backend().0, "dav1d");
    assert!(
        caps.decoder_hangs().hung("d3d11va"),
        "shared by the derived caps"
    );
    let opened = hw.opened.load(Ordering::SeqCst);
    let mut again = open_decoder(&DecoderConfig::new(&t), &caps).unwrap();
    assert_eq!(again.backend().0, "dav1d");
    again.send(&[0], 0).unwrap();
    assert_eq!(
        hw.opened.load(Ordering::SeqCst),
        opened,
        "d3d11va not opened again"
    );
    assert_eq!(
        send_threads(&sw).last().map(String::as_str),
        Some(this_thread().as_str())
    );
    let fresh = ProbeResult::new(
        vec![
            hw.clone() as Arc<dyn DecoderBackend>,
            sw as Arc<dyn DecoderBackend>,
        ],
        Vec::<Arc<dyn EncoderBackend>>::new(),
    );
    assert_eq!(
        open_decoder(&DecoderConfig::new(&t), &fresh)
            .unwrap()
            .backend()
            .0,
        "d3d11va"
    );
}

/// The thread every `send` of `f` ran on.
fn send_threads(f: &FakeDecoderBackend) -> Vec<String> {
    f.sent
        .lock()
        .unwrap()
        .iter()
        .map(|(t, _)| t.clone())
        .collect()
}

fn open_one(f: &Arc<FakeDecoderBackend>) -> Box<dyn VideoDecoder> {
    let p = ProbeResult::new(
        vec![f.clone() as Arc<dyn DecoderBackend>],
        Vec::<Arc<dyn EncoderBackend>>::new(),
    );
    let t = track();
    open_decoder(&DecoderConfig::new(&t), &p).unwrap()
}

fn this_thread() -> String {
    std::thread::current().name().unwrap().to_owned()
}

#[test]
fn software_decoders_have_no_session() {
    for b in fin_media::backend::BACKENDS {
        assert_eq!(opens_in_session(b.name), b.name == "d3d11va", "{}", b.name);
    }
    let sw = fake("dav1d", DecodeBehaviour::Correct);
    let mut d = open_one(&sw);
    d.send(&[0], 0).unwrap();
    assert_eq!(send_threads(&sw), [this_thread()]);
}

#[test]
fn mf_and_videotoolbox_have_no_session() {
    for name in ["mf-ms", "mf-hw", "videotoolbox"] {
        let os = fake(name, DecodeBehaviour::Correct);
        let mut d = open_one(&os);
        d.send(&[0], 0).unwrap();
        assert_eq!(send_threads(&os), [this_thread()], "{name}");
    }
    // `d3d11va` alone opens on a session's thread.
    let hw = fake("d3d11va", DecodeBehaviour::Correct);
    let mut d = open_one(&hw);
    d.send(&[0], 0).unwrap();
    assert_eq!(d.backend().0, "d3d11va");
    assert_eq!(send_threads(&hw), ["fin-decoder"]);
}

/// A session opened from a shared track holds that track, not a copy of it (#602): the
/// sample table of a long clip is tens of megabytes.
#[test]
fn a_session_shares_its_track() {
    let t = Arc::new(track());
    let hw = fake("d3d11va", DecodeBehaviour::Correct);
    let s = DecoderSession::spawn_for_test(
        factories(&[&hw]),
        &DecoderConfig::shared(&t),
        LONG,
        &DecoderHangs::default(),
    )
    .unwrap();
    assert_eq!(
        Arc::strong_count(&t),
        2,
        "the session holds the shared track"
    );
    drop(s);
}
