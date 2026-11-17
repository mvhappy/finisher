use super::*;

#[test]
fn samples_land_in_their_minute_phase_and_backend() {
    let mut book = RenderBook::default();
    let minute = 7 * WINDOW_MS;
    book.record_at(minute + 5, RenderPhase::Decode, "dav1d", 0);
    book.record_at(minute + 59_999, RenderPhase::Decode, "dav1d", 1_000);
    book.record_at(minute + 60_000, RenderPhase::Decode, "dav1d", 1_000);
    book.record_at(minute, RenderPhase::Composite, "vulkan", 3);
    book.record_at(minute, RenderPhase::Decode, "not a backend", 3);
    let out = book.take();
    assert!(book.is_empty());
    assert_eq!(out.len(), 4);
    let first = out
        .iter()
        .find(|s| s.phase == RenderPhase::Decode && s.backend.as_str() == "dav1d")
        .unwrap();
    assert_eq!(first.histogram.start, minute);
    assert_eq!(first.histogram.window_ms, WINDOW_MS);
    assert_eq!(first.histogram.count, 2);
    assert_eq!(first.histogram.max_micros, 1_000);
    // 0 µs is bucket 0; 1,000 µs is 2⁹ ≤ 1000 < 2¹⁰, bucket 9; trailing buckets are not kept.
    assert_eq!(first.histogram.buckets.len(), 10);
    assert_eq!(
        (first.histogram.buckets[0], first.histogram.buckets[9]),
        (1, 1)
    );
    assert!(out.iter().any(|s| s.backend.as_str() == "other"));
    assert!(out.iter().any(|s| s.histogram.start == minute + WINDOW_MS));
}

#[test]
fn rt_factor_is_media_seconds_over_wall_seconds() {
    let frame = |w, h| LookFrame {
        at: Rational::new(0, 1).unwrap(),
        file: "x".into(),
        width: w,
        height: h,
        plan: String::new(),
        source: fin_media::jobs::LookSource::Original,
        proxy_fallbacks: Vec::new(),
        notices: Vec::new(),
    };
    let frames = [frame(1920, 1080), frame(640, 360)];
    let facts = JobFacts {
        frames: &frames,
        decode: Some((VideoCodec::Av1, "dav1d")),
        hw: false,
        rate: Some(Rational::new(30, 1).unwrap()),
        render_micros: 10_000,
        sources_opened: 0,
        sources_reused: 2,
    };
    let m = job_media(&facts);
    // 2 frames at 30 fps = 1/15 s of media in 10 ms of wall time.
    assert_eq!(m.rt_factor_milli, 6_667);
    assert_eq!((m.codec.as_str(), m.backend.as_str()), ("av1", "dav1d"));
    assert_eq!(
        (m.resolution, m.frames, m.cache_hit),
        (ResolutionBucket::Hd1080, 2, true)
    );
    let none = job_media(&JobFacts {
        decode: None,
        render_micros: 0,
        sources_reused: 0,
        ..facts
    });
    assert_eq!(none.rt_factor_milli, 0);
    assert_eq!(
        (none.codec.as_str(), none.backend.as_str()),
        ("none", "none")
    );
    assert!(!none.cache_hit);
}

#[test]
fn audio_media_counts_samples_over_1024_and_real_time_over_wall_time() {
    // One second of 48 kHz audio decoded in 10 ms: 100x real time.
    let m = audio_media(&AudioFacts {
        codec: "aac",
        backend: "symphonia",
        samples: 48_000,
        rate: 48_000,
        wall_micros: 10_000,
        cache_hit: false,
    });
    assert_eq!((m.codec.as_str(), m.backend.as_str()), ("aac", "symphonia"));
    assert_eq!(
        (m.hw, m.resolution, m.frames, m.rt_factor_milli, m.cache_hit),
        (false, ResolutionBucket::Sd, 46, 100_000, false)
    );
    // A feed read back from the cache decoded nothing; no measurable time reads 0.
    let hit = audio_media(&AudioFacts {
        codec: "pcm",
        backend: "none",
        samples: 16_000,
        rate: 16_000,
        wall_micros: 0,
        cache_hit: true,
    });
    assert_eq!((hit.codec.as_str(), hit.backend.as_str()), ("pcm", "none"));
    assert_eq!(
        (hit.frames, hit.rt_factor_milli, hit.cache_hit),
        (15, 0, true)
    );
    // A codec outside the table reads as `other`.
    let odd = audio_media(&AudioFacts {
        codec: "wavpack",
        backend: "symphonia",
        samples: 1,
        rate: 48_000,
        wall_micros: 1,
        cache_hit: false,
    });
    assert_eq!(odd.codec.as_str(), "other");
}

#[test]
fn audio_phases_land_in_render_stats() {
    let mut book = RenderBook::default();
    for phase in [
        RenderPhase::DecodeAudio,
        RenderPhase::Mix,
        RenderPhase::EncodeAudio,
    ] {
        book.record_at(WINDOW_MS, phase, "symphonia", 5);
    }
    let out = book.take();
    assert_eq!(out.len(), 3);
    assert!(out.iter().any(|s| s.phase == RenderPhase::Mix));
}

#[test]
fn job_encoder_takes_the_sessions_hw_and_scrubs_names() {
    let e = job_encoder(VideoCodec::H264, "videotoolbox", true);
    assert_eq!(
        (e.codec.as_str(), e.backend.as_str(), e.hw),
        ("h264", "videotoolbox", true)
    );
    let e = job_encoder(VideoCodec::Av1, "/home/someone/NVIDIA RTX", false);
    assert_eq!(
        (e.codec.as_str(), e.backend.as_str(), e.hw),
        ("av1", "other", false)
    );
}
