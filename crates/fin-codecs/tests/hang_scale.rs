//! `ENCODER_HUNG`'s deadline scales with the process's QoS class (spec 5 §6.2, Gitea #84): the
//! process registers its scale ([`fin_codecs::set_hang_scale_source`]) and every check reads it,
//! so a promotion to utility shortens the deadline of a session already running; a VM gate
//! check's deadline is the one it never scales. Its own test binary: the source is process-wide
//! and set once.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use fin_codecs::fixture::{ClipSpec, encode_all, fixture_config};
use fin_codecs::testing::fake::{EncodeBehaviour, FakeEncoderBackend};
use fin_codecs::{EncoderBackend, ProbeResult, RawFrame, open_encoder};
use fin_media::Size;
use fin_media::VideoCodec::H264;
use fin_media::backend::EncodePurpose;

static SCALE: AtomicU32 = AtomicU32::new(1);

fn scale() -> u32 {
    SCALE.load(Ordering::SeqCst)
}

const BASE: Duration = Duration::from_millis(200);

/// Encodes into one encoder that hangs in its second `send`; the time to `ENCODER_HUNG`.
fn time_to_hung() -> Duration {
    let fake = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .behaving(EncodeBehaviour::HangAfter(1))
        .arc();
    let p = ProbeResult::new(vec![], vec![fake as Arc<dyn EncoderBackend>]);
    let mut c = fixture_config(
        &ClipSpec {
            size: Size::new(64, 64),
            ..ClipSpec::default()
        },
        H264,
    );
    c.purpose = EncodePurpose::Proxy;
    let mut s = open_encoder(&c, &p).unwrap().with_hang_deadline(BASE);
    let t = Instant::now();
    let frame = |_| {
        RawFrame::i420(
            Size::new(64, 64),
            vec![16; 64 * 64],
            vec![128; 32 * 32],
            vec![128; 32 * 32],
        )
    };
    let e = encode_all(&mut s, 20, frame).unwrap_err();
    assert_eq!(e.code, "ENCODER_HUNG");
    t.elapsed()
}

/// One test: the scale is process-wide.
#[test]
fn hang_deadline_follows_the_registered_scale() {
    assert_eq!(fin_codecs::hang_scale(), 1, "no source: unscaled");
    fin_codecs::set_hang_scale_source(scale);
    assert_eq!(fin_codecs::scaled_hang_deadline(BASE), BASE);

    // Background: ×10 here.
    SCALE.store(10, Ordering::SeqCst);
    assert_eq!(fin_codecs::scaled_hang_deadline(BASE), BASE * 10);
    let slow = time_to_hung();
    assert!(slow >= BASE * 10, "{slow:?}");

    // Promoted while the encoder hangs: the running session takes the utility deadline.
    let promote = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(300));
        SCALE.store(1, Ordering::SeqCst);
    });
    let promoted = time_to_hung();
    promote.join().unwrap();
    assert!(promoted < BASE * 8, "{promoted:?}");

    // A VM's gate session check (#228) is waited for a fixed 8 s at any scale: a test worker's
    // `FIN_TEST_HANG_SCALE` (150 under vitest) times macOS background QoS (×20) included.
    for s in [1, 20, 150, 150 * 20] {
        SCALE.store(s, Ordering::SeqCst);
        assert_eq!(fin_codecs::hang_scale(), s);
        assert_eq!(fin_codecs::vm_gate_check_deadline(), Duration::from_secs(8));
    }
}
