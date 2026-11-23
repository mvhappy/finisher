//! VAD post-processing (plan 8C Task 10): Silero's hysteresis and minimums, the padding, and
//! the chunks cut at the longest pause. Every expected time is worked out by hand from the
//! rule in `src/vad.rs` (32 ms windows).

use fin_speech::vad::{self, Chunk, MAX_CHUNK_MS, Region, VadParams, WINDOW_MS, WINDOW_SAMPLES};

/// Probabilities from `(windows, p)` runs.
fn script(runs: &[(usize, f32)]) -> Vec<f32> {
    runs.iter()
        .flat_map(|&(n, p)| std::iter::repeat_n(p, n))
        .collect()
}

fn region(start_ms: u64, end_ms: u64) -> Region {
    Region { start_ms, end_ms }
}

fn chunk(start_ms: u64, end_ms: u64) -> Chunk {
    Chunk { start_ms, end_ms }
}

fn samples(probs: &[f32]) -> u64 {
    probs.len() as u64 * WINDOW_SAMPLES
}

fn stage(e: &fin_core::CoreError) -> &str {
    e.details["stage"].as_str().unwrap_or("")
}

#[test]
fn vad_hysteresis_and_minimums() {
    let p = VadParams::default();
    assert_eq!(
        (p.threshold, p.neg_threshold),
        (0.5, 0.35),
        "Decision 7's hysteresis"
    );
    assert_eq!(
        (p.min_speech_ms, p.min_silence_ms, p.speech_pad_ms),
        (250, 100, 30),
        "Decision 7's minimums and Silero's pad"
    );
    assert_eq!(WINDOW_MS, 32);

    // One region: speech at windows 10..30 (320..960 ms); the silence from window 30 ends it
    // at window 34 (128 ms ≥ 100 ms after it began), at 960 ms; padded by 30 ms.
    let probs = script(&[(10, 0.1), (20, 0.9), (30, 0.1)]);
    assert_eq!(
        vad::regions(&probs, samples(&probs), &p).unwrap(),
        vec![region(290, 990)]
    );

    let probs = script(&[
        (5, 0.1),
        (10, 0.9), // 160 ms: speech starts
        (2, 0.4),  // between the thresholds: nothing happens
        (4, 0.2),  // 4 windows below 0.35: the last is checked at 96 ms < 100 ms, no end
        (9, 0.9),  // speech again: the pending silence is forgotten
        (5, 0.2),  // 5 windows: ends at 960 ms (checked 128 ms later)
        (5, 0.1),
        (8, 0.6),  // 1280 ms, 8 windows = 256 ms > 250 ms: kept
        (5, 0.1),  // ends at 1536 ms
        (7, 0.45), // never reaches 0.5: no speech
        (7, 0.5),  // exactly 0.5 starts speech at 1920 ms
        (5, 0.35), // exactly 0.35 is not below 0.35: no silence
        (5, 0.1),  // ends at 2304 ms
        (3, 0.1),
        (7, 0.9), // 2560 ms, 7 windows = 224 ms ≤ 250 ms: dropped
        (13, 0.1),
    ]);
    assert_eq!(probs.len(), 100);
    assert_eq!(
        vad::regions(&probs, samples(&probs), &p).unwrap(),
        vec![region(130, 990), region(1250, 1566), region(1890, 2334)],
        "raw (160, 960), (1280, 1536), (1920, 2304), each padded by 30 ms"
    );

    // Speech still open at the end runs to the input's end: 30 windows and 100 samples more
    // (31 windows, the last padded), 15,460 samples = 966.25 ms, so 967 ms.
    let probs = script(&[(20, 0.1), (11, 0.8)]);
    let total = 30 * WINDOW_SAMPLES + 100;
    assert_eq!(vad::windows_for_samples(total), 31);
    assert_eq!(vad::duration_ms(total), 967);
    assert_eq!(
        vad::regions(&probs, total, &p).unwrap(),
        vec![region(610, 967)]
    );

    // A pause shorter than two pads is split at its middle: with no minimum silence a single
    // quiet window (32 ms) ends speech, and each side takes 16 ms of it.
    let quick = VadParams {
        min_silence_ms: 0,
        min_speech_ms: 0,
        ..p
    };
    let probs = script(&[(2, 0.1), (10, 0.9), (1, 0.1), (10, 0.9), (2, 0.1)]);
    assert_eq!(
        vad::regions(&probs, samples(&probs), &quick).unwrap(),
        vec![region(34, 400), region(400, 766)],
        "raw (64, 384) and (416, 736): the 32 ms pause splits 16/16; the outer sides pad 30 ms"
    );

    // Speech from the very first window cannot pad below 0.
    let probs = script(&[(10, 0.9), (10, 0.1)]);
    assert_eq!(
        vad::regions(&probs, samples(&probs), &p).unwrap(),
        vec![region(0, 350)]
    );

    // Silence only, and an empty input.
    let probs = script(&[(40, 0.2)]);
    assert!(
        vad::regions(&probs, samples(&probs), &p)
            .unwrap()
            .is_empty()
    );
    assert!(vad::regions(&[], 0, &p).unwrap().is_empty());

    // Refusals: a count that is not one per window, a probability outside [0, 1].
    let probs = script(&[(10, 0.9)]);
    let e = vad::regions(&probs, samples(&probs) + WINDOW_SAMPLES, &p).unwrap_err();
    assert_eq!((e.code.as_str(), stage(&e)), ("ANALYSIS_FAILED", "vad"));
    for bad in [f32::NAN, -0.1, 1.5, f32::INFINITY] {
        let mut probs = script(&[(10, 0.9)]);
        probs[3] = bad;
        let e = vad::regions(&probs, samples(&probs), &p).unwrap_err();
        assert_eq!(stage(&e), "vad", "probability {bad}");
    }
    let inverted = VadParams {
        neg_threshold: 0.6,
        ..p
    };
    let probs = script(&[(10, 0.9)]);
    assert!(vad::regions(&probs, samples(&probs), &inverted).is_err());
}

/// Every chunk fits, the chunks are in order and disjoint, and each region lies inside the
/// chunks (cut only where a region is longer than a chunk).
fn check_cover(regions: &[Region], chunks: &[Chunk], max: u64) {
    for (k, c) in chunks.iter().enumerate() {
        assert!(c.start_ms < c.end_ms, "chunk {k} {c:?} is empty");
        assert!(
            c.end_ms - c.start_ms <= max,
            "chunk {k} {c:?} exceeds {max}"
        );
        if k > 0 {
            assert!(chunks[k - 1].end_ms <= c.start_ms, "chunk {k} overlaps");
        }
    }
    for r in regions {
        let mut at = r.start_ms;
        for c in chunks
            .iter()
            .filter(|c| c.end_ms > r.start_ms && c.start_ms < r.end_ms)
        {
            assert_eq!(c.start_ms.max(r.start_ms), at, "region {r:?} has a hole");
            at = c.end_ms.min(r.end_ms);
        }
        assert_eq!(at, r.end_ms, "region {r:?} is not covered");
    }
}

#[test]
fn chunks_cut_at_longest_pause_and_never_exceed_30s() {
    assert_eq!(MAX_CHUNK_MS, 30_000);
    let none: [f32; 0] = [];

    // Within 30 s: one chunk from the first start to the last end, exactly 30 s included.
    let rs = [
        region(1_000, 4_000),
        region(9_000, 12_000),
        region(20_000, 31_000),
    ];
    assert_eq!(
        vad::chunks(&rs, &none, MAX_CHUNK_MS).unwrap(),
        vec![chunk(1_000, 31_000)]
    );

    // 50 s: the longest pause (1.5 s at 20.0 s) splits it into 20 s and 28.5 s; the shorter
    // pauses (0.5 s, 0.3 s, 0.2 s) are kept inside.
    let rs = [
        region(0, 8_000),
        region(8_500, 20_000),
        region(21_500, 26_000),
        region(26_300, 41_000),
        region(41_200, 50_000),
    ];
    let got = vad::chunks(&rs, &none, MAX_CHUNK_MS).unwrap();
    assert_eq!(got, vec![chunk(0, 20_000), chunk(21_500, 50_000)]);
    check_cover(&rs, &got, MAX_CHUNK_MS);

    // The longest pause at the very start still cuts first; the rest is cut again at its own
    // longest pause (800 ms at 34.0 s), leaving exactly 30 s.
    let rs = [
        region(0, 1_000),
        region(4_000, 20_000),
        region(20_300, 34_000),
        region(34_800, 44_000),
        region(44_400, 60_000),
    ];
    let got = vad::chunks(&rs, &none, MAX_CHUNK_MS).unwrap();
    assert_eq!(
        got,
        vec![chunk(0, 1_000), chunk(4_000, 34_000), chunk(34_800, 60_000)]
    );
    check_cover(&rs, &got, MAX_CHUNK_MS);

    // Equal pauses: the one nearest the middle wins.
    let rs = [
        region(0, 10_000),
        region(11_000, 20_000),
        region(21_000, 30_000),
        region(31_000, 40_000),
    ];
    assert_eq!(
        vad::chunks(&rs, &none, MAX_CHUNK_MS).unwrap(),
        vec![chunk(0, 20_000), chunk(21_000, 40_000)]
    );

    // A 70 s region with no pause: cut at the quietest window that leaves the first side ≤ 30 s
    // (window 780, 24,960 ms, p 0.6), then in the 45.04 s rest at the quietest window leaving
    // both sides ≤ 30 s (window 1,500, 48,000 ms, p 0.55; windows 1,200 at 38,400 ms and 2,100
    // at 67,200 ms are quieter but outside 40,000..54,960 ms, window 1,000 outside both).
    let mut probs = vec![0.9f32; 70_000 / 32 + 1];
    probs[780] = 0.6;
    probs[1_200] = 0.52;
    probs[1_500] = 0.55;
    probs[2_100] = 0.51;
    probs[1_000] = 0.58;
    let rs = [region(0, 70_000)];
    let got = vad::chunks(&rs, &probs, MAX_CHUNK_MS).unwrap();
    assert_eq!(
        got,
        vec![
            chunk(0, 24_960),
            chunk(24_960, 48_000),
            chunk(48_000, 70_000)
        ]
    );
    check_cover(&rs, &got, MAX_CHUNK_MS);

    // Uniform probabilities: the latest allowed window (window 937, 29,984 ms; the first side
    // is never shorter than half a chunk).
    let probs = vec![0.9f32; 45_000 / 32 + 1];
    let rs = [region(0, 45_000)];
    let got = vad::chunks(&rs, &probs, MAX_CHUNK_MS).unwrap();
    assert_eq!(got, vec![chunk(0, 29_984), chunk(29_984, 45_000)]);
    check_cover(&rs, &got, MAX_CHUNK_MS);

    // Ten minutes of generated regions, every chunk within a smaller maximum.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut rs = Vec::new();
    let mut at = 200u64;
    while at < 600_000 {
        let len = 300 + next() % 40_000;
        let gap = 100 + next() % 3_000;
        rs.push(region(at, at + len));
        at += len + gap;
    }
    let probs: Vec<f32> = (0..at / 32 + 2)
        .map(|_| 0.5 + (next() % 1000) as f32 / 2000.0)
        .collect();
    for max in [MAX_CHUNK_MS, 12_000, 1_000] {
        let got = vad::chunks(&rs, &probs, max).unwrap();
        check_cover(&rs, &got, max);
    }

    // No regions, no chunks; a maximum outside (0, 30 s] is refused.
    assert!(vad::chunks(&[], &none, MAX_CHUNK_MS).unwrap().is_empty());
    for max in [0, MAX_CHUNK_MS + 1] {
        let e = vad::chunks(&[region(0, 10)], &none, max).unwrap_err();
        assert_eq!(stage(&e), "vad");
    }
    // Regions out of order are refused; so is a long region without its probabilities.
    let e = vad::chunks(&[region(100, 200), region(150, 300)], &none, MAX_CHUNK_MS).unwrap_err();
    assert_eq!(stage(&e), "vad");
    let e = vad::chunks(&[region(0, 40_000)], &none, MAX_CHUNK_MS).unwrap_err();
    assert_eq!(stage(&e), "vad");
}

/// A region over two chunks long with equal probabilities is cut into chunks of at least half
/// a chunk each (the last one excepted), not into windows.
#[test]
fn chunks_of_a_long_flat_region_are_at_least_half_a_chunk() {
    for (len, max) in [
        (70_000u64, MAX_CHUNK_MS),
        (61_000, MAX_CHUNK_MS),
        (600_000, MAX_CHUNK_MS),
        (50_000, 12_000),
        (30_001, MAX_CHUNK_MS),
        (45_000, MAX_CHUNK_MS),
        (60_000, MAX_CHUNK_MS),
        (60_001, MAX_CHUNK_MS),
        (90_000, MAX_CHUNK_MS),
        (90_001, MAX_CHUNK_MS),
    ] {
        let probs = vec![0.9f32; (len / WINDOW_MS + 1) as usize];
        let rs = [region(0, len)];
        let got = vad::chunks(&rs, &probs, max).unwrap();
        check_cover(&rs, &got, max);
        // Every piece, the last included: no tail of a few windows.
        for (k, c) in got.iter().enumerate() {
            let d = c.end_ms - c.start_ms;
            assert!(
                (max / 2..=max).contains(&d),
                "len {len}, max {max}: chunk {k} {c:?} is {d} ms"
            );
        }
    }
    // The 70 s case by hand: the latest window at or before 30 s, then the latest that leaves
    // the rest at least half a chunk (54,976 ≤ 70,000 − 15,000).
    let probs = vec![0.9f32; 70_000 / 32 + 1];
    assert_eq!(
        vad::chunks(&[region(0, 70_000)], &probs, MAX_CHUNK_MS).unwrap(),
        vec![
            chunk(0, 29_984),
            chunk(29_984, 54_976),
            chunk(54_976, 70_000)
        ]
    );
}

/// Params whose arithmetic would overflow are refused, not wrapped.
#[test]
fn vad_refuses_params_out_of_range() {
    let probs = script(&[(10, 0.9), (10, 0.1), (10, 0.9)]);
    let base = VadParams::default();
    for p in [
        VadParams {
            min_speech_ms: u64::MAX,
            ..base
        },
        VadParams {
            min_silence_ms: u64::MAX,
            ..base
        },
        VadParams {
            speech_pad_ms: u64::MAX,
            ..base
        },
        VadParams {
            speech_pad_ms: vad::MAX_PARAM_MS + 1,
            ..base
        },
    ] {
        let e = vad::regions(&probs, samples(&probs), &p).unwrap_err();
        assert_eq!(
            (e.code.as_str(), stage(&e)),
            ("ANALYSIS_FAILED", "vad"),
            "{p:?}"
        );
    }
    let edge = VadParams {
        min_speech_ms: vad::MAX_PARAM_MS,
        min_silence_ms: vad::MAX_PARAM_MS,
        speech_pad_ms: vad::MAX_PARAM_MS,
        ..base
    };
    assert!(vad::regions(&probs, samples(&probs), &edge).is_ok());
}
