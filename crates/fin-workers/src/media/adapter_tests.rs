//! The worker binds its decoders to the compositor's adapter (plan 6B-1 Task 6, arch §27.3):
//! once its GPU is open, the backends a job opens from carry that adapter's binding, so a Media
//! Foundation decoder opened through them (`open_decoder`, no adapter in its config) makes its
//! D3D11 device on the same LUID; a dropped GPU unbinds them.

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
    // No GPU yet: the OS's high-performance adapter (Windows: the backends are its).
    let before = warm.backends.adapter();
    let luid = match look::gpu(warm) {
        Ok(g) => g.gpu.luid(),
        Err(e) => return skip(&format!("no GPU here ({})", e.code)),
    };
    let Some(luid) = luid else {
        return skip("the compositor is not on D3D12 (no LUID)");
    };
    let bound = warm.backends.adapter().expect("bound once the GPU is open");
    assert_eq!(bound.luid, Some(luid));
    eprintln!("before the GPU: {before:?}; the compositor's: {bound:?}");
    // The worker's own backends are Media Foundation's of that adapter (Task 8): Microsoft's
    // AVC DX12 encoder sits between the vendor's and Microsoft's software MFT where it is
    // installed (6E Task 33; a hosted Windows runner has it, #228).
    let names: Vec<_> = warm
        .probe
        .encoders()
        .iter()
        .map(|e| e.entry().name)
        .filter(|n| *n != "mf-dx12")
        .collect();
    assert_eq!(names, ["mf-hw", "mf-ms", "svt-av1"]);
    assert_eq!(
        warm.probe.encoders()[0].adapter().and_then(|a| a.luid),
        Some(luid)
    );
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
    // Through the registry, with a config that names no adapter: the job's backends bind it.
    let dec =
        fin_codecs::open_decoder(&fin_codecs::DecoderConfig::new(&t), &warm.backends).unwrap();
    assert_eq!(dec.backend().0, "mf-ms");
    assert_eq!(
        dec.device_luid(),
        Some(luid),
        "the decoder's device is the compositor's adapter"
    );
    drop(dec);
    // A report probed on this adapter stays while the binding does not change.
    warm.report = Some(fin_codecs::probe::Report {
        codecs: Vec::new(),
        audio: Vec::new(),
        encoders: Vec::new(),
        excluded: Vec::new(),
        dropped: Vec::new(),
        provisional: false,
        took: std::time::Duration::ZERO,
    });
    warm.use_avoid(BackendAvoid::default());
    assert!(warm.report.is_some(), "the same adapter keeps its report");
    // A dropped GPU unbinds the next job's backends (the OS's default adapter again), and the
    // report probed on the compositor's adapter goes with them.
    warm.gpu = None;
    warm.use_avoid(BackendAvoid::default());
    assert!(warm.report.is_none(), "another adapter's report is dropped");
    assert_eq!(warm.backends.adapter(), None);
    assert_eq!(
        warm.probe.adapter(),
        before,
        "the default adapter's backends again"
    );
}
