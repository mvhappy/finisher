//! Sizes, H.264 levels and the export encoder choice (6E plan Task 3; Decisions 3, 5, 7; spec
//! §6.2, §9.2).

use fin_core::{CoreError, Rational};
use fin_media::backend::{EncodePurpose, VendorClass};
use fin_media::export::choose::{self, CapsView, ExportEncoders, Os};
use fin_media::export::fit::{self, Viewport};
use fin_media::export::template::{self, FormatTemplate};
use fin_media::jobs::{
    AdapterId, AudioCodecCaps, Batch, CapBackend, CapLevel, CodecCaps, Direction, EncoderCaps,
    ExportQuality, Guidance, GuidanceCode, MediaCapabilities, Profile, WorkerInfo, WorkerSandbox,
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
    template::fixture(name).unwrap()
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

/// Review finding 1 (H.264 (06/2026) Table A-1, A.3): MaxMBPS and MinCR per level, fR's frame
/// rate (300 at level 6 and above, else 172), and the profiles MinCR bounds (not High 10 or
/// High 4:2:2).
#[test]
fn h264_level_min_cr_of_the_table() {
    let l = |idc| fit::H264Level { idc };
    let cr: Vec<_> = fit::h264_levels()
        .map(|l| (l.idc, l.min_cr().unwrap()))
        .collect();
    assert_eq!(
        cr,
        [
            (10, 2),
            (11, 2),
            (12, 2),
            (13, 2),
            (20, 2),
            (21, 2),
            (22, 2),
            (30, 2),
            (31, 4),
            (32, 4),
            (40, 4),
            (41, 2),
            (42, 2),
            (50, 2),
            (51, 2),
            (52, 2),
            (60, 2),
            (61, 2),
            (62, 2)
        ]
    );
    assert_eq!(l(40).max_mbps(), Some(245_760));
    assert_eq!(l(52).max_mbps(), Some(2_073_600));
    assert_eq!(l(39).min_cr(), None);
    assert_eq!(
        (l(52).fr_frames_per_second(), l(60).fr_frames_per_second()),
        (172, 300)
    );
    for p in [Profile::High, Profile::Main, Profile::Baseline] {
        assert!(fit::min_cr_applies(p), "{p:?}");
    }
    for p in [Profile::High10, Profile::High422] {
        assert!(!fit::min_cr_applies(p), "{p:?}");
    }
}

/// Review B2 (Table A-2): MaxBR and MaxCPB count in the profile's `cpbBrVclFactor` units, 1250
/// for High and 1000 for Main and Baseline, so the same level admits less under Main: 4.0 is 25
/// Mb/s through 31.25 Mbit for High and 20 Mb/s through 25 Mbit for Main; 1080p30 at 22 Mb/s
/// is High 4.0 but Main 4.1, and an export's peak is capped by its own profile's MaxBR.
#[test]
fn h264_level_limits_by_profile() {
    let l = |idc| fit::H264Level { idc };
    for (p, br, cpb) in [
        (Profile::High, 25_000_000, 31_250_000),
        (Profile::Main, 20_000_000, 25_000_000),
        (Profile::Baseline, 20_000_000, 25_000_000),
    ] {
        assert_eq!(
            (l(40).max_bitrate(p), l(40).max_cpb(p)),
            (Some(br), Some(cpb)),
            "{p:?}"
        );
    }
    assert_eq!(fit::cpb_br_vcl_factor(Profile::High), 1250);
    assert_eq!(fit::cpb_br_vcl_factor(Profile::Main), 1000);
    let at = |p| {
        fit::h264_level(size(1920, 1080), r(30, 1), 22_000_000, p)
            .unwrap()
            .idc
    };
    assert_eq!((at(Profile::High), at(Profile::Main)), (40, 41));
    assert_eq!(fit::h264_peak(l(40), 20_000_000, Profile::High), 25_000_000);
    assert_eq!(fit::h264_peak(l(40), 20_000_000, Profile::Main), 20_000_000);
}

/// 6E Task 33: each level's hypothetical reference decoder for High profile, MaxBR and MaxCPB of
/// Table A-1 × 1250 (bit/s and bits), and every level in order.
#[test]
fn h264_level_hrd_of_the_table() {
    let l = |idc| fit::H264Level { idc };
    assert_eq!(l(40).max_cpb(Profile::High), Some(31_250_000));
    assert_eq!(l(41).max_cpb(Profile::High), Some(78_125_000));
    assert_eq!(l(51).max_cpb(Profile::High), Some(300_000_000));
    assert_eq!(l(62).max_cpb(Profile::High), Some(1_000_000_000));
    assert_eq!(l(10).max_cpb(Profile::High), Some(218_750));
    assert_eq!(l(39).max_cpb(Profile::High), None);
    let all: Vec<u8> = fit::h264_levels().map(|l| l.idc).collect();
    assert_eq!(
        all,
        [
            10, 11, 12, 13, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52, 60, 61, 62
        ]
    );
    // At every level the buffer holds at least a second at MaxBR.
    for l in fit::h264_levels() {
        assert!(
            l.max_cpb(Profile::High) >= l.max_bitrate(Profile::High),
            "{l}"
        );
    }
}

/// The export's H.264 peak (6E Task 20, VideoToolbox's data-rate limit): 1.5 × the average,
/// never past the level's MaxBR (Table A-1, High: × 1250 bit/s).
#[test]
fn h264_peak_within_level() {
    let l = |idc| fit::H264Level { idc };
    assert_eq!(l(40).max_bitrate(Profile::High), Some(25_000_000));
    assert_eq!(l(51).max_bitrate(Profile::High), Some(300_000_000));
    assert_eq!(l(62).max_bitrate(Profile::High), Some(1_000_000_000));
    assert_eq!(l(39).max_bitrate(Profile::High), None);
    // social-9x16-1080p, master-16x9-1080p (capped by 4.0's 25 Mb/s), master-16x9-2160p.
    assert_eq!(fit::h264_peak(l(40), 12_000_000, Profile::High), 18_000_000);
    assert_eq!(fit::h264_peak(l(40), 20_000_000, Profile::High), 25_000_000);
    assert_eq!(fit::h264_peak(l(51), 45_000_000, Profile::High), 67_500_000);
}

/// VideoToolbox names H.264 High 3.0 to 5.2 only (6E Task 20): a level past 5.2 is a level
/// refusal when it is the only encoder, and no refusal while another candidate signals it.
#[test]
fn h264_level_beyond_videotoolbox_refused() {
    let l = |idc| fit::H264Level { idc };
    assert_eq!(fit::h264_ceiling("videotoolbox"), 52);
    assert_eq!(fit::h264_ceiling("mf-ms"), fit::H264_MAX_LEVEL);
    assert!(fit::h264_level_within(l(52), &["videotoolbox"]).is_ok());
    assert!(fit::h264_level_within(l(60), &["videotoolbox", "x264"]).is_ok());
    assert!(fit::h264_level_within(l(60), &[]).is_ok());
    let e = fit::h264_level_within(l(60), &["videotoolbox"]).unwrap_err();
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED");
    assert_eq!(e.details["reason"], "level");
    assert_eq!(e.details["needs"], 60);
    assert_eq!(e.details["missing"][0]["level"], 52);
    assert_eq!(e.details["backends"], json!(["videotoolbox"]));
    assert!(
        e.message.contains("5.2") && e.message.contains("6.0"),
        "{}",
        e.message
    );
    assert!(e.fix.is_some());
}

#[test]
fn h264_level_table() {
    let level = |w, h, rate, bps| fit::h264_level(size(w, h), rate, bps, Profile::High);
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

fn be(name: &str, class: VendorClass, direction: Direction, hw: bool) -> CapBackend {
    CapBackend {
        name: name.into(),
        class,
        direction,
        hw,
    }
}

/// An encoder backend of a row (`hw` when its class is not `software` or `plugin`).
fn encoder(name: &str, class: VendorClass) -> CapBackend {
    let hw = !matches!(class, VendorClass::Software | VendorClass::Plugin);
    be(name, class, Direction::Encode, hw)
}

fn g(
    code: GuidanceCode,
    batch: Option<Batch>,
    direction: Option<Direction>,
    fix: &str,
) -> Guidance {
    Guidance {
        code,
        batch,
        direction,
        fix: fix.into(),
    }
}

fn level(hw: Option<bool>) -> CapLevel {
    match hw {
        Some(true) => CapLevel::Hw,
        Some(false) => CapLevel::Sw,
        None => CapLevel::None,
    }
}

/// An 8-bit row of `codec` at `profile`, its levels from its backends (as the probe makes them).
fn row(
    codec: VideoCodec,
    profile: Profile,
    backends: Vec<CapBackend>,
    guidance: Vec<Guidance>,
) -> CodecCaps {
    let of = |d: Direction| {
        level(
            backends
                .iter()
                .filter(|b| b.direction == d)
                .map(|b| b.hw)
                .max(),
        )
    };
    CodecCaps {
        codec,
        profile: Some(profile),
        bit_depth: Some(8),
        decode: of(Direction::Decode),
        encode: of(Direction::Encode),
        backends,
        guidance,
    }
}

/// A v2 answer: its `encoders` are the rows' encode backends (the probe lists the same).
fn v2(codecs: Vec<CodecCaps>, audio: Vec<AudioCodecCaps>) -> MediaCapabilities {
    let mut encoders: Vec<EncoderCaps> = Vec::new();
    for r in &codecs {
        for b in r
            .backends
            .iter()
            .filter(|b| b.direction == Direction::Encode)
        {
            if !encoders
                .iter()
                .any(|x| x.backend == b.name && x.codec == r.codec)
            {
                encoders.push(enc(&b.name, b.class, r.codec, b.hw));
            }
        }
    }
    MediaCapabilities {
        codecs,
        audio,
        encoders,
        excluded: vec![],
        dropped: vec![],
        provisional: false,
        gpu: None,
        worker: WorkerInfo {
            version: "0.0.0".into(),
            render_version: 2,
            sandbox: WorkerSandbox::None,
            shader_digest: None,
            quality_check: None,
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
        env_id: None,
        export_quality: None,
    }
}

fn aac_row(encode: CapLevel, backends: &[(&str, VendorClass)]) -> AudioCodecCaps {
    AudioCodecCaps {
        codec: AudioCodec::Aac,
        profile: None,
        decode: CapLevel::Sw,
        encode,
        backends: backends
            .iter()
            .map(|(name, class)| be(name, *class, Direction::Encode, false))
            .collect(),
        guidance: vec![],
    }
}

fn vo_aacenc() -> AudioCodecCaps {
    aac_row(CapLevel::Sw, &[("vo-aacenc", VendorClass::Software)])
}

/// AV1 Main: dav1d decodes, SVT-AV1 encodes (every machine).
fn av1_row() -> CodecCaps {
    row(
        VideoCodec::Av1,
        Profile::Main,
        vec![
            be("dav1d", VendorClass::Software, Direction::Decode, false),
            encoder("svt-av1", VendorClass::Software),
        ],
        vec![],
    )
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

/// No cached answer: VideoToolbox's encoder is answer-only (its decoder is in the static table
/// on macOS), so H.264 export on macOS waits for an answer that lists it.
#[test]
fn macos_static_h264_encode_refused() {
    let mut social = t("social-9x16-1080p").clone();
    social.audio.codec = AudioCodec::Opus;
    social.audio.bitrate = 160_000;
    let e = choose::encoders(&social, &CapsView::Static, Os::MacOs).unwrap_err();
    let m = missing(&e);
    assert_eq!(m.len(), 1, "{m:?}");
    assert_eq!(
        (m[0]["codec"].clone(), m[0]["reason"].clone()),
        (json!("h264"), json!("noEncoder"))
    );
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

/// A macOS answer whose H.264 row decodes through VideoToolbox but encodes with nothing (before
/// 6B-1 Task 5, or VideoToolbox's encoder left out by the probe) refuses H.264 although
/// `BACKENDS` lists VideoToolbox as encoding it: the answer wins.
#[test]
fn macos_answer_without_videotoolbox_encode_refuses_h264() {
    let caps = v2(
        vec![
            row(
                VideoCodec::H264,
                Profile::High,
                vec![be("videotoolbox", VendorClass::Os, Direction::Decode, true)],
                vec![],
            ),
            av1_row(),
        ],
        vec![],
    );
    let e = choose::encoders(t("social-9x16-1080p"), &CapsView::V2(&caps), Os::MacOs).unwrap_err();
    // AAC on macOS is AudioToolbox's (6C Task 15; no audio row: the static tables), so only
    // the video is missing.
    let m = missing(&e);
    assert_eq!(m.len(), 1, "{m:?}");
    assert_eq!(m[0]["codec"], "h264");
    assert_eq!(m[0]["reason"], "noEncoder");
    assert_eq!(m[0]["guidance"], json!(["codecPlugin"]));
    // AV1 from the same answer: its encode backends only, decoders dropped.
    let ok = choose::encoders(t("av1-web"), &CapsView::V2(&caps), Os::MacOs).unwrap();
    assert_eq!(backends(&ok), (vec!["svt-av1"], vec!["libopus"]));
}

/// After 6B-1 Task 5: the row encodes H.264 through VideoToolbox, in hardware.
#[test]
fn answer_with_videotoolbox_h264_encode_accepted() {
    let caps = v2(
        vec![
            row(
                VideoCodec::H264,
                Profile::High,
                vec![
                    be("videotoolbox", VendorClass::Os, Direction::Decode, true),
                    encoder("videotoolbox", VendorClass::Os),
                ],
                vec![],
            ),
            av1_row(),
        ],
        vec![],
    );
    // No audio row: the static tables (vo-aacenc on Linux).
    let e = choose::encoders(t("test-av1-aac"), &CapsView::V2(&caps), Os::Linux).unwrap();
    assert_eq!(backends(&e).1, vec!["vo-aacenc"]);
    let mut social = t("social-9x16-1080p").clone();
    social.audio.codec = AudioCodec::Opus;
    social.audio.bitrate = 160_000;
    // VideoToolbox's hardware encoder exports once it passed this machine's check (OD4).
    let e = choose::encoders(&social, &CapsView::V2(&caps), Os::MacOs).unwrap_err();
    assert_eq!(missing(&e)[0]["reason"], "notQualified");
    let caps = checked(caps, "videotoolbox", true);
    let e = choose::encoders(&social, &CapsView::V2(&caps), Os::MacOs).unwrap();
    assert_eq!(backends(&e), (vec!["videotoolbox"], vec!["libopus"]));
    assert_eq!(e.video.candidates[0].class, VendorClass::Os);
    assert!(e.video.candidates[0].hw);
}

/// The template's profile and 8-bit depth pick the rows: an encoder of another profile or
/// depth (listed in `encoders`, which has no profile) is not a candidate.
#[test]
fn encoders_come_from_the_templates_profile_row() {
    let caps = v2(
        vec![
            row(
                VideoCodec::H264,
                Profile::Main,
                vec![encoder("videotoolbox", VendorClass::Os)],
                vec![],
            ),
            row(VideoCodec::H264, Profile::High, vec![], vec![]),
            av1_row(),
            CodecCaps {
                bit_depth: Some(10),
                ..row(
                    VideoCodec::Av1,
                    Profile::Main,
                    vec![encoder("av1-10bit-only", VendorClass::Os)],
                    vec![],
                )
            },
        ],
        vec![vo_aacenc()],
    );
    // Qualified on this machine (OD4), so only the row decides here.
    let caps = checked(caps, "videotoolbox", true);
    assert_eq!(
        caps.encoders
            .iter()
            .filter(|x| x.codec == VideoCodec::H264)
            .count(),
        1,
        "VideoToolbox is in `encoders`"
    );
    let social = t("social-9x16-1080p");
    assert_eq!(social.video.profile, Profile::High);
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::MacOs).unwrap_err();
    let m = missing(&e);
    assert_eq!(
        (m[0]["codec"].clone(), m[0]["profile"].clone()),
        (json!("h264"), json!("high"))
    );
    assert_eq!(m[0]["reason"], "noEncoder");
    let mut main = social.clone();
    main.video.profile = Profile::Main;
    let e = choose::encoders(&main, &CapsView::V2(&caps), Os::MacOs).unwrap();
    assert_eq!(backends(&e).0, vec!["videotoolbox"]);
    // AV1: the 8-bit row's SVT-AV1, not the 10-bit row's encoder.
    let e = choose::encoders(t("av1-web"), &CapsView::V2(&caps), Os::MacOs).unwrap();
    assert_eq!(backends(&e).0, vec!["svt-av1"]);
}

/// An encode refusal passes on the guidance of the template's profile row about encoding (or
/// about both directions) only: not a decode gap of the same row, nor another profile's.
#[test]
fn encode_refusal_takes_encode_guidance_only() {
    use Direction::{Decode, Encode};
    let plugin = "Linux has no OS H.264 encoder: the codec plugin exports H.264";
    let decode_later = "a later batch decodes this codec";
    let driver = "update the GPU driver";
    let caps = v2(
        vec![
            row(
                VideoCodec::H264,
                Profile::High,
                vec![],
                vec![
                    g(
                        GuidanceCode::LaterBatch,
                        Some(Batch::B6g),
                        Some(Decode),
                        decode_later,
                    ),
                    g(GuidanceCode::CodecPlugin, None, Some(Encode), plugin),
                ],
            ),
            row(
                VideoCodec::H264,
                Profile::Main,
                vec![],
                vec![g(GuidanceCode::GpuDriver, None, Some(Encode), driver)],
            ),
            av1_row(),
        ],
        vec![AudioCodecCaps {
            guidance: vec![
                g(
                    GuidanceCode::LaterBatch,
                    Some(Batch::B6c),
                    Some(Decode),
                    "aac decode later",
                ),
                g(
                    GuidanceCode::LaterBatch,
                    Some(Batch::B6c),
                    Some(Encode),
                    "aac encode later",
                ),
            ],
            ..aac_row(CapLevel::None, &[])
        }],
    );
    let e = choose::encoders(t("social-9x16-1080p"), &CapsView::V2(&caps), Os::Linux).unwrap_err();
    let m = missing(&e);
    assert_eq!(m[0]["codec"], "h264");
    assert_eq!(m[0]["guidance"], json!(["codecPlugin"]));
    assert!(m[0].get("batch").is_none(), "{m:?}");
    assert_eq!(m[1]["codec"], "aac");
    assert_eq!(m[1]["guidance"], json!(["laterBatch"]));
    let fix = e.fix.as_deref().unwrap();
    assert!(
        fix.contains(plugin) && fix.contains("aac encode later"),
        "{fix}"
    );
    for not in [decode_later, driver, "aac decode later"] {
        assert!(!fix.contains(not), "{not}: {fix}");
    }
    // A line about both directions counts (Windows N: no Media Foundation codecs at all).
    let both = "add the Media Feature Pack";
    let n = v2(
        vec![
            row(
                VideoCodec::H264,
                Profile::High,
                vec![],
                vec![g(GuidanceCode::MediaFeaturePack, None, None, both)],
            ),
            av1_row(),
        ],
        vec![vo_aacenc()],
    );
    let e = choose::encoders(t("social-9x16-1080p"), &CapsView::V2(&n), Os::Windows).unwrap_err();
    assert_eq!(
        missing(&e)[0]["guidance"],
        json!(["mediaFeaturePack", "codecPlugin"])
    );
    assert!(e.fix.as_deref().unwrap().contains(both));
}

fn hevc() -> FormatTemplate {
    let mut h = t("master-16x9-1080p").clone();
    h.name = "hevc-master".into();
    h.video.codec = VideoCodec::Hevc;
    h.video.profile = Profile::Main;
    h
}

#[test]
fn hevc_template_refused_without_plugin() {
    let h = hevc();
    // An OS encoder that lists HEVC (VideoToolbox makes test fixtures with it) is refused.
    let vt = v2(
        vec![row(
            VideoCodec::Hevc,
            Profile::Main,
            vec![encoder("videotoolbox", VendorClass::Os)],
            vec![],
        )],
        vec![],
    );
    for caps in [CapsView::Static, CapsView::V2(&vt)] {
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
        vec![row(
            VideoCodec::Hevc,
            Profile::Main,
            vec![
                encoder("videotoolbox", VendorClass::Os),
                encoder("codec-plugin", VendorClass::Plugin),
            ],
            vec![],
        )],
        vec![vo_aacenc()],
    );
    let e = choose::encoders(&hevc(), &CapsView::V2(&caps), Os::Linux).unwrap();
    assert_eq!(backends(&e), (vec!["codec-plugin"], vec!["vo-aacenc"]));
    assert_eq!(e.video.candidates[0].class, VendorClass::Plugin);
}

/// HEVC Main 10 is encoded under the 10-bit row (the depth comes from the profile).
#[test]
fn hevc_main10_picks_the_10_bit_row() {
    let mut h = hevc();
    h.video.profile = Profile::Main10;
    let caps = v2(
        vec![
            CodecCaps {
                bit_depth: Some(10),
                ..row(
                    VideoCodec::Hevc,
                    Profile::Main10,
                    vec![encoder("codec-plugin", VendorClass::Plugin)],
                    vec![],
                )
            },
            row(
                VideoCodec::Hevc,
                Profile::Main10,
                vec![encoder("eight-bit-only", VendorClass::Plugin)],
                vec![],
            ),
        ],
        vec![vo_aacenc()],
    );
    let e = choose::encoders(&h, &CapsView::V2(&caps), Os::Linux).unwrap();
    assert_eq!(backends(&e).0, vec!["codec-plugin"]);
}

/// AAC-LC from vo-aacenc on Linux, AudioToolbox on macOS (6C Task 15) and Media Foundation on
/// Windows (6C Task 16); both OS codecs are class `os`.
#[test]
fn static_aac_every_os() {
    let e = choose::encoders(t("test-av1-aac"), &CapsView::Static, Os::Linux).unwrap();
    assert_eq!(backends(&e), (vec!["svt-av1"], vec!["vo-aacenc"]));
    let e = choose::encoders(t("test-av1-aac"), &CapsView::Static, Os::MacOs).unwrap();
    assert_eq!(backends(&e), (vec!["svt-av1"], vec!["audiotoolbox"]));
    assert_eq!(e.audio.candidates[0].class, VendorClass::Os);
    let e = choose::encoders(t("test-av1-aac"), &CapsView::Static, Os::Windows).unwrap();
    assert_eq!(backends(&e), (vec!["svt-av1"], vec!["mediafoundation"]));
    assert_eq!(e.audio.candidates[0].class, VendorClass::Os);
}

/// Media Foundation's AAC encoder takes a set of stereo bitrates (6C Task 16): a template asking
/// for another (a pack's 200 kb/s, inside the template bounds) is refused at the choice on
/// Windows, typed and with the set in its fix, not at encode; vo-aacenc (Linux) takes it.
#[test]
fn windows_aac_bitrate_checked_at_the_choice() {
    let mut odd = t("test-av1-aac").clone();
    odd.audio.bitrate = 200_000;
    let e = choose::encoders(&odd, &CapsView::Static, Os::Windows).unwrap_err();
    let m = missing(&e);
    assert_eq!(m.len(), 1, "{m:?}");
    assert_eq!(
        (&m[0]["codec"], &m[0]["reason"]),
        (&json!("aac"), &json!("bitrate"))
    );
    let fix = e.fix.as_deref().unwrap_or("");
    assert!(fix.contains("320") && fix.contains("96"), "{e:?}");
    assert_eq!(
        backends(&choose::encoders(&odd, &CapsView::Static, Os::Linux).unwrap()).1,
        ["vo-aacenc"]
    );
    for bitrate in [96_000, 192_000, 320_000] {
        odd.audio.bitrate = bitrate;
        let e = choose::encoders(&odd, &CapsView::Static, Os::Windows).unwrap();
        assert_eq!(backends(&e).1, ["mediafoundation"], "{bitrate}");
    }
}

fn h264_row(encoders: Vec<CapBackend>) -> CodecCaps {
    row(VideoCodec::H264, Profile::High, encoders, vec![])
}

/// `caps` with `backend`'s encoder row checked on this machine (6E Task 30): `pass` and its
/// worst frame, under check version 1 (which the worker of `caps` runs).
fn checked(mut caps: MediaCapabilities, backend: &str, pass: bool) -> MediaCapabilities {
    caps.worker.quality_check = Some(1);
    for e in caps.encoders.iter_mut().filter(|e| e.backend == backend) {
        e.adapter = Some(AdapterId {
            vendor_id: 0x1002,
            device_id: 0x7550,
            driver_major: None,
        });
        e.env_id = Some("0123456789abcdef".into());
        e.export_quality = Some(ExportQuality {
            pass,
            psnr: if pass { 50.4 } else { 31.0 },
            ssim: if pass { 0.997 } else { 0.9 },
            at: "2026-11-18T16:00:00Z".into(),
            guidance: None,
        });
    }
    caps
}

/// H.264 on a Windows machine: the GPU vendor's MFT (hardware) and Microsoft's (software).
fn hw_and_sw() -> MediaCapabilities {
    v2(
        vec![
            h264_row(vec![
                encoder("mf-hw", VendorClass::Gpu),
                be("mf-ms", VendorClass::Os, Direction::Encode, false),
            ]),
            av1_row(),
        ],
        vec![vo_aacenc()],
    )
}

/// Replaces Task 3's `gpu_encoder_never_chosen_for_export` (OD4): a hardware encoder without a
/// passing check on this machine is never a candidate.
#[test]
fn unqualified_hardware_never_chosen() {
    let social = t("social-9x16-1080p");
    // Not checked yet, and checked but failed: the software MFT alone.
    for caps in [hw_and_sw(), checked(hw_and_sw(), "mf-hw", false)] {
        let e = choose::encoders(social, &CapsView::V2(&caps), Os::Windows).unwrap();
        assert_eq!(backends(&e).0, vec!["mf-ms"]);
        assert!(!e.video.candidates[0].hw);
        assert_eq!(e.video.candidates[0].qualified, None);
    }
    // A check by an older worker (no check version in the answer) does not count.
    let mut stale = checked(hw_and_sw(), "mf-hw", true);
    stale.worker.quality_check = None;
    let e = choose::encoders(social, &CapsView::V2(&stale), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["mf-ms"]);
    // The hardware encoder alone, unqualified: `notQualified`, with the requalify fix.
    let gpu_only = v2(
        vec![h264_row(vec![encoder("mf-hw", VendorClass::Gpu)])],
        vec![vo_aacenc()],
    );
    let e = choose::encoders(social, &CapsView::V2(&gpu_only), Os::Windows).unwrap_err();
    let m = missing(&e);
    assert_eq!(m[0]["reason"], "notQualified");
    assert!(
        e.fix
            .as_deref()
            .unwrap()
            .contains("fin media caps --requalify"),
        "{e:?}"
    );
    let failed = checked(gpu_only, "mf-hw", false);
    let e = choose::encoders(social, &CapsView::V2(&failed), Os::Windows).unwrap_err();
    assert_eq!(missing(&e)[0]["reason"], "notQualified");
    // A GPU audio encoder is still refused (the audio policy is unchanged).
    let gpu_audio = v2(
        vec![h264_row(vec![be(
            "mf-ms",
            VendorClass::Os,
            Direction::Encode,
            false,
        )])],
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
fn qualified_hardware_first_then_software() {
    let social = t("social-9x16-1080p");
    let caps = checked(hw_and_sw(), "mf-hw", true);
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["mf-hw", "mf-ms"]);
    let hw = &e.video.candidates[0];
    assert!(hw.hw);
    let q = hw
        .qualified
        .as_ref()
        .expect("the hardware candidate carries its check");
    assert_eq!((q.backend.as_str(), q.codec), ("mf-hw", VideoCodec::H264));
    assert_eq!((q.check_version, q.psnr, q.ssim), (1, 50.4, 0.997));
    assert_eq!(
        q.adapter.map(|a| (a.vendor_id, a.device_id)),
        Some((0x1002, 0x7550))
    );
    // #285: the row's environment, which the worker recomputes before it opens the encoder.
    assert_eq!(q.env_id.as_deref(), Some("0123456789abcdef"));
    assert_eq!(
        e.video.candidates[1].qualified, None,
        "software needs no check"
    );
    // Listed after the software one, the qualified hardware encoder still comes first.
    let swapped = checked(
        v2(
            vec![h264_row(vec![
                be("mf-ms", VendorClass::Os, Direction::Encode, false),
                encoder("mf-hw", VendorClass::Gpu),
            ])],
            vec![vo_aacenc()],
        ),
        "mf-hw",
        true,
    );
    let e = choose::encoders(social, &CapsView::V2(&swapped), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["mf-hw", "mf-ms"]);
}

/// One definition of hardware (review of Task 31): the answer's row. VideoToolbox giving a
/// software session (a VM or CI runner: the row says `hw: false`) is a software candidate that
/// needs no check, and the plan the worker gets names it as software.
#[test]
fn videotoolbox_software_session_needs_no_check() {
    let social = t("social-9x16-1080p");
    let vm = v2(
        vec![h264_row(vec![be(
            "videotoolbox",
            VendorClass::Os,
            Direction::Encode,
            false,
        )])],
        vec![vo_aacenc()],
    );
    let e = choose::encoders(social, &CapsView::V2(&vm), Os::MacOs).unwrap();
    assert_eq!(backends(&e).0, vec!["videotoolbox"]);
    assert_eq!(e.video.candidates[0].qualified, None);
    assert_eq!(e.video.software(), ["videotoolbox"]);
    assert!(e.video.qualified().is_empty());
    // A software template takes it too.
    let mut soft = social.clone();
    soft.video.encoder = template::EncoderChoice::Software;
    let e = choose::encoders(&soft, &CapsView::V2(&vm), Os::MacOs).unwrap();
    assert_eq!(e.video.software(), ["videotoolbox"]);
    // On hardware (`hw: true`) it is qualified first, and the plan lists it as such.
    let mac = checked(
        v2(
            vec![h264_row(vec![encoder("videotoolbox", VendorClass::Os)])],
            vec![vo_aacenc()],
        ),
        "videotoolbox",
        true,
    );
    let e = choose::encoders(social, &CapsView::V2(&mac), Os::MacOs).unwrap();
    assert!(e.video.software().is_empty());
    let q: Vec<_> = e.video.qualified().into_iter().map(|q| q.backend).collect();
    assert_eq!(q, ["videotoolbox"]);
}

/// `video.encoder: "software"` (Task 32) takes software encoders only, qualified hardware or not.
#[test]
fn software_template_takes_software_only() {
    let mut social = t("social-9x16-1080p").clone();
    social.video.encoder = template::EncoderChoice::Software;
    let caps = checked(hw_and_sw(), "mf-hw", true);
    let e = choose::encoders(&social, &CapsView::V2(&caps), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["mf-ms"]);
    // An OS hardware encoder (`os`, `hw`) the policy always allowed is skipped too, qualified
    // or not; the codec plugin's software encoder takes it.
    let mac = checked(
        v2(
            vec![h264_row(vec![
                encoder("videotoolbox", VendorClass::Os),
                encoder("codec-plugin", VendorClass::Plugin),
            ])],
            vec![vo_aacenc()],
        ),
        "videotoolbox",
        true,
    );
    let e = choose::encoders(t("social-9x16-1080p"), &CapsView::V2(&mac), Os::MacOs).unwrap();
    assert_eq!(backends(&e).0, vec!["videotoolbox", "codec-plugin"]);
    let e = choose::encoders(&social, &CapsView::V2(&mac), Os::MacOs).unwrap();
    assert_eq!(backends(&e).0, vec!["codec-plugin"]);
    // AV1 on every machine: SVT-AV1.
    let mut web = t("av1-web").clone();
    web.video.encoder = template::EncoderChoice::Software;
    let e = choose::encoders(&web, &CapsView::V2(&caps), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["svt-av1"]);
    let e = choose::encoders(&web, &CapsView::Static, Os::Linux).unwrap();
    assert_eq!(backends(&e).0, vec!["svt-av1"]);
}

#[test]
fn software_template_without_software_encoder_refused() {
    let mut social = t("social-9x16-1080p").clone();
    social.video.encoder = template::EncoderChoice::Software;
    let gpu_only = checked(
        v2(
            vec![
                h264_row(vec![encoder("videotoolbox", VendorClass::Os)]),
                av1_row(),
            ],
            vec![vo_aacenc()],
        ),
        "videotoolbox",
        true,
    );
    let e = choose::encoders(&social, &CapsView::V2(&gpu_only), Os::MacOs).unwrap_err();
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED");
    assert_eq!(e.details["reason"], "softwareOnly");
    assert_eq!(e.details["missing"][0]["reason"], "softwareOnly");
    assert_eq!(e.details["offer"], "av1-web");
    assert!(e.fix.as_deref().unwrap().contains("av1-web"), "{e:?}");
}

/// A QA render follows export (spec §6.2): the same candidates, the same check (OD4: a
/// qualified hardware encoder for both, an unchecked or failed one for neither).
#[test]
fn qa_render_follows_export() {
    let answers = [
        hw_and_sw(),
        checked(hw_and_sw(), "mf-hw", true),
        checked(hw_and_sw(), "mf-hw", false),
    ];
    let mut views = vec![CapsView::Static];
    views.extend(answers.iter().map(CapsView::V2));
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

/// Windows N without the Media Feature Pack: Microsoft's H.264 MFT is absent and the codec's
/// row (here one for the codec as a whole) carries that guidance, which the refusal passes on.
#[test]
fn v2_answer_without_ms_mft_n_edition() {
    let fix = "install the Media Feature Pack (Settings › Apps › Optional features)";
    let caps = v2(
        vec![
            CodecCaps {
                codec: VideoCodec::H264,
                profile: None,
                bit_depth: None,
                decode: CapLevel::None,
                encode: CapLevel::None,
                backends: vec![],
                guidance: vec![g(GuidanceCode::MediaFeaturePack, None, None, fix)],
            },
            av1_row(),
        ],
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

/// 6E Task 35 (owner decision 2026-11-28: an export's mux writes the smallest H.264 level its
/// stream fits): nothing is held back, so Microsoft's AVC DX12 encoder, once qualified, is an
/// export (and QA render) encoder again, in the answer's order beside a qualified vendor MFT.
#[test]
fn dx12_is_an_export_encoder_again() {
    assert!(choose::EXPORT_HELD_BACK.is_empty());
    let social = t("social-9x16-1080p");
    let rows = || {
        v2(
            vec![h264_row(vec![
                encoder("mf-dx12", VendorClass::Gpu),
                encoder("mf-hw", VendorClass::Gpu),
                be("mf-ms", VendorClass::Os, Direction::Encode, false),
            ])],
            vec![vo_aacenc()],
        )
    };
    let dx12 = checked(rows(), "mf-dx12", true);
    for purpose in [EncodePurpose::Export, EncodePurpose::QaRender] {
        let e = choose::encoders_for(social, &CapsView::V2(&dx12), Os::Windows, purpose).unwrap();
        assert_eq!(backends(&e).0, vec!["mf-dx12", "mf-ms"], "{purpose:?}");
        let q: Vec<_> = e.video.qualified().into_iter().map(|q| q.backend).collect();
        assert_eq!(q, vec!["mf-dx12"], "{purpose:?}");
    }
    let both = checked(checked(rows(), "mf-dx12", true), "mf-hw", true);
    let e = choose::encoders(social, &CapsView::V2(&both), Os::Windows).unwrap();
    assert_eq!(backends(&e).0, vec!["mf-dx12", "mf-hw", "mf-ms"]);
    // The switch still works for whatever it names (6E Task 33's mechanism).
    let held = |caps: &MediaCapabilities| {
        let v = CapsView::V2(caps);
        choose::encoders_for_holding(social, &v, Os::Windows, EncodePurpose::Export, &["mf-dx12"])
            .unwrap()
    };
    assert_eq!(backends(&held(&dx12)).0, vec!["mf-ms"]);
    assert!(held(&dx12).video.qualified().is_empty());
    assert_eq!(backends(&held(&both)).0, vec!["mf-hw", "mf-ms"]);
}
