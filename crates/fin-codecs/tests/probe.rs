//! The capability probe (plan 6B-1 Task 8): every row reported, the closed guidance table,
//! encoders that fail their test clip left out, session limits counted, and (macOS) the report
//! of this machine. Platform rows skip with a notice where the machine lacks the feature;
//! `FIN_REQUIRE_PLATFORM_CODECS=1` fails them instead.

use std::sync::Arc;

use fin_codecs::probe::{self, AUDIO_ROWS, GAPS, Gap, MAX_SESSIONS, ROWS, guidance};
use fin_codecs::testing::fake::{EncodeBehaviour, FakeEncoderBackend};
use fin_codecs::{DecoderBackend, EncoderBackend, ProbeResult};
use fin_media::AudioCodec;
use fin_media::VideoCodec::{self, Av1, H264, Hevc, ProRes, Vp9};
use fin_media::jobs::{Batch, CapLevel, CodecCaps, Direction, ExclusionReason, GuidanceCode};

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

#[test]
fn report_lists_every_codec_row() {
    let r = probe::probe(&ProbeResult::software_only());
    let got: Vec<_> = (r.codecs.iter())
        .map(|c| (c.codec, c.profile.unwrap(), c.bit_depth.unwrap()))
        .collect();
    let want: Vec<_> = ROWS.iter().map(|(c, p, d, _)| (*c, *p, *d)).collect();
    assert_eq!(got, want);
    assert_eq!(
        r.audio.iter().map(|a| a.codec).collect::<Vec<_>>(),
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
    for row in rows(&r, Av1) {
        assert_eq!((row.decode, row.encode), (CapLevel::Sw, CapLevel::Sw));
        assert_eq!(names(row, Direction::Decode), ["dav1d"]);
        assert_eq!(names(row, Direction::Encode), ["svt-av1"]);
        assert!(row.guidance.is_empty(), "{row:?}");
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
    let later = (GuidanceCode::LaterBatch, Some(Batch::B6b2));
    for c in [H264, Hevc, Vp9] {
        let has = codes(rows(&r, c)[0]).contains(&later);
        assert_eq!(has, cfg!(target_os = "linux"), "{c:?}");
    }
    if cfg!(target_os = "linux") {
        assert!(
            codes(rows(&r, H264)[0]).contains(&plugin),
            "H.264 export on Linux"
        );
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
    // AAC: Linux's own (6C Decision 9, sp6 §26.7 residual 19); elsewhere the OS codec, 6C.
    let aac = &r.audio[0];
    assert_eq!(aac.codec, AudioCodec::Aac);
    if cfg!(target_os = "linux") {
        assert_eq!((aac.decode, aac.encode), (CapLevel::Sw, CapLevel::Sw));
        assert!(aac.guidance.is_empty(), "{aac:?}");
    } else {
        assert_eq!((aac.decode, aac.encode), (CapLevel::None, CapLevel::None));
        let g: Vec<_> = aac.guidance.iter().map(|g| (g.code, g.batch)).collect();
        assert_eq!(g, [(GuidanceCode::LaterBatch, Some(Batch::B6c))]);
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
    assert_eq!(GAPS.len(), Gap::OsAacLater as usize + 1);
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
    let twice = guidance::lines(&[Gap::LinuxDecodeLater, Gap::LinuxDecodeLater]);
    assert_eq!(twice.len(), 1);
}

fn probe_of(encoders: Vec<Arc<dyn EncoderBackend>>) -> probe::Report {
    probe::probe(&ProbeResult::new(
        Vec::<Arc<dyn DecoderBackend>>::new(),
        encoders,
    ))
}

#[test]
fn failed_encoder_left_out() {
    let good = FakeEncoderBackend::new("videotoolbox", true, &[H264]).arc();
    let fails = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
        .behaving(EncodeBehaviour::FailOpen)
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
            ("mf-hw", H264, ExclusionReason::OpenFailed, "ENCODE_FAILED"),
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
    // The fake's clip has one keyframe: no intra-only claim, no speed.
    let e = &r.encoders[0];
    assert_eq!((e.hw, e.intra_only, e.intra_fps), (true, false, None));
    assert!(good.opened.load(std::sync::atomic::Ordering::SeqCst) >= 2);

    // Alone, the failing ones leave the row without an encoder.
    let fails = (FakeEncoderBackend::new("mf-hw", true, &[H264]))
        .behaving(EncodeBehaviour::FailOpen)
        .arc();
    let r = probe_of(vec![fails]);
    assert!(r.encoders.is_empty());
    assert_eq!(rows(&r, H264)[0].encode, CapLevel::None);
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
    // takes one session at a time: the clip's session is closed before the intra-only one opens.
    for (limit, sessions) in [(None, MAX_SESSIONS), (Some(1), 1)] {
        let mut fake = FakeEncoderBackend::new("mf-hw", true, &[H264]).honouring_intra();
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

/// The report of this machine, as the worker answers it (no GPU here).
#[cfg(target_os = "macos")]
fn answer(r: &probe::Report) -> fin_media::jobs::MediaCapabilities {
    fin_media::jobs::MediaCapabilities {
        codecs: r.codecs.clone(),
        audio: r.audio.clone(),
        encoders: r.encoders.clone(),
        excluded: r.excluded.clone(),
        gpu: None,
        worker: fin_media::jobs::WorkerInfo {
            version: "test".into(),
            render_version: fin_media::RENDER_VERSION,
            sandbox: fin_media::jobs::WorkerSandbox::None,
            shader_digest: None,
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
    let r = probe::capabilities();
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
