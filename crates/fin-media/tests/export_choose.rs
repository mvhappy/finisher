//! Sizes, H.264 levels and the export encoder choice (6E plan Task 3; Decisions 3, 5, 7; spec
//! §6.2, §9.2).

use fin_core::{CoreError, Rational};
use fin_media::backend::{EncodePurpose, VendorClass};
use fin_media::export::choose::{self, CapsView, ExportEncoders, Os};
use fin_media::export::fit::{self, Viewport};
use fin_media::export::template::{self, FormatTemplate};
use fin_media::jobs::{
    AudioCodecCaps, CapBackend, CapLevel, CapSupport, CodecCapabilities, CodecCaps, Direction,
    EncoderCaps, Guidance, GuidanceCode, LegacyCodecCaps, LegacyMediaCapabilities,
    LegacyWorkerInfo, MediaCapabilities, WorkerInfo, WorkerSandbox,
};
use fin_media::{AudioCodec, Size, VideoCodec};
use serde_json::json;

fn size(width: u32, height: u32) -> Size {
    Size { width, height }
}

fn r(num: i64, den: i64) -> Rational {
    Rational::new(num, den).unwrap()
}

fn t(name: &str) -> &'static FormatTemplate {
    template::find(name).unwrap()
}

fn vp(frame: Size, x: u32, y: u32, width: u32, height: u32) -> Viewport {
    Viewport {
        frame,
        x,
        y,
        width,
        height,
    }
}

// ---- fit ----

#[test]
fn fit_same_aspect_no_bars() {
    let hd = size(1920, 1080);
    for timeline in [size(1920, 1080), size(3840, 2160), size(1280, 720)] {
        let v = fit::fit_inside(timeline, hd);
        assert_eq!(v, vp(hd, 0, 0, 1920, 1080), "{timeline:?}");
        assert!(!v.has_bars(), "{timeline:?}");
    }
    // Within one pixel after rounding to even: no bars.
    let v = fit::fit_inside(size(1080, 1921), size(1080, 1920));
    assert_eq!(v, vp(size(1080, 1920), 0, 0, 1080, 1920));
    assert!(!v.has_bars());
}

#[test]
fn fit_16x9_into_9x16_letterboxed() {
    let frame = size(1080, 1920);
    let v = fit::fit_inside(size(1920, 1080), frame);
    assert_eq!(v, vp(frame, 0, 656, 1080, 608));
    assert!(v.has_bars());
    // And the other way: 9:16 pillarboxed in 16:9.
    let hd = size(1920, 1080);
    assert_eq!(
        fit::fit_inside(size(1080, 1920), hd),
        vp(hd, 656, 0, 608, 1080)
    );
}

#[test]
fn fit_odd_rounded_to_even() {
    let frame = size(1080, 1920);
    // 1080 × 719/1279 = 607.13…: the nearest even height is 608.
    assert_eq!(
        fit::fit_inside(size(1279, 719), frame),
        vp(frame, 0, 656, 1080, 608)
    );
    // 4:3 into 9:16: 810 high, centred at 555, moved to the even 554 so chroma sites align.
    assert_eq!(
        fit::fit_inside(size(1440, 1080), frame),
        vp(frame, 0, 554, 1080, 810)
    );
    for (tw, th) in [(1001, 333), (333, 1001), (7, 5), (1919, 1081), (4096, 17)] {
        let v = fit::fit_inside(size(tw, th), frame);
        assert!(
            v.width.is_multiple_of(2) && v.height.is_multiple_of(2),
            "{tw}x{th}: {v:?}"
        );
        assert!(
            v.x.is_multiple_of(2) && v.y.is_multiple_of(2),
            "{tw}x{th}: {v:?}"
        );
        assert!(v.width >= 2 && v.height >= 2, "{tw}x{th}: {v:?}");
        assert!(
            v.x + v.width <= 1080 && v.y + v.height <= 1920,
            "{tw}x{th}: {v:?}"
        );
    }
}

#[test]
fn timeline_size_even_down() {
    let web = t("av1-web");
    assert_eq!(
        fit::output_size(web, size(1919, 1081)).unwrap(),
        size(1918, 1080)
    );
    assert_eq!(
        fit::output_size(web, size(1080, 1920)).unwrap(),
        size(1080, 1920)
    );
    // A fixed template is its own size whatever the timeline.
    assert_eq!(
        fit::output_size(t("social-9x16-1080p"), size(1919, 1081)).unwrap(),
        size(1080, 1920)
    );
}

fn unsupported(e: &CoreError, reason: &str) {
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{e:?}");
    assert_eq!(e.details["reason"], reason, "{e:?}");
}

#[test]
fn av1_too_small_refused() {
    let web = t("av1-web");
    assert_eq!(fit::output_size(web, size(64, 64)).unwrap(), size(64, 64));
    for small in [size(63, 64), size(640, 65 - 2), size(1, 1)] {
        let e = fit::output_size(web, small).unwrap_err();
        unsupported(&e, "size");
        assert_eq!(e.details["template"], "av1-web");
        assert_eq!(e.details["missing"][0]["reason"], "size");
    }
    unsupported(
        &fit::output_size(web, size(8194, 1080)).unwrap_err(),
        "size",
    );
}

#[test]
fn bitrate_per_pixel_clamped() {
    let web = t("av1-web");
    // 0.1 bit a pixel a frame: 1920 × 1080 × 30 / 10.
    assert_eq!(fit::bitrate(web, size(1920, 1080), r(30, 1)), 6_220_800);
    // 29.97: floor(1920 × 1080 × 30000 / 1001 / 10).
    assert_eq!(
        fit::bitrate(web, size(1920, 1080), r(30000, 1001)),
        6_214_585
    );
    assert_eq!(fit::bitrate(web, size(640, 360), r(30, 1)), 2_000_000);
    assert_eq!(fit::bitrate(web, size(3840, 2160), r(60, 1)), 16_000_000);
    // A plain VBR template ignores size and rate.
    assert_eq!(
        fit::bitrate(t("social-9x16-1080p"), size(64, 64), r(120, 1)),
        12_000_000
    );
}

#[test]
fn bitrate_unvalidated_min_above_max_does_not_panic() {
    // A template deserialised without `validate` (a worker reading params) may have min > max.
    let mut bad = t("av1-web").clone();
    if let fin_media::export::template::RcRule::VbrPerPixel {
        min_bps, max_bps, ..
    } = &mut bad.video.rc
    {
        (*min_bps, *max_bps) = (9_000_000, 3_000_000);
    } else {
        panic!("av1-web is per-pixel");
    }
    assert_eq!(fit::bitrate(&bad, size(1920, 1080), r(30, 1)), 3_000_000);
}

#[test]
fn h264_level_table() {
    let level = |w, h, rate, bps| fit::h264_level(size(w, h), rate, bps);
    let ok = |w, h, rate, bps| level(w, h, rate, bps).unwrap().to_string();
    assert_eq!(ok(1080, 1920, r(30, 1), 12_000_000), "4.0");
    assert_eq!(ok(1080, 1920, r(60, 1), 12_000_000), "4.2");
    assert_eq!(ok(1920, 1080, r(30, 1), 20_000_000), "4.0");
    assert_eq!(ok(3840, 2160, r(30, 1), 45_000_000), "5.1");
    // 129,600 macroblocks, 7,776,000 a second.
    assert_eq!(ok(7680, 4320, r(60, 1), 100_000_000), "6.1");
    assert_eq!(level(7680, 4320, r(60, 1), 1).unwrap().idc, 61);
    // The bitrate alone moves the level: 4.0 allows 25 Mb/s for High (20,000 × 1250).
    assert_eq!(ok(1920, 1080, r(30, 1), 25_000_000), "4.0");
    assert_eq!(ok(1920, 1080, r(30, 1), 25_000_001), "4.1");
    // A.3.1's side limit alone: 8192×64 is 2,048 macroblocks (MaxFS from 3.1), but its 512-
    // macroblock width needs 8 · MaxFS ≥ 262,144, first met by 5.1's 36,864.
    assert_eq!(ok(8192, 64, r(24, 1), 1_000_000), "5.1");
    // Small frames start at 1.
    assert_eq!(ok(176, 144, r(15, 1), 64_000), "1.0");
    // 29.97 is exact: 1080p at 30000/1001 fits 4.0's 245,760 macroblocks a second.
    assert_eq!(ok(1920, 1080, r(30000, 1001), 12_000_000), "4.0");
    // 262,144 macroblocks pass level 6.2's MaxFS of 139,264.
    let e = level(8192, 8192, r(60, 1), 12_000_000).unwrap_err();
    unsupported(&e, "level");
    assert_eq!(e.details["missing"][0]["codec"], "h264");
    // Above 6.2's 800 Mb/s × 1.25.
    unsupported(
        &level(1920, 1080, r(30, 1), 1_000_000_001).unwrap_err(),
        "level",
    );
}

// ---- choose ----

fn worker_v1() -> LegacyWorkerInfo {
    LegacyWorkerInfo {
        version: "0.0.0".into(),
        render_version: 2,
        sandbox: WorkerSandbox::None,
        shader_digest: None,
    }
}

fn v1(rows: Vec<LegacyCodecCaps>) -> LegacyMediaCapabilities {
    LegacyMediaCapabilities {
        codecs: CodecCapabilities { video: rows },
        gpu: None,
        worker: worker_v1(),
    }
}

fn v1_row(codec: VideoCodec, encode: CapSupport, backends: &[&str]) -> LegacyCodecCaps {
    LegacyCodecCaps {
        codec,
        decode: CapSupport::Hardware,
        encode,
        backends: backends.iter().map(|b| b.to_string()).collect(),
    }
}

fn v2(
    encoders: Vec<EncoderCaps>,
    codecs: Vec<CodecCaps>,
    audio: Vec<AudioCodecCaps>,
) -> MediaCapabilities {
    MediaCapabilities {
        codecs,
        audio,
        encoders,
        gpu: None,
        worker: WorkerInfo {
            version: "0.0.0".into(),
            render_version: 2,
            sandbox: WorkerSandbox::None,
            shader_digest: None,
        },
    }
}

fn enc(backend: &str, class: VendorClass, codec: VideoCodec, hw: bool) -> EncoderCaps {
    EncoderCaps {
        backend: backend.into(),
        class,
        codec,
        hw,
        intra_only: false,
        intra_fps: None,
        session_limit: None,
        adapter: None,
    }
}

fn aac_row(encode: CapLevel, backends: &[(&str, VendorClass)]) -> AudioCodecCaps {
    AudioCodecCaps {
        codec: AudioCodec::Aac,
        decode: CapLevel::Sw,
        encode,
        backends: backends
            .iter()
            .map(|(name, class)| CapBackend {
                name: name.to_string(),
                class: *class,
                direction: Direction::Encode,
                hw: false,
            })
            .collect(),
        guidance: vec![],
    }
}

fn backends(e: &ExportEncoders) -> (Vec<&str>, Vec<&str>) {
    (
        e.video
            .candidates
            .iter()
            .map(|c| c.backend.as_str())
            .collect(),
        e.audio
            .candidates
            .iter()
            .map(|c| c.backend.as_str())
            .collect(),
    )
}

fn missing(e: &CoreError) -> Vec<serde_json::Value> {
    unsupported(e, "encoder");
    e.details["missing"].as_array().unwrap().clone()
}

/// Linux has no built-in H.264 export (owner decision 9): refused, the fix naming the codec
/// plugin and offering `av1-web`.
#[test]
fn linux_static_h264_refused_with_plugin_fix() {
    for name in [
        "social-9x16-1080p",
        "master-16x9-1080p",
        "master-16x9-2160p",
    ] {
        let e = choose::encoders(t(name), &CapsView::Static, Os::Linux).unwrap_err();
        let m = missing(&e);
        assert_eq!(m.len(), 1, "{name}: {m:?}");
        assert_eq!(m[0]["codec"], "h264");
        assert_eq!(m[0]["direction"], "encode");
        assert_eq!(m[0]["guidance"], json!(["codecPlugin"]));
        assert_eq!(e.details["template"], name);
        assert_eq!(e.details["offer"], "av1-web");
        let fix = e.fix.as_deref().unwrap();
        assert!(
            fix.contains("codec plugin") && fix.contains("av1-web"),
            "{fix}"
        );
    }
}

#[test]
fn static_av1_opus_supported_everywhere() {
    for os in [Os::Linux, Os::MacOs, Os::Windows] {
        let e = choose::encoders(t("av1-web"), &CapsView::Static, os).unwrap();
        assert_eq!(backends(&e), (vec!["svt-av1"], vec!["libopus"]), "{os:?}");
        assert_eq!(e.video.codec, VideoCodec::Av1);
        assert_eq!(e.audio.codec, AudioCodec::Opus);
        assert_eq!(e.video.candidates[0].class, VendorClass::Software);
        assert!(!e.video.candidates[0].hw);
        assert_eq!(e.video.level, None);
    }
}

/// A macOS v1 answer before 6B-1 Task 5 says H.264 `encode: none` although `BACKENDS` lists
/// VideoToolbox as encoding H.264: the answer wins.
#[test]
fn macos_v1_answer_refuses_h264() {
    let caps = v1(vec![
        v1_row(VideoCodec::H264, CapSupport::None, &["videotoolbox"]),
        v1_row(VideoCodec::Av1, CapSupport::Software, &["dav1d", "svt-av1"]),
    ]);
    let e = choose::encoders(t("social-9x16-1080p"), &CapsView::V1(&caps), Os::MacOs).unwrap_err();
    // AAC on macOS waits for 6C too: both are listed, video first.
    let m = missing(&e);
    assert_eq!(m[0]["codec"], "h264");
    assert_eq!(m[1]["codec"], "aac");
    // AV1 from the same answer: its encode backends only, decoders dropped.
    let ok = choose::encoders(t("av1-web"), &CapsView::V1(&caps), Os::MacOs).unwrap();
    assert_eq!(backends(&ok), (vec!["svt-av1"], vec!["libopus"]));
}

/// After 6B-1 Task 5 but before Task 8: the v1 row says H.264 encodes in hardware.
#[test]
fn v1_answer_with_h264_encode_accepted() {
    let caps = v1(vec![
        v1_row(VideoCodec::H264, CapSupport::Hardware, &["videotoolbox"]),
        v1_row(VideoCodec::Av1, CapSupport::Software, &["svt-av1"]),
    ]);
    let e = choose::encoders(t("test-av1-aac"), &CapsView::V1(&caps), Os::Linux).unwrap();
    assert_eq!(backends(&e).1, vec!["vo-aacenc"]);
    let mut social = t("social-9x16-1080p").clone();
    social.audio.codec = AudioCodec::Opus;
    social.audio.bitrate = 160_000;
    let e = choose::encoders(&social, &CapsView::V1(&caps), Os::MacOs).unwrap();
    assert_eq!(backends(&e), (vec!["videotoolbox"], vec!["libopus"]));
    assert_eq!(e.video.candidates[0].class, VendorClass::Os);
    assert!(e.video.candidates[0].hw);
    // A v1 row listing a GPU vendor's MFT only: the policy drops it.
    let gpu = v1(vec![v1_row(
        VideoCodec::H264,
        CapSupport::Hardware,
        &["mf-hw"],
    )]);
    let e = choose::encoders(&social, &CapsView::V1(&gpu), Os::Windows).unwrap_err();
    assert_eq!(missing(&e)[0]["reason"], "gpuForDistributed");
}

fn hevc() -> FormatTemplate {
    let mut h = t("master-16x9-1080p").clone();
    h.name = "hevc-master".into();
    h.video.codec = VideoCodec::Hevc;
    h.video.profile = fin_media::jobs::Profile::Main;
    h
}

#[test]
fn hevc_template_refused_without_plugin() {
    let h = hevc();
    for caps in [
        CapsView::Static,
        // An OS encoder that lists HEVC (VideoToolbox makes test fixtures with it) is refused.
        CapsView::V2(&v2(
            vec![enc("videotoolbox", VendorClass::Os, VideoCodec::Hevc, true)],
            vec![],
            vec![],
        )),
    ] {
        let e = choose::encoders(&h, &caps, Os::Linux).unwrap_err();
        let m = missing(&e);
        assert_eq!(m[0]["codec"], "hevc");
        assert_eq!(m[0]["reason"], "hevcBuiltIn");
        assert_eq!(m[0]["guidance"], json!(["codecPlugin"]));
        assert_eq!(e.details["offer"], "av1-web");
    }
}

#[test]
fn hevc_template_with_plugin_encoder() {
    let caps = v2(
        vec![
            enc("videotoolbox", VendorClass::Os, VideoCodec::Hevc, true),
            enc("codec-plugin", VendorClass::Plugin, VideoCodec::Hevc, false),
        ],
        vec![],
        vec![aac_row(
            CapLevel::Sw,
            &[("vo-aacenc", VendorClass::Software)],
        )],
    );
    let e = choose::encoders(&hevc(), &CapsView::V2(&caps), Os::Linux).unwrap();
    assert_eq!(backends(&e), (vec!["codec-plugin"], vec!["vo-aacenc"]));
    assert_eq!(e.video.candidates[0].class, VendorClass::Plugin);
}

/// AAC-LC from vo-aacenc on Linux only; macOS and Windows wait for 6C Tasks 15–16.
#[test]
fn static_aac_linux_only() {
    let e = choose::encoders(t("test-av1-aac"), &CapsView::Static, Os::Linux).unwrap();
    assert_eq!(backends(&e), (vec!["svt-av1"], vec!["vo-aacenc"]));
    for os in [Os::MacOs, Os::Windows] {
        let e = choose::encoders(t("test-av1-aac"), &CapsView::Static, os).unwrap_err();
        let m = missing(&e);
        assert_eq!(m.len(), 1, "{os:?}: {m:?}");
        assert_eq!(m[0]["codec"], "aac");
        assert_eq!(m[0]["guidance"], json!(["laterBatch"]));
        assert_eq!(m[0]["batch"], "6C");
        // Not an H.264 refusal: no AV1 offer for an AV1 template.
        assert!(e.details.get("offer").is_none(), "{os:?}");
    }
}

#[test]
fn gpu_encoder_never_chosen_for_export() {
    let social = t("social-9x16-1080p");
    let aac = aac_row(CapLevel::Sw, &[("vo-aacenc", VendorClass::Software)]);
    let both = v2(
        vec![
            enc("mf-hw", VendorClass::Gpu, VideoCodec::H264, true),
            enc("mf-ms", VendorClass::Os, VideoCodec::H264, false),
            enc("svt-av1", VendorClass::Software, VideoCodec::Av1, false),
        ],
        vec![],
        vec![aac.clone()],
    );
    let e = choose::encoders(social, &CapsView::V2(&both), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["mf-ms"]);
    let gpu_only = v2(
        vec![enc("mf-hw", VendorClass::Gpu, VideoCodec::H264, true)],
        vec![],
        vec![aac.clone()],
    );
    let e = choose::encoders(social, &CapsView::V2(&gpu_only), Os::Windows).unwrap_err();
    let m = missing(&e);
    assert_eq!(m[0]["reason"], "gpuForDistributed");
    // A GPU audio encoder is refused the same way.
    let gpu_audio = v2(
        vec![enc("mf-ms", VendorClass::Os, VideoCodec::H264, false)],
        vec![],
        vec![aac_row(CapLevel::Hw, &[("gpu-aac", VendorClass::Gpu)])],
    );
    let e = choose::encoders(social, &CapsView::V2(&gpu_audio), Os::Windows).unwrap_err();
    let m = missing(&e);
    assert_eq!(
        (m[0]["codec"].clone(), m[0]["reason"].clone()),
        (json!("aac"), json!("gpuForDistributed"))
    );
}

#[test]
fn qa_render_follows_export() {
    let caps = v2(
        vec![
            enc("mf-hw", VendorClass::Gpu, VideoCodec::H264, true),
            enc("mf-ms", VendorClass::Os, VideoCodec::H264, false),
        ],
        vec![],
        vec![aac_row(
            CapLevel::Sw,
            &[("vo-aacenc", VendorClass::Software)],
        )],
    );
    let views = [CapsView::Static, CapsView::V2(&caps)];
    for name in ["social-9x16-1080p", "av1-web", "test-av1-aac"] {
        for view in &views {
            for os in [Os::Linux, Os::MacOs, Os::Windows] {
                let export = choose::encoders_for(t(name), view, os, EncodePurpose::Export);
                let qa = choose::encoders_for(t(name), view, os, EncodePurpose::QaRender);
                assert_eq!(export, qa, "{name} {os:?}");
                assert_eq!(export, choose::encoders(t(name), view, os), "{name} {os:?}");
            }
        }
    }
}

/// Windows N without the Media Feature Pack: Microsoft's H.264 MFT is absent and the v2 row
/// carries that guidance, which the refusal passes on.
#[test]
fn v2_answer_without_ms_mft_n_edition() {
    let fix = "install the Media Feature Pack (Settings › Apps › Optional features)";
    let caps = v2(
        vec![enc(
            "svt-av1",
            VendorClass::Software,
            VideoCodec::Av1,
            false,
        )],
        vec![CodecCaps {
            codec: VideoCodec::H264,
            profile: None,
            bit_depth: None,
            decode: CapLevel::None,
            encode: CapLevel::None,
            backends: vec![],
            guidance: vec![Guidance {
                code: GuidanceCode::MediaFeaturePack,
                batch: None,
                fix: fix.into(),
            }],
        }],
        vec![],
    );
    let e =
        choose::encoders(t("social-9x16-1080p"), &CapsView::V2(&caps), Os::Windows).unwrap_err();
    let m = missing(&e);
    assert_eq!(m[0]["codec"], "h264");
    assert_eq!(m[0]["guidance"], json!(["mediaFeaturePack", "codecPlugin"]));
    let text = e.fix.as_deref().unwrap();
    assert!(text.contains(fix) && text.contains("av1-web"), "{text}");
    // AV1 still exports from the same answer.
    assert!(choose::encoders(t("av1-web"), &CapsView::V2(&caps), Os::Windows).is_ok());
}

/// `EXPORT_ASPECT_FIT`'s one shape (Decision 7), for the worker's report and the preflight.
#[test]
fn aspect_fit_warning_shape() {
    let (timeline, frame) = (Size::new(1920, 1080), Size::new(1080, 1920));
    let vp = fit::fit_inside(timeline, frame);
    let w = fit::aspect_fit_warning(timeline, &vp, "social-9x16-1080p").expect("bars");
    assert_eq!(w.code, "EXPORT_ASPECT_FIT");
    assert_eq!(
        w.details,
        json!({
            "timeline": [1920, 1080],
            "frame": [1080, 1920],
            "template": "social-9x16-1080p",
            "viewport": { "x": 0, "y": 656, "width": 1080, "height": 608 },
        })
    );
    // No bars, no warning.
    let same = fit::fit_inside(timeline, Size::new(1280, 720));
    assert!(fit::aspect_fit_warning(timeline, &same, "x").is_none());
}
