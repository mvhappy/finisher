//! The capability probe (plan 6B-1 Task 8): every row reported, the closed guidance table,
//! encoders that fail their test clip left out, session limits counted, and (macOS) the report
//! of this machine. Platform rows skip with a notice where the machine lacks the feature;
//! `FIN_REQUIRE_PLATFORM_CODECS=1` fails them instead.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use fin_codecs::probe::{
    self, AUDIO_ROWS, DECODE_DEADLINE, Deadlines, GAPS, Gap, MAX_SESSIONS, ROWS, guidance,
};
use fin_codecs::testing::fake::{
    DecodeBehaviour, EncodeBehaviour, FakeDecoderBackend, FakeEncoderBackend,
};
use fin_codecs::{DecoderBackend, EncoderBackend, ProbeResult, StreamDesc};
use fin_media::VideoCodec::{self, Av1, H264, Hevc, ProRes, Vp9};
use fin_media::backend::VendorClass;
use fin_media::jobs::Profile;
use fin_media::jobs::{
    AudioProfile, Batch, CapLevel, CodecCaps, Direction, ExclusionReason, GuidanceCode,
};
use fin_media::{AudioCodec, Chroma};

fn rows(r: &probe::Report, codec: VideoCodec) -> Vec<&CodecCaps> {
    r.codecs.iter().filter(|c| c.codec == codec).collect()
}

fn codes(row: &CodecCaps) -> Vec<(GuidanceCode, Option<Batch>)> {
    row.guidance.iter().map(|g| (g.code, g.batch)).collect()
}

fn names(row: &CodecCaps, direction: Direction) -> Vec<&str> {
    (row.backends.iter())
        .filter(|b| b.direction == direction)
        .map(|b| b.name.as_str())
        .collect()
}

/// The guidance a software-only AV1 row may carry here: none, but on Windows without the AV1
/// Video Extension (a hosted runner, #228) the platform's own gap, which
/// `FIN_REQUIRE_PLATFORM_CODECS=1` makes a failure.
fn av1_gaps_here() -> Vec<GuidanceCode> {
    #[cfg(windows)]
    if !fin_codecs::mf::decodes(Av1) {
        assert!(
            std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
            "FIN_REQUIRE_PLATFORM_CODECS=1 but the AV1 Video Extension is not installed"
        );
        return vec![GuidanceCode::Av1Extension, GuidanceCode::LtscStoreCodecs];
    }
    Vec::new()
}

#[test]
fn report_lists_every_codec_row() {
    let r = probe::probe(&ProbeResult::software_only());
    let got: Vec<_> = (r.codecs.iter())
        .map(|c| (c.codec, c.profile.unwrap(), c.bit_depth.unwrap()))
        .collect();
    let want: Vec<_> = ROWS.iter().map(|(c, p, d, _)| (*c, *p, *d)).collect();
    assert_eq!(got, want);
    assert_eq!(
        r.audio
            .iter()
            .map(|a| (a.codec, a.profile))
            .collect::<Vec<_>>(),
        AUDIO_ROWS
    );
    // Every level is what its backends say.
    for row in &r.codecs {
        for (direction, level) in [
            (Direction::Decode, row.decode),
            (Direction::Encode, row.encode),
        ] {
            let served = row.backends.iter().filter(|b| b.direction == direction);
            let want = served.map(|b| b.hw).max().map_or(CapLevel::None, |hw| {
                if hw { CapLevel::Hw } else { CapLevel::Sw }
            });
            assert_eq!(level, want, "{row:?}");
        }
    }
    let av1_gaps = av1_gaps_here();
    for row in rows(&r, Av1) {
        assert_eq!((row.decode, row.encode), (CapLevel::Sw, CapLevel::Sw));
        assert_eq!(names(row, Direction::Decode), ["dav1d"]);
        assert_eq!(names(row, Direction::Encode), ["svt-av1"]);
        assert!(
            row.guidance.iter().all(|g| av1_gaps.contains(&g.code)),
            "{row:?}"
        );
    }
    for c in [H264, Hevc, Vp9, ProRes] {
        for row in rows(&r, c) {
            assert_eq!((row.decode, row.encode), (CapLevel::None, CapLevel::None));
            assert!(row.backends.is_empty());
        }
    }
    // OS-neutral gaps: HEVC export and ProRes decode take the codec plugin.
    let plugin = (GuidanceCode::CodecPlugin, None);
    for row in rows(&r, Hevc) {
        assert!(codes(row).contains(&plugin), "{row:?}");
    }
    assert!(codes(rows(&r, ProRes)[0]).contains(&plugin));
    // No row waits on a later batch for its video decoder (6B-2 Task 10): Linux decodes H.264
    // and HEVC through the codec plugin only, VP9 through libvpx (not in the software pair).
    for row in &r.codecs {
        assert!(
            !row.guidance
                .iter()
                .any(|g| g.code == GuidanceCode::LaterBatch),
            "{row:?}"
        );
    }
    for c in [H264, Hevc] {
        let decode_plugin = rows(&r, c)[0]
            .guidance
            .iter()
            .any(|g| g.code == GuidanceCode::CodecPlugin && g.direction == Some(Direction::Decode));
        assert_eq!(decode_plugin, cfg!(target_os = "linux"), "{c:?}");
    }
    if cfg!(target_os = "linux") {
        assert!(
            codes(rows(&r, H264)[0]).contains(&plugin),
            "H.264 export on Linux"
        );
        // VP9: libvpx where fin-vpx-sys builds it (x86_64, aarch64: #376), else the codec plugin
        // (#588).
        let vp9 = codes(rows(&r, Vp9)[0]);
        if libvpx_built() {
            assert!(vp9.is_empty(), "libvpx is built: {vp9:?}");
        } else {
            assert_eq!(vp9, [plugin], "no libvpx on this processor");
        }
    }
    // The software pair: SVT-AV1 listed with no clip; nothing left out.
    assert_eq!(r.encoders.len(), 1);
    let e = &r.encoders[0];
    assert_eq!((e.backend.as_str(), e.codec, e.hw), ("svt-av1", Av1, false));
    assert_eq!(
        (e.intra_only, e.intra_fps, e.session_limit),
        (false, None, None)
    );
    assert!(r.excluded.is_empty());
    // AAC: Linux's own (6C Decision 9, sp6 §26.7 residual 19), AudioToolbox on macOS (6C Task
    // 15), Media Foundation on Windows (6C Task 16). HE-AAC: the OS codec on macOS and Windows,
    // the codec plugin on Linux (Task 17).
    let (aac, he) = (&r.audio[0], &r.audio[1]);
    assert_eq!((aac.codec, aac.profile), (AudioCodec::Aac, None));
    assert_eq!(
        (he.codec, he.profile),
        (AudioCodec::Aac, Some(AudioProfile::HeAac))
    );
    let g = |row: &fin_media::jobs::AudioCodecCaps| -> Vec<_> {
        row.guidance.iter().map(|g| (g.code, g.batch)).collect()
    };
    if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
        assert_eq!((aac.decode, aac.encode), (CapLevel::Sw, CapLevel::Sw));
        assert!(aac.guidance.is_empty(), "{aac:?}");
    } else {
        assert_eq!((aac.decode, aac.encode), (CapLevel::None, CapLevel::None));
        assert_eq!(g(aac), [(GuidanceCode::LaterBatch, Some(Batch::B6c))]);
    }
    assert_eq!(he.encode, CapLevel::None, "HE-AAC encoding is not offered");
    if cfg!(any(target_os = "macos", windows)) {
        assert_eq!(he.decode, CapLevel::Sw);
        assert!(he.guidance.is_empty(), "{he:?}");
    } else if cfg!(target_os = "linux") {
        assert_eq!(he.decode, CapLevel::None);
        assert_eq!(g(he), [(GuidanceCode::CodecPlugin, None)]);
    } else {
        assert_eq!(g(he), [(GuidanceCode::LaterBatch, Some(Batch::B6c))]);
    }
    let opus = r
        .audio
        .iter()
        .find(|a| a.codec == AudioCodec::Opus)
        .unwrap();
    assert_eq!((opus.decode, opus.encode), (CapLevel::Sw, CapLevel::Sw));
}

#[test]
fn guidance_is_a_closed_table() {
    // Every gap once, in declaration order (a variant left out of `GAPS` shifts the ordinals).
    for (i, g) in GAPS.iter().enumerate() {
        assert_eq!(*g as usize, i, "{g:?}");
    }
    assert_eq!(GAPS.len(), Gap::Vp9PluginLinux as usize + 1);
    // Every code has a row and every row a fix: plain text, no path.
    let all = |c: GuidanceCode| match c {
        GuidanceCode::HevcExtensions
        | GuidanceCode::Av1Extension
        | GuidanceCode::MediaFeaturePack
        | GuidanceCode::LtscStoreCodecs
        | GuidanceCode::GpuDriver
        | GuidanceCode::CodecPlugin
        | GuidanceCode::LaterBatch => c,
    };
    let codes = [
        GuidanceCode::HevcExtensions,
        GuidanceCode::Av1Extension,
        GuidanceCode::MediaFeaturePack,
        GuidanceCode::LtscStoreCodecs,
        GuidanceCode::GpuDriver,
        GuidanceCode::CodecPlugin,
        GuidanceCode::LaterBatch,
    ];
    for c in codes.map(all) {
        assert!(
            GAPS.iter().any(|g| guidance::row(*g).code == c),
            "{c:?} has no row"
        );
    }
    for g in GAPS {
        let r = guidance::row(*g);
        assert!(r.fix.len() > 20, "{g:?}");
        assert!(
            !r.fix.contains('/') && !r.fix.contains('\\'),
            "{g:?}: {}",
            r.fix
        );
        // A later batch names its batch; nothing else does.
        assert_eq!(
            r.batch.is_some(),
            r.code == GuidanceCode::LaterBatch,
            "{g:?}"
        );
        assert_eq!(guidance::guidance(*g).fix, r.fix);
    }
    // LTSC's list is unverified (plan Task 21 row 6).
    assert!(guidance::row(Gap::LtscStoreCodecs).fix.contains("may lack"));
    let twice = guidance::lines(&[Gap::H26xPluginLinux, Gap::H26xPluginLinux]);
    assert_eq!(twice.len(), 1);
}

/// Each gap says which direction it is about (absent: both), so a refusal of one direction
/// passes on that direction's guidance only (6E Task 3 review: an encode refusal takes encode
/// guidance only).
#[test]
fn guidance_rows_name_their_direction() {
    use Direction::{Decode, Encode};
    let want = |g: Gap| match g {
        Gap::HevcExtensions
        | Gap::Av1Extension
        | Gap::GpuDriverDecode
        | Gap::ProResPlugin
        | Gap::H26xPluginLinux
        | Gap::Vp9PluginLinux
        | Gap::HeAacPluginLinux => Some(Decode),
        Gap::EncoderFailedClip
        | Gap::EncoderHungClip
        | Gap::EncoderBusyOpen
        | Gap::HevcExportPlugin
        | Gap::H264ExportPluginLinux => Some(Encode),
        Gap::MediaFeaturePack | Gap::LtscStoreCodecs | Gap::OsAacLater => None,
    };
    for g in GAPS {
        assert_eq!(guidance::row(*g).direction, want(*g), "{g:?}");
        assert_eq!(guidance::guidance(*g).direction, want(*g), "{g:?}");
    }
    let line = serde_json::to_value(guidance::guidance(Gap::H264ExportPluginLinux)).unwrap();
    assert_eq!(line["direction"], "encode");
    let both = serde_json::to_value(guidance::guidance(Gap::MediaFeaturePack)).unwrap();
    assert!(both.get("direction").is_none(), "{both}");
}

fn probe_of(encoders: Vec<Arc<dyn EncoderBackend>>) -> probe::Report {
    // The retry of a hung clip waits a second here, not `RETRY_DEADLINE`'s twelve.
    let retry = Duration::from_secs(1);
    let d = Deadlines {
        retry,
        ..Deadlines::default()
    };
    probe::probe_within(&encoders_only(encoders), d)
}

fn encoders_only(encoders: Vec<Arc<dyn EncoderBackend>>) -> ProbeResult {
    ProbeResult::new(Vec::<Arc<dyn DecoderBackend>>::new(), encoders)
}

/// A clip's deadline of a second (the fakes hang for good or answer at once), its retry's
/// `retry`; the intra-only clip, which has no retry, a minute (it answers at once, and is not
/// to miss its deadline on a loaded host).
fn quick(retry: Duration) -> Deadlines {
    Deadlines {
        clip: Some(Duration::from_secs(1)),
        intra: Some(Duration::from_secs(60)),
        decode: DECODE_DEADLINE,
        retry,
        budget: probe::RETRY_BUDGET.max(retry),
    }
}

#[test]
fn a_clip_late_once_passes_on_its_retry() {
    // #1018: a busy machine starves the encoder's first session past its deadline. A missed
    // deadline is not evidence of no capability: the clip is tried again, more patiently, and
    // passes; the first session, still wedged, counts towards the session limit.
    let vt = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .hanging_first(1)
        .session_limit(3)
        .arc();
    let r = probe::probe_within(&encoders_only(vec![vt]), quick(Duration::from_secs(60)));
    assert!(r.excluded.is_empty(), "{:?}", r.excluded);
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Hw);
    assert!(!r.provisional);
    assert_eq!(r.encoders[0].session_limit, Some(3));
}

#[test]
fn a_passed_clip_counts_one_session_at_least() {
    // Another process takes every session once the clip's has passed (a busy machine): the
    // intra-only clip and the count open none, but the clip's own session proves one. The count
    // measured nothing, so the report is provisional (review S1): the re-probe counts again.
    let vt = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .session_limit(1)
        .opening_at_most(1)
        .arc();
    let r = probe_of(vec![vt]);
    assert_eq!(r.encoders[0].session_limit, Some(1), "{:?}", r.encoders);
    assert!(r.provisional && r.excluded.is_empty(), "{r:?}");
}

#[test]
fn a_first_session_only_late_is_not_counted_once_it_ended() {
    // Review S2: the clip's first session was late, not stuck: it went on once the retry
    // opened, and ended (its slot free) before the count, which does not count it again.
    let vt = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .late_first()
        .session_limit(3)
        .arc();
    let mut d = quick(Duration::from_secs(60));
    d.clip = Some(Duration::from_millis(200));
    let r = probe::probe_within(&encoders_only(vec![vt]), d);
    assert!(r.excluded.is_empty() && !r.provisional, "{r:?}");
    assert_eq!(r.encoders[0].session_limit, Some(3), "{:?}", r.encoders);
}

#[test]
fn retries_stop_once_the_budget_is_spent() {
    // Review B1: every backend misses both its deadlines (a host busy for the whole probe).
    // Retrying adds at most the budget, however many miss: the product's 4 s, 12 s and 12 s
    // scaled to 100, 300 and 300 ms here. The first hung retry takes its whole deadline, which
    // is the whole budget, so one of the four backends is retried and the others are left out
    // at once. Every row they serve says `unknown`, and the report is provisional.
    let names = ["videotoolbox", "mf-ms", "mf-hw", "mf-dx12"];
    let fakes: Vec<_> = (names.iter())
        .map(|n| {
            (FakeEncoderBackend::new(n, true, &[H264]))
                .hanging_first(2)
                .arc()
        })
        .collect();
    let ms = Duration::from_millis;
    let d = Deadlines {
        clip: Some(ms(100)),
        intra: None,
        decode: ms(100),
        retry: ms(300),
        budget: ms(300),
    };
    let all = (fakes.iter()).map(|f| f.clone() as Arc<dyn EncoderBackend>);
    let r = probe::probe_within(&encoders_only(all.collect()), d);
    let retried: u32 = (fakes.iter())
        .map(|f| f.opened.load(Ordering::SeqCst) - 1)
        .sum();
    assert_eq!(retried, 1, "retries");
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Unknown);
    assert!(r.provisional && r.encoders.is_empty(), "{r:?}");
    let hung = (r.excluded.iter()).filter(|x| x.reason == ExclusionReason::Hung);
    assert_eq!(hung.count(), names.len(), "{:?}", r.excluded);
}

#[test]
fn a_timeout_leaves_unknown_only_the_rows_its_backend_serves() {
    // Review N1: an 8-bit-only platform AV1 decoder times out on its fixture. The 8-bit row it
    // serves is `unknown`; the 10-bit row, which it never served, is `none`.
    let vt = (FakeDecoderBackend::new("videotoolbox", true, &[Av1]))
        .behaving(DecodeBehaviour::Hang)
        .max_depth(8);
    let backends = ProbeResult::new(vec![vt.arc()], vec![Arc::new(fin_codecs::av1::SvtBackend)]);
    let ms = Duration::from_millis;
    let d = Deadlines {
        decode: ms(200),
        retry: ms(200),
        ..Deadlines::default()
    };
    let r = probe::probe_within(&backends, d);
    let av1: Vec<_> = (rows(&r, Av1).iter())
        .map(|row| (row.bit_depth, row.decode))
        .collect();
    assert_eq!(
        av1,
        [(Some(8), CapLevel::Unknown), (Some(10), CapLevel::None)]
    );
    assert!(r.provisional);
}

#[test]
fn a_clip_late_twice_is_unknown_until_a_later_probe() {
    // Late on its retry too: left out as hung, and the row says `unknown`, never `none`; the
    // report is provisional (not kept), so the next probe asks again and finds the encoder.
    let vt = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .hanging_first(2)
        .arc();
    let backends = encoders_only(vec![vt]);
    let r = probe::probe_within(&backends, quick(Duration::from_millis(500)));
    let h264 = rows(&r, H264)[0];
    assert_eq!(h264.encode, CapLevel::Unknown, "{h264:?}");
    assert!(r.provisional && r.encoders.is_empty());
    let out: Vec<_> = (r.excluded.iter())
        .map(|x| (x.backend.as_str(), x.reason, x.code.as_str()))
        .collect();
    assert_eq!(
        out,
        [("videotoolbox", ExclusionReason::Hung, "ENCODER_HUNG")]
    );
    let fixes: Vec<_> = h264.guidance.iter().map(|g| g.fix.as_str()).collect();
    assert!(
        fixes.contains(&guidance::row(Gap::EncoderHungClip).fix),
        "{h264:?}"
    );
    assert!(
        !fixes.contains(&guidance::row(Gap::EncoderFailedClip).fix),
        "{h264:?}"
    );
    assert_eq!(serde_json::to_value(h264.encode).unwrap(), "unknown");
    let r = probe::probe_within(&backends, quick(Duration::from_secs(60)));
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Hw);
    assert!(!r.provisional && r.excluded.is_empty());
}

#[test]
fn failed_encoder_left_out() {
    let good = FakeEncoderBackend::new("videotoolbox", true, &[H264]).arc();
    let fails = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
        .behaving(EncodeBehaviour::UnsupportedOpen)
        .arc();
    let hangs = (FakeEncoderBackend::new("mf-ms", true, &[H264]))
        .behaving(EncodeBehaviour::HangAfter(3))
        .arc();
    let r = probe_of(vec![fails, hangs, good.clone()]);
    let listed: Vec<_> = r.encoders.iter().map(|e| e.backend.as_str()).collect();
    assert_eq!(listed, ["videotoolbox"]);
    let out: Vec<_> = (r.excluded.iter())
        .map(|x| (x.backend.as_str(), x.codec, x.reason, x.code.as_str()))
        .collect();
    assert_eq!(
        out,
        [
            (
                "mf-hw",
                H264,
                ExclusionReason::OpenFailed,
                "CODEC_UNAVAILABLE"
            ),
            ("mf-ms", H264, ExclusionReason::Hung, "ENCODER_HUNG"),
        ]
    );
    let h264 = rows(&r, H264)[0];
    assert_eq!(names(h264, Direction::Encode), ["videotoolbox"]);
    assert_eq!(h264.encode, CapLevel::Hw);
    assert!(
        codes(h264).contains(&(GuidanceCode::GpuDriver, None)),
        "{h264:?}"
    );
    // A hang may be the machine's load: the report is provisional (not kept for good).
    assert!(r.provisional);
    let gpu_driver: Vec<_> = (h264.guidance.iter())
        .filter(|g| g.code == GuidanceCode::GpuDriver)
        .map(|g| g.fix.as_str())
        .collect();
    assert_eq!(
        gpu_driver,
        [
            guidance::row(Gap::EncoderFailedClip).fix,
            guidance::row(Gap::EncoderHungClip).fix
        ]
    );
    // The fake's clip has one keyframe: no intra-only claim, no speed.
    let e = &r.encoders[0];
    assert_eq!((e.hw, e.intra_only, e.intra_fps), (true, false, None));
    assert!(good.opened.load(std::sync::atomic::Ordering::SeqCst) >= 2);

    // Alone, the failing ones leave the row without an encoder.
    let fails = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
        .behaving(EncodeBehaviour::UnsupportedOpen)
        .arc();
    let r = probe_of(vec![fails]);
    assert!(r.encoders.is_empty());
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::None);
    // A clip that failed is the backend's, not the load's: final.
    assert!(!r.provisional);
    let h264 = rows(&r, H264)[0];
    assert!(!codes(h264).is_empty());
    assert!(
        (h264.guidance.iter()).all(|g| g.fix != guidance::row(Gap::EncoderHungClip).fix),
        "{h264:?}"
    );
}

/// The fake VideoToolbox H.264 encoder whose first `n` opens fail as under contention (#1018
/// c16810: `quality` refused, -12900), with three sessions.
fn busy_vt(n: u32) -> Arc<FakeEncoderBackend> {
    (FakeEncoderBackend::new("videotoolbox", true, &[H264, Hevc]))
        .failing_open_first(n)
        .session_limit(3)
        .arc()
}

#[test]
fn an_encoder_that_did_not_open_once_passes_on_its_retry() {
    // #1018 (orch decision 2026-12-01, c16833): an open failure that is not a definite one may
    // be the machine's load. The clip is tried once more and passes: listed, `hw`, final.
    let vt = busy_vt(1);
    let r = probe_of(vec![vt.clone()]);
    assert!(r.excluded.is_empty() && !r.provisional, "{r:?}");
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Hw);
    assert_eq!(r.encoders[0].session_limit, Some(3), "{:?}", r.encoders);
    assert_eq!(vt.fail_open_first.load(Ordering::SeqCst), 0);
}

#[test]
fn an_encoder_that_did_not_open_twice_is_unknown_until_a_later_probe() {
    // Its retry fails too: left out as `openFailed`, its rows `unknown` (never `none`) with the
    // busy guidance, and the report provisional, so the next probe asks again and finds it.
    let vt = busy_vt(2);
    let r = probe_of(vec![vt.clone()]);
    assert!(r.provisional && r.encoders.is_empty(), "{r:?}");
    let out: Vec<_> = (r.excluded.iter())
        .map(|x| (x.backend.as_str(), x.codec, x.reason, x.code.as_str()))
        .collect();
    assert_eq!(
        out,
        [(
            "videotoolbox",
            H264,
            ExclusionReason::OpenFailed,
            "ENCODE_FAILED"
        ),]
    );
    assert_eq!(vt.attempts.load(Ordering::SeqCst), 2, "one retry");
    let h264 = rows(&r, H264)[0];
    assert_eq!(h264.encode, CapLevel::Unknown, "{h264:?}");
    let fixes: Vec<_> = h264.guidance.iter().map(|g| g.fix.as_str()).collect();
    // The busy guidance is there; the platform may add its own (Linux: no built-in decoder).
    assert!(
        fixes.contains(&guidance::row(Gap::EncoderBusyOpen).fix),
        "{h264:?}"
    );
    // The policy makes no HEVC proxies on it: never tested, its rows `none` (review N1: only
    // the rows the busy backend serves are `unknown`).
    for row in rows(&r, Hevc) {
        assert_eq!(row.encode, CapLevel::None, "{row:?}");
    }
    let r = probe_of(vec![vt]);
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Hw);
    assert!(!r.provisional && r.excluded.is_empty(), "{r:?}");
}

#[test]
fn a_transient_open_failure_finds_the_budget_spent() {
    // The budget went to another backend's hung retry: no retry, but the rows still say
    // `unknown` and the report is provisional.
    let hangs = (FakeEncoderBackend::new("mf-ms", true, &[H264]))
        .hanging_first(2)
        .arc();
    let vt = busy_vt(1);
    let ms = Duration::from_millis;
    let d = Deadlines {
        clip: Some(ms(100)),
        intra: None,
        decode: ms(100),
        retry: ms(300),
        budget: ms(300),
    };
    let r = probe::probe_within(&encoders_only(vec![hangs, vt.clone()]), d);
    assert_eq!(vt.attempts.load(Ordering::SeqCst), 1, "no retry");
    let h264 = rows(&r, H264)[0];
    assert_eq!(h264.encode, CapLevel::Unknown);
    let fixes: Vec<_> = h264.guidance.iter().map(|g| g.fix.as_str()).collect();
    assert!(
        fixes.contains(&guidance::row(Gap::EncoderBusyOpen).fix),
        "{h264:?}"
    );
    assert!(
        !fixes.contains(&guidance::row(Gap::EncoderFailedClip).fix),
        "{h264:?}"
    );
    assert!(r.provisional && r.encoders.is_empty(), "{r:?}");
}

#[test]
fn a_definite_open_failure_is_final_without_a_retry() {
    // `CODEC_UNAVAILABLE` (`kVTCouldNotFindVideoEncoderErr`): the encoder is not here. Final
    // `none`, no retry, not provisional; the guidance is the failed clip's.
    let vt = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .behaving(EncodeBehaviour::UnsupportedOpen)
        .arc();
    let r = probe_of(vec![vt.clone()]);
    assert!(!r.provisional && r.encoders.is_empty(), "{r:?}");
    let h264 = rows(&r, H264)[0];
    assert_eq!(h264.encode, CapLevel::None, "{h264:?}");
    let fixes: Vec<_> = h264.guidance.iter().map(|g| g.fix.as_str()).collect();
    assert!(
        fixes.contains(&guidance::row(Gap::EncoderFailedClip).fix),
        "{h264:?}"
    );
    assert!(
        !fixes.contains(&guidance::row(Gap::EncoderBusyOpen).fix),
        "{h264:?}"
    );
    let out: Vec<_> = r
        .excluded
        .iter()
        .map(|x| (x.reason, x.code.as_str()))
        .collect();
    assert_eq!(out, [(ExclusionReason::OpenFailed, "CODEC_UNAVAILABLE")]);
    assert_eq!(vt.attempts.load(Ordering::SeqCst), 1, "no retry");
}

#[test]
fn hw_is_the_session_s_answer() {
    // A backend that prefers hardware but whose session runs in software: tested, listed, and
    // reported `sw` (so neither the proxy codec choice nor `hwenc` counts it).
    let soft = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .reporting_hw(Some(false))
        .arc();
    let r = probe_of(vec![soft]);
    assert_eq!(r.encoders.len(), 1);
    assert!(!r.encoders[0].hw);
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Sw);
}

#[test]
fn session_limit_counted() {
    for (limit, want) in [(Some(2), 2), (Some(1), 1), (None, MAX_SESSIONS)] {
        let mut fake = FakeEncoderBackend::new("mf-hw", true, &[H264]);
        if let Some(n) = limit {
            fake = fake.session_limit(n);
        }
        let r = probe_of(vec![fake.arc()]);
        assert_eq!(r.encoders.len(), 1, "{limit:?}");
        assert_eq!(r.encoders[0].session_limit, Some(want), "{limit:?}");
        assert!(r.excluded.is_empty());
    }
}

#[test]
fn intra_only_measured_even_with_one_session() {
    // An encoder that honours intra-only (every packet a keyframe) is timed at it, also when it
    // takes one session at a time: the clip's session is closed before the intra-only one opens,
    // and closing waits until the encoder is gone (its session slot takes 300 ms to free here:
    // a close that did not wait would find the slot still taken and measure nothing).
    for (limit, sessions) in [(None, MAX_SESSIONS), (Some(1), 1)] {
        let mut fake = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
            .honouring_intra()
            .slow_release(Duration::from_millis(300));
        if let Some(n) = limit {
            fake = fake.session_limit(n);
        }
        let r = probe_of(vec![fake.arc()]);
        assert!(r.excluded.is_empty(), "{limit:?}: {:?}", r.excluded);
        let e = &r.encoders[0];
        assert!(e.intra_only, "{limit:?}: {e:?}");
        assert!(e.intra_fps.is_some_and(|f| f > 0), "{limit:?}: {e:?}");
        assert_eq!(e.session_limit, Some(sessions), "{limit:?}");
    }
}

#[test]
fn failed_intra_clip_keeps_the_session_limit() {
    // The intra-only clip fails (frame 2 errs) or hangs (frame 2 blocks) after the clip passed.
    // A failed session is closed before the sessions are counted (its slot takes 300 ms to
    // free), and a hung one still holds its slot: either way the limit is the backend's.
    for (intra, limit) in [
        (EncodeBehaviour::FailAfter(2), 2),
        (EncodeBehaviour::HangAfter(2), 3),
    ] {
        let fake = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
            .honouring_intra()
            .intra_behaving(intra)
            .session_limit(limit)
            .slow_release(Duration::from_millis(300));
        let r = probe_of(vec![fake.arc()]);
        assert!(r.excluded.is_empty(), "{intra:?}: {:?}", r.excluded);
        let e = &r.encoders[0];
        assert_eq!((e.intra_only, e.intra_fps), (false, None), "{intra:?}");
        assert_eq!(e.session_limit, Some(limit), "{intra:?}");
        // A hung intra-only clip may be the machine's load, as a hung clip is: the report is
        // provisional, so all-intra proxies are not off for the run (review round 2, 4). A
        // failed one is the encoder's: final.
        let hung = matches!(intra, EncodeBehaviour::HangAfter(_));
        assert_eq!(r.provisional, hung, "{intra:?}");
    }
}

#[test]
fn refused_intra_clip_leaves_the_report_final() {
    // An intra-only clip whose session does not open for a definite reason (the open-failure
    // rule) is the encoder's answer: listed without all-intra, and the report stays final
    // (#1018 final review O1).
    let fake = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
        .honouring_intra()
        .intra_behaving(EncodeBehaviour::UnsupportedOpen)
        .session_limit(2);
    let r = probe_of(vec![fake.arc()]);
    assert!(r.excluded.is_empty(), "{:?}", r.excluded);
    let e = &r.encoders[0];
    assert_eq!((e.intra_only, e.intra_fps), (false, None), "{e:?}");
    assert!(!r.provisional);
}

#[test]
fn a_busy_intra_clip_leaves_the_report_provisional() {
    // #1018 (owner decision 2026-12-03): an intra-only clip whose session does not open for a
    // transient reason (VideoToolbox's -12900 on `quality` under contention) is retried once,
    // alone; failing again, the encoder stays listed (its clip passed) without all-intra, and
    // the report is provisional, so the false all-intra answer is not kept and a later probe
    // asks again.
    let vt = (FakeEncoderBackend::new("videotoolbox", true, &[H264]))
        .honouring_intra()
        .intra_behaving(EncodeBehaviour::BusyOpen)
        .session_limit(3);
    let vt = vt.arc();
    let r = probe_of(vec![vt.clone()]);
    assert!(r.excluded.is_empty(), "{:?}", r.excluded);
    // The clip, the intra-only clip beside it and once more alone (its retry), then the count:
    // three sessions and the open that finds the limit.
    assert_eq!(vt.attempts.load(Ordering::SeqCst), 1 + 2 + 4, "one retry");
    let e = &r.encoders[0];
    assert!(e.hw && e.session_limit == Some(3), "{e:?}");
    assert_eq!((e.intra_only, e.intra_fps), (false, None), "{e:?}");
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::Hw);
    assert!(r.provisional, "{r:?}");
}

/// A fake AV1 platform decoder (VideoToolbox's name and class) beside dav1d, and SVT-AV1 to
/// make the AV1 fixture.
fn av1_platform(behaviour: DecodeBehaviour) -> ProbeResult {
    let vt = (FakeDecoderBackend::new("videotoolbox", true, &[Av1])).behaving(behaviour);
    ProbeResult::new(
        vec![vt.arc(), Arc::new(fin_codecs::av1::Dav1dBackend)],
        vec![Arc::new(fin_codecs::av1::SvtBackend)],
    )
}

fn av1_8bit() -> StreamDesc {
    StreamDesc {
        codec: Av1,
        profile: Some(Profile::Main),
        bit_depth: 8,
        chroma: Chroma::Yuv420,
    }
}

#[test]
fn failed_platform_decoder_dropped() {
    // A platform decoder that decodes its fixture is listed first, on hardware.
    let backends = av1_platform(DecodeBehaviour::Correct);
    let r = probe::probe(&backends);
    for row in rows(&r, Av1) {
        assert_eq!(
            names(row, Direction::Decode),
            ["videotoolbox", "dav1d"],
            "{row:?}"
        );
    }
    assert_eq!(rows(&r, Av1)[0].decode, CapLevel::Hw);
    // One whose fixture fails is dropped from every AV1 row (10-bit, with no fixture, too).
    for bad in [DecodeBehaviour::Corrupt, DecodeBehaviour::FailOpen] {
        let backends = av1_platform(bad);
        let r = probe::probe(&backends);
        for row in rows(&r, Av1) {
            assert_eq!(names(row, Direction::Decode), ["dav1d"], "{bad:?}: {row:?}");
            assert_eq!(row.decode, CapLevel::Sw);
        }
        assert!(!r.provisional, "{bad:?}");
        let dropped: Vec<_> = (r.dropped.iter())
            .map(|d| (d.backend.as_str(), d.class, d.codec, d.reason))
            .collect();
        assert_eq!(
            dropped,
            [(
                "videotoolbox",
                VendorClass::Os,
                Av1,
                ExclusionReason::Failed
            )],
            "{bad:?}"
        );
        // The host plans the key with the class of the report's first decoder (software); a
        // worker opening by that class tries dav1d first, never the dropped decoder (S1).
        let class = rows(&r, Av1)[0].backends[0].class;
        assert_eq!(class, VendorClass::Software);
        let first = backends
            .preferring(class)
            .decoder_candidates(&av1_8bit(), None)[0]
            .clone();
        assert_eq!(first.entry().name, "dav1d", "{bad:?}");
        // Without the plan the dropped one would come first (hardware, OS class).
        let unplanned = backends.decoder_candidates(&av1_8bit(), None)[0].clone();
        assert_eq!(unplanned.entry().name, "videotoolbox");
    }
}

#[test]
fn hung_platform_decoder_dropped_in_time() {
    // A wedged platform decoder cannot hold up `media.capabilities`: its fixture's decode is
    // abandoned at the deadline and once more at the retry's (#1018), the decoder dropped, and
    // the report provisional. The bound is what the same probe takes with a healthy decoder here
    // (#588: under emulation, or beside a parallel suite, every probe is slower) plus less than
    // two waits, so a decoder waited out once per row instead of dropped after the first still
    // fails on any host. Deadlines of a second each here.
    let second = Duration::from_secs(1);
    let d = Deadlines {
        decode: second,
        retry: second,
        ..Deadlines::default()
    };
    let started = Instant::now();
    probe::probe_within(&av1_platform(DecodeBehaviour::Correct), d);
    let healthy = started.elapsed();
    let started = Instant::now();
    let r = probe::probe_within(&av1_platform(DecodeBehaviour::Hang), d);
    let took = started.elapsed();
    let wait = d.decode + d.retry;
    assert!(took >= wait, "{took:?}");
    let bound = wait * 3 / 2 + healthy * 2;
    assert!(took < bound, "{took:?} (healthy probe {healthy:?})");
    for row in rows(&r, Av1) {
        assert_eq!(names(row, Direction::Decode), ["dav1d"], "{row:?}");
    }
    assert!(r.provisional);
    assert!(r.excluded.is_empty());
    let dropped: Vec<_> = (r.dropped.iter())
        .map(|d| (d.backend.as_str(), d.reason))
        .collect();
    assert_eq!(dropped, [("videotoolbox", ExclusionReason::Hung)]);
}

#[test]
fn preferred_class_comes_first() {
    let backends = av1_platform(DecodeBehaviour::Correct);
    let order = |p: &ProbeResult| -> Vec<&'static str> {
        (p.decoder_candidates(&av1_8bit(), None).iter())
            .map(|d| d.entry().name)
            .collect()
    };
    assert_eq!(order(&backends), ["videotoolbox", "dav1d"]);
    assert_eq!(
        order(&backends.preferring(VendorClass::Os)),
        ["videotoolbox", "dav1d"]
    );
    assert_eq!(
        order(&backends.preferring(VendorClass::Software)),
        ["dav1d", "videotoolbox"]
    );
    // A class nothing here decodes with leaves the usual order (the key check refuses it).
    assert_eq!(
        order(&backends.preferring(VendorClass::Gpu)),
        ["videotoolbox", "dav1d"]
    );
}

/// The report of this machine, as the worker answers it (no GPU here).
#[cfg(target_os = "macos")]
fn answer(r: &probe::Report) -> fin_media::jobs::MediaCapabilities {
    fin_media::jobs::MediaCapabilities {
        codecs: r.codecs.clone(),
        audio: r.audio.clone(),
        encoders: r.encoders.clone(),
        excluded: r.excluded.clone(),
        dropped: r.dropped.clone(),
        provisional: r.provisional,
        gpu: None,
        worker: fin_media::jobs::WorkerInfo {
            version: "test".into(),
            render_version: fin_media::RENDER_VERSION,
            sandbox: fin_media::jobs::WorkerSandbox::None,
            shader_digest: None,
            quality_check: None,
        },
    }
}

#[cfg(target_os = "macos")]
fn skip(what: &str) {
    if std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() == Ok("1") {
        panic!("FIN_REQUIRE_PLATFORM_CODECS=1: {what}");
    }
    eprintln!("NOTICE: skipping {what}");
}

#[cfg(target_os = "macos")]
#[test]
fn report_matches_this_machine() {
    // Strict: nothing may be left out. A timeout may be the machine's load (other builds), so a
    // provisional report is probed again, as finisherd does (up to three probes here); a
    // failure that is not a timeout fails at once.
    let mut r = probe::capabilities();
    for _ in 1..3 {
        let hung_only = (r.excluded.iter()).all(|x| x.reason == ExclusionReason::Hung);
        if !r.provisional || !hung_only {
            break;
        }
        eprintln!(
            "NOTICE: provisional report (a timeout; machine load?), probing again: {:?}",
            r.excluded
        );
        r = probe::capabilities();
    }
    let summary: Vec<String> = (r.codecs.iter())
        .map(|c| {
            let g: Vec<String> = codes(c)
                .iter()
                .map(|(c, b)| format!("{c:?}{b:?}"))
                .collect();
            format!(
                "{:?} {:?} {}-bit: decode {:?} encode {:?} {:?} {g:?}",
                c.codec,
                c.profile.unwrap(),
                c.bit_depth.unwrap(),
                c.decode,
                c.encode,
                c.backends
                    .iter()
                    .map(|b| (&b.name, b.direction, b.hw))
                    .collect::<Vec<_>>()
            )
        })
        .collect();
    eprintln!("probe took {:?}\n{}", r.took, summary.join("\n"));
    eprintln!("encoders {:?}\nexcluded {:?}", r.encoders, r.excluded);
    let decodes_hw = |codec, depth| {
        let row = rows(&r, codec)
            .into_iter()
            .find(|c| c.bit_depth == Some(depth))
            .unwrap();
        assert_eq!(names(row, Direction::Decode)[0], "videotoolbox", "{row:?}");
        row.decode
    };
    assert_eq!(decodes_hw(H264, 8), CapLevel::Hw);
    assert_eq!(decodes_hw(Hevc, 8), CapLevel::Hw);
    assert_eq!(decodes_hw(Hevc, 10), CapLevel::Hw);
    if fin_codecs::apple::av1_decode_available() {
        assert_eq!(decodes_hw(Av1, 8), CapLevel::Hw);
    } else {
        skip("AV1 hardware decode (an M3 or later)");
        assert_eq!(names(rows(&r, Av1)[0], Direction::Decode), ["dav1d"]);
    }
    assert!(r.excluded.is_empty(), "{:?}", r.excluded);
    assert!(!r.provisional, "a decoder's fixture timed out");
    let vt = (r.encoders.iter())
        .find(|e| e.backend == "videotoolbox" && e.codec == H264)
        .expect("VideoToolbox's H.264 encoder passed its test clip");
    assert!(vt.hw, "{vt:?}");
    assert!(vt.session_limit.is_some_and(|n| n >= 1), "{vt:?}");
    assert!(vt.intra_only, "{vt:?}");
    assert!(vt.intra_fps.is_some_and(|f| f > 0), "{vt:?}");
    // HEVC is encoded for test fixtures only: never reported.
    assert!(!r.encoders.iter().any(|e| e.codec == Hevc));
    assert_eq!(rows(&r, Hevc)[0].encode, CapLevel::None);
    let h264 = rows(&r, H264)[0];
    assert_eq!(h264.encode, CapLevel::Hw);
    assert!(h264.guidance.is_empty(), "{h264:?}");
    // The answer round-trips (the wire form the server keeps).
    let a = answer(&r);
    let back: fin_media::jobs::MediaCapabilities =
        serde_json::from_value(serde_json::to_value(&a).unwrap()).unwrap();
    assert_eq!(back, a);
}

/// 6C Task 17: Linux's audio rows. Opus through libopus; AAC-LC decode through symphonia and
/// encode through vo-aacenc; HE-AAC not decoded (the codec plugin's); Vorbis, MP3, FLAC, ALAC
/// and PCM decoded by symphonia. Compiled everywhere, run on Linux.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "the Linux rows")]
fn caps_audio_rows_linux() {
    let r = probe::probe(&ProbeResult::software_only());
    let row = |codec: AudioCodec, profile: Option<AudioProfile>| {
        r.audio
            .iter()
            .find(|a| a.codec == codec && a.profile == profile)
            .unwrap_or_else(|| panic!("a {codec:?} {profile:?} row"))
    };
    let served =
        |a: &fin_media::jobs::AudioCodecCaps, d: Direction| -> Vec<(String, VendorClass)> {
            (a.backends.iter())
                .filter(|b| b.direction == d && !b.hw)
                .map(|b| (b.name.clone(), b.class))
                .collect()
        };
    let sw = |name: &str| vec![(name.to_string(), VendorClass::Software)];
    let opus = row(AudioCodec::Opus, None);
    assert_eq!((opus.decode, opus.encode), (CapLevel::Sw, CapLevel::Sw));
    assert_eq!(served(opus, Direction::Decode), sw("libopus"));
    assert_eq!(served(opus, Direction::Encode), sw("libopus"));
    let aac = row(AudioCodec::Aac, None);
    assert_eq!((aac.decode, aac.encode), (CapLevel::Sw, CapLevel::Sw));
    assert_eq!(served(aac, Direction::Decode), sw("symphonia"));
    assert_eq!(served(aac, Direction::Encode), sw("vo-aacenc"));
    assert!(aac.guidance.is_empty(), "{aac:?}");
    let he = row(AudioCodec::Aac, Some(AudioProfile::HeAac));
    assert_eq!((he.decode, he.encode), (CapLevel::None, CapLevel::None));
    assert!(he.backends.is_empty(), "{he:?}");
    assert_eq!(codes_audio(he), [(GuidanceCode::CodecPlugin, None)]);
    assert_eq!(he.guidance[0].direction, Some(Direction::Decode));
    for c in [
        AudioCodec::Vorbis,
        AudioCodec::Mp3,
        AudioCodec::Flac,
        AudioCodec::Alac,
        AudioCodec::Pcm,
    ] {
        let a = row(c, None);
        assert_eq!(
            (a.decode, a.encode),
            (CapLevel::Sw, CapLevel::None),
            "{c:?}"
        );
        assert_eq!(served(a, Direction::Decode), sw("symphonia"), "{c:?}");
    }
}

fn codes_audio(row: &fin_media::jobs::AudioCodecCaps) -> Vec<(GuidanceCode, Option<Batch>)> {
    row.guidance.iter().map(|g| (g.code, g.batch)).collect()
}

/// 6B-2 Task 10: Linux's backends are dav1d, libvpx and SVT-AV1, and its VP9 row decodes in
/// software through libvpx (no fixture: libvpx is built in). Compiled everywhere, run on Linux
/// x86_64 and aarch64 (#376), where `fin-vpx-sys` builds libvpx.
#[test]
#[cfg_attr(
    not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )),
    ignore = "the Linux rows"
)]
fn vp9_decodes_with_libvpx() {
    let b = probe::backends();
    let dec: Vec<_> = b.decoders().iter().map(|d| d.entry().name).collect();
    let enc: Vec<_> = b.encoders().iter().map(|e| e.entry().name).collect();
    assert_eq!(dec, ["dav1d", "libvpx"]);
    assert_eq!(enc, ["svt-av1"]);
    let r = probe::probe(&b);
    let vp9 = rows(&r, Vp9);
    assert_eq!(vp9.len(), 1);
    let row = vp9[0];
    assert_eq!((row.decode, row.encode), (CapLevel::Sw, CapLevel::None));
    assert_eq!(names(row, Direction::Decode), ["libvpx"]);
    let b = &row.backends[0];
    assert_eq!((b.class, b.hw), (VendorClass::Software, false));
    assert!(row.guidance.is_empty(), "{row:?}");
    assert!(
        r.dropped.is_empty(),
        "libvpx needs no fixture: {:?}",
        r.dropped
    );
    // AV1 as before: dav1d decodes, SVT-AV1 encodes.
    for row in rows(&r, Av1) {
        assert_eq!(names(row, Direction::Decode), ["dav1d"]);
    }
}

/// 6B-2 Task 10 (OD1): Finisher has no H.264 or HEVC decoder on Linux, so their rows carry no
/// built-in backend and point decoding to the codec plugin (`codecPlugin`, about decoding).
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "the Linux rows")]
fn h264_hevc_point_to_plugin() {
    let r = probe::probe(&probe::backends());
    let want = guidance::guidance(Gap::H26xPluginLinux);
    assert_eq!(want.code, GuidanceCode::CodecPlugin);
    assert_eq!(want.batch, None);
    assert_eq!(want.direction, Some(Direction::Decode));
    assert!(
        want.fix.contains("H.264") && want.fix.contains("HEVC"),
        "{}",
        want.fix
    );
    assert!(want.fix.contains("codec plugin"), "{}", want.fix);
    for c in [H264, Hevc] {
        for row in rows(&r, c) {
            assert_eq!(row.decode, CapLevel::None, "{row:?}");
            assert!(names(row, Direction::Decode).is_empty(), "{row:?}");
            assert!(row.guidance.contains(&want), "{row:?}");
        }
    }
    // H.264 also keeps its export line (the codec plugin exports H.264 on Linux).
    let h264 = rows(&r, H264)[0];
    assert!(
        h264.guidance
            .contains(&guidance::guidance(Gap::H264ExportPluginLinux)),
        "{h264:?}"
    );
}

/// 6B-2 Task 10: nothing in the report waits on 6B-2 any more; the `6B-2` batch is gone from the
/// answer's vocabulary (the journal's `GuidanceBatch` keeps it for entries already written).
#[test]
fn no_later_batch_6b2_left() {
    for g in GAPS {
        let row = guidance::row(*g);
        let line = serde_json::to_string(&guidance::guidance(*g)).unwrap();
        assert!(!line.contains("6B-2"), "{g:?}: {line}");
        assert!(!row.fix.contains("6B-2"), "{g:?}: {}", row.fix);
    }
    assert!(serde_json::from_value::<Batch>(serde_json::json!("6B-2")).is_err());
    assert!(serde_json::from_value::<Batch>(serde_json::json!("6G")).is_ok());
    let text = serde_json::to_string(&probe::probe(&probe::backends()).codecs).unwrap();
    assert!(!text.contains("6B-2"), "{text}");
}

/// Whether `fin-vpx-sys` built libvpx for this target (#588).
#[cfg(target_os = "linux")]
fn libvpx_built() -> bool {
    fin_vpx_sys::BUILT
}

#[cfg(not(target_os = "linux"))]
fn libvpx_built() -> bool {
    false
}
