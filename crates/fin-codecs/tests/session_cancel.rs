//! An encoder session's opt-in cancel (6E plan Task 11 review): with `with_cancel`, a cancel ends
//! a wait on an encoder stuck in a call (a full command queue, the end of the stream, a `config`
//! answer) within the session's poll interval, not its `ENCODER_HUNG` deadline. The stuck thread
//! is left behind as a hung one is (never joined), and the session answers `JOB_CANCELLED`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fin_codecs::fixture::{ClipSpec, fixture_config};
use fin_codecs::testing::fake::{EncodeBehaviour, FakeEncoderBackend};
use fin_codecs::{
    DecoderBackend, EncoderBackend, EncoderSession, Fed, Output, ProbeResult, RawFrame,
    open_encoder,
};
use fin_core::CoreError;
use fin_media::backend::EncodePurpose;
use fin_media::{Size, VideoCodec};

/// Long enough that only the cancel can end the wait.
const DEADLINE: Duration = Duration::from_secs(60);

fn session(b: EncodeBehaviour, cancel: Option<Arc<AtomicBool>>) -> EncoderSession {
    let fake = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
        .behaving(b)
        .arc();
    let p = ProbeResult::new(
        Vec::<Arc<dyn DecoderBackend>>::new(),
        vec![fake as Arc<dyn EncoderBackend>],
    );
    let mut c = fixture_config(
        &ClipSpec {
            size: Size::new(64, 64),
            ..ClipSpec::default()
        },
        VideoCodec::H264,
    );
    c.purpose = EncodePurpose::Export;
    let s = open_encoder(&c, &p).unwrap().with_hang_deadline(DEADLINE);
    match cancel {
        Some(t) => s.with_cancel(t),
        None => s,
    }
}

fn frame() -> RawFrame {
    RawFrame::i420(
        Size::new(64, 64),
        vec![16; 64 * 64],
        vec![128; 32 * 32],
        vec![128; 32 * 32],
    )
}

/// Sets the token after `after`, and gives the time it was set.
fn cancel_in(after: Duration) -> (Arc<AtomicBool>, std::thread::JoinHandle<Instant>) {
    let token = Arc::new(AtomicBool::new(false));
    let t = token.clone();
    let set = std::thread::spawn(move || {
        std::thread::sleep(after);
        t.store(true, Ordering::SeqCst);
        Instant::now()
    });
    (token, set)
}

fn cancelled_soon(r: Result<(), CoreError>, set: std::thread::JoinHandle<Instant>) {
    let ended = Instant::now();
    let at = set.join().unwrap();
    let e = r.unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    let took = ended.saturating_duration_since(at);
    assert!(
        took < Duration::from_secs(1),
        "answered {took:?} after the cancel"
    );
}

/// Frames into an encoder stuck in `send`: the queue fills and `send` waits, until the cancel.
#[test]
fn cancel_ends_a_send_stuck_on_a_hung_encoder() {
    let (token, set) = cancel_in(Duration::from_millis(300));
    let mut s = session(EncodeBehaviour::HangAfter(2), Some(token));
    let r = (0..20).try_for_each(|i| {
        assert_eq!(s.send(frame(), i, i == 0)?, Fed::Accepted);
        while let Output::Packet(_) = s.receive()? {}
        Ok(())
    });
    cancelled_soon(r, set);
}

/// `finish` on an encoder that never ends the stream: `receive` waits, until the cancel.
#[test]
fn cancel_ends_the_wait_for_the_end_of_the_stream() {
    let (token, set) = cancel_in(Duration::from_millis(300));
    let mut s = session(EncodeBehaviour::StallAfter(1), Some(token));
    let r = (|| {
        for i in 0..3 {
            s.send(frame(), i, i == 0)?;
        }
        s.finish()?;
        loop {
            if s.receive()? == Output::End {
                return Ok(());
            }
        }
    })();
    cancelled_soon(r, set);
}

/// A session opted in whose token is never set is unchanged: every frame comes out.
#[test]
fn without_a_cancel_the_session_is_unchanged() {
    let token = Arc::new(AtomicBool::new(false));
    let mut s = session(EncodeBehaviour::Correct, Some(token));
    let mut got = Vec::new();
    for i in 0..10 {
        s.send(frame(), i, i == 0).unwrap();
        while let Output::Packet(p) = s.receive().unwrap() {
            got.push(p.pts);
        }
    }
    s.finish().unwrap();
    loop {
        match s.receive().unwrap() {
            Output::Packet(p) => got.push(p.pts),
            Output::End => break,
            o => panic!("{o:?}"),
        }
    }
    assert_eq!(got, (0..10).collect::<Vec<_>>());
    assert!(s.config().is_ok());
}
