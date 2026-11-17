//! The worker binds its decoders to the compositor's adapter (plan 6B-1 Task 6, arch §27.3):
//! once its GPU is open, the backends a job opens from carry that adapter's binding, and a
//! Media Foundation decoder opened with it makes its D3D11 device on the same LUID.

use super::*;

fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

#[test]
fn decoder_device_on_compositor_adapter() {
    let mut family = MediaFamily::new(true);
    let warm = &mut family.state;
    assert_eq!(
        warm.backends.adapter(),
        None,
        "no GPU yet: the OS's default adapter"
    );
    let luid = match look::gpu(warm) {
        Ok(g) => g.gpu.luid(),
        Err(e) => return skip(&format!("no GPU here ({})", e.code)),
    };
    let Some(luid) = luid else {
        return skip("the compositor is not on D3D12 (no LUID)");
    };
    let bound = warm.backends.adapter().expect("bound once the GPU is open");
    assert_eq!(bound.luid, Some(luid));
    // A new job's backends keep the binding.
    warm.use_avoid(BackendAvoid::default());
    assert_eq!(warm.backends.adapter(), Some(bound));
    if !fin_codecs::mf::decodes(fin_media::VideoCodec::Av1) {
        return skip("no AV1 Video Extension on this machine");
    }
    let file = fin_codecs::fixture::pattern_clip(&fin_codecs::fixture::ClipSpec {
        frames: 1,
        ..Default::default()
    })
    .unwrap();
    let d = fin_container::Demuxer::open(std::io::Cursor::new(file), &Default::default()).unwrap();
    let t = d.video().cloned().unwrap();
    let mut cfg = fin_codecs::DecoderConfig::new(&t);
    cfg.adapter = Some(bound);
    let dec = fin_codecs::mf::testing::open(&cfg).unwrap();
    assert_eq!(
        dec.device_luid(),
        Some(luid),
        "the decoder's device is the compositor's adapter"
    );
}
