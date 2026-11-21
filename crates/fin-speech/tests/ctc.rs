//! CTC Viterbi word spans (plan 8C Task 8): the standard CTC topology over wav2vec2-base-960h's
//! 32 symbols, per-word first and last non-blank frames, and the per-chunk windows with their
//! ± 1 s margins. Every emission matrix here is synthetic (no model, no media).

use fin_speech::ctc::{
    self, BLANK, CHUNK_MARGIN_MS, Chunk, FRAME_MS, FrameSpan, LogProbs, Unaligned, VOCAB,
    VOCAB_LEN, WORD_SEP, Window, WordAlignment, WordTime,
};

/// Samples per millisecond at the aligner's 16 kHz.
const SPMS: u64 = 16;

/// Probability mass on the scripted symbol of each frame; the rest is spread evenly.
const ON: f64 = 0.9;

/// The id of one symbol of the pinned vocabulary.
fn id(symbol: &str) -> u8 {
    VOCAB
        .iter()
        .position(|s| *s == symbol)
        .unwrap_or_else(|| panic!("{symbol} is not in the vocabulary")) as u8
}

/// A script symbol: `-` is blank, `|` the word separator, anything else a letter.
fn script_id(c: char) -> u8 {
    match c {
        '-' => BLANK,
        '|' => WORD_SEP,
        c => id(&c.to_string()),
    }
}

/// Log-probabilities whose arg-max per frame is the scripted symbol (`ON` on it).
fn posteriors(script: &str) -> LogProbs {
    let ids: Vec<u8> = script.chars().map(script_id).collect();
    let off = libm::log((1.0 - ON) / (VOCAB_LEN as f64 - 1.0));
    let mut data = vec![off; ids.len() * VOCAB_LEN];
    for (t, &k) in ids.iter().enumerate() {
        data[t * VOCAB_LEN + usize::from(k)] = libm::log(ON);
    }
    LogProbs::from_log_probs(data, ids.len()).expect("valid log-probabilities")
}

fn span(a: &WordAlignment) -> FrameSpan {
    match a {
        WordAlignment::Aligned(s) => *s,
        WordAlignment::Unaligned(why) => panic!("expected an aligned word, got {why:?}"),
    }
}

/// The path's symbols as a script string (gaps print as `-` or `|`).
fn path_script(a: &ctc::Alignment) -> String {
    a.path
        .iter()
        .map(|s| match s.token {
            BLANK => '-',
            WORD_SEP => '|',
            k => VOCAB[usize::from(k)].chars().next().unwrap(),
        })
        .collect()
}

#[test]
fn vocabulary_is_pinned() {
    assert_eq!(VOCAB.len(), 32);
    assert_eq!(VOCAB[usize::from(BLANK)], "<pad>");
    assert_eq!(VOCAB[usize::from(WORD_SEP)], "|");
    assert_eq!(
        VOCAB.concat(),
        "<pad><s></s><unk>|ETAONIHSRDLUMWCFGYPBVK'XJQZ"
    );
    assert_eq!(ctc::tokens("DON'T"), Some(vec![14, 8, 9, 27, 6]));
    assert_eq!(ctc::tokens(""), None);
    assert_eq!(
        ctc::tokens("A|B"),
        None,
        "the separator is not a word letter"
    );
    assert_eq!(
        ctc::tokens("ok"),
        None,
        "the normalised alphabet is upper case"
    );
}

#[test]
fn viterbi_recovers_synthetic_path() {
    // gap, HELLO (the doubled L split by a blank), separator gap, WORLD, gap.
    let script = "---HHEL-LOO||WORLDD--";
    let lp = posteriors(script);
    let a = ctc::align(&lp, 0..lp.frames(), &["HELLO", "WORLD"]).unwrap();
    assert_eq!(path_script(&a), script);
    assert_eq!(a.frames, 0..script.len());
    assert_eq!(span(&a.words[0]), FrameSpan { first: 3, last: 10 });
    assert_eq!(
        span(&a.words[1]),
        FrameSpan {
            first: 13,
            last: 18
        }
    );
    // Letters carry their word; gaps and in-word blanks carry none.
    assert_eq!(a.path[3].word, Some(0));
    assert_eq!(
        a.path[7].word, None,
        "the blank between the two Ls is no word's frame"
    );
    assert_eq!(a.path[11].word, None);
    assert_eq!(a.path[13].word, Some(1));
    let score = a.score.expect("feasible");
    let want = libm::log(ON) * script.len() as f64;
    assert!((score - want).abs() < 1e-9, "{score} vs {want}");
}

#[test]
fn viterbi_works_on_a_frame_sub_range() {
    let lp = posteriors("WWW--CAT--DDD");
    let a = ctc::align(&lp, 3..10, &["CAT"]).unwrap();
    assert_eq!(a.frames, 3..10);
    assert_eq!(a.path.len(), 7);
    assert_eq!(
        span(&a.words[0]),
        FrameSpan { first: 5, last: 7 },
        "absolute frame indices"
    );
}

#[test]
fn repeats_need_blank() {
    // "ALL" needs 4 frames: A, L, a blank, L.
    let short = posteriors("ALL");
    let a = ctc::align(&short, 0..3, &["ALL"]).unwrap();
    assert_eq!(a.score, None);
    assert_eq!(
        a.words,
        vec![WordAlignment::Unaligned(Unaligned::Infeasible)]
    );
    let exact = posteriors("AL-L");
    let a = ctc::align(&exact, 0..4, &["ALL"]).unwrap();
    assert_eq!(path_script(&a), "AL-L");
    // Across words too: SHE then EAT needs a gap frame between the two Es.
    let tight = posteriors("SHEAT");
    let a = ctc::align(&tight, 0..5, &["SHE", "EAT"]).unwrap();
    assert_eq!(a.score, None);
    let ok = posteriors("SHE|EAT");
    let a = ctc::align(&ok, 0..7, &["SHE", "EAT"]).unwrap();
    assert_eq!(path_script(&a), "SHE|EAT");
    // Different letters need no gap.
    let joined = posteriors("SHEDID");
    let a = ctc::align(&joined, 0..6, &["SHE", "DID"]).unwrap();
    assert_eq!(span(&a.words[0]), FrameSpan { first: 0, last: 2 });
    assert_eq!(span(&a.words[1]), FrameSpan { first: 3, last: 5 });
}

#[test]
fn unalignable_word_is_reported() {
    let lp = posteriors("--THE|CAT--");
    let a = ctc::align(&lp, 0..lp.frames(), &["THE", "42", "", "CAT", "naïve"]).unwrap();
    assert_eq!(span(&a.words[0]), FrameSpan { first: 2, last: 4 });
    assert_eq!(a.words[1], WordAlignment::Unaligned(Unaligned::NoTokens));
    assert_eq!(a.words[2], WordAlignment::Unaligned(Unaligned::NoTokens));
    assert_eq!(span(&a.words[3]), FrameSpan { first: 6, last: 8 });
    assert_eq!(a.words[4], WordAlignment::Unaligned(Unaligned::NoTokens));
    // A chunk too short for its words leaves every word unaligned, none half-placed.
    let a = ctc::align(&lp, 0..4, &["THE", "CAT"]).unwrap();
    assert_eq!(a.score, None);
    assert!(a.path.is_empty());
    assert!(
        a.words
            .iter()
            .all(|w| *w == WordAlignment::Unaligned(Unaligned::Infeasible))
    );
}

#[test]
fn empty_transcript_ok() {
    let lp = posteriors("--|--");
    let a = ctc::align(&lp, 0..5, &[]).unwrap();
    assert!(a.words.is_empty());
    assert_eq!(path_script(&a), "--|--", "every frame is a gap");
    assert!(a.path.iter().all(|s| s.word.is_none()));
    let a = ctc::align(&lp, 2..2, &[]).unwrap();
    assert!(a.path.is_empty());
    assert_eq!(a.score, Some(0.0));
    let a = ctc::align(&lp, 0..5, &["", "7"]).unwrap();
    assert_eq!(a.words.len(), 2);
    assert!(a.score.is_some());
    // No frames at all, with words, is infeasible but not an error.
    let none = LogProbs::from_log_probs(Vec::new(), 0).unwrap();
    let a = ctc::align(&none, 0..0, &["A"]).unwrap();
    assert_eq!(
        a.words,
        vec![WordAlignment::Unaligned(Unaligned::Infeasible)]
    );
}

#[test]
fn frame_to_ms_exact() {
    // wav2vec2's feature encoder: 400-sample receptive field, 320-sample stride.
    assert_eq!(ctc::frames_for_samples(0), 0);
    assert_eq!(ctc::frames_for_samples(399), 0);
    assert_eq!(ctc::frames_for_samples(400), 1);
    assert_eq!(ctc::frames_for_samples(719), 1);
    assert_eq!(ctc::frames_for_samples(720), 2);
    assert_eq!(ctc::frames_for_samples(16_000), 49);
    assert_eq!(ctc::frames_for_samples(480_000), 1_499, "30 s");
    // One chunk at 13.34 s, so its window starts at 12.34 s: frame t starts at 12_340 + 20 t
    // ms, a word ends where its last frame ends.
    let chunks = [Chunk {
        start_ms: 13_340,
        end_ms: 14_000,
    }];
    let w = ctc::windows(&chunks, 20_000 * SPMS).unwrap()[0];
    assert_eq!(w.start_ms, 12_340);
    assert_eq!(w.end_ms, 15_000);
    assert_eq!(w.start_sample(), 12_340 * 16);
    assert_eq!(w.samples(), 2_660 * 16);
    assert_eq!(w.frames(), ctc::frames_for_samples(2_660 * 16));
    for t in [0usize, 1, 7, 100] {
        assert_eq!(w.frame_start_ms(t), 12_340 + FRAME_MS * t as u64);
    }
    let mut script = "-".repeat(w.frames() as usize);
    script.replace_range(50..53, "CAT");
    let lp = posteriors(&script);
    let c = ctc::align_chunk(&w, &lp, &["CAT"]).unwrap();
    assert_eq!(
        span(&c.alignment.words[0]),
        FrameSpan {
            first: 50,
            last: 52
        }
    );
    assert_eq!(
        c.times,
        vec![Some(WordTime {
            start_ms: 13_340,
            end_ms: 13_400
        })]
    );
    // A window clamped at the source start keeps its own origin.
    let w0 = ctc::windows(
        &[Chunk {
            start_ms: 300,
            end_ms: 900,
        }],
        1_000 * SPMS,
    )
    .unwrap()[0];
    assert_eq!((w0.start_ms, w0.end_ms), (0, 1_000));
    assert_eq!(w0.frame_start_ms(3), 60);
    // Emissions of the wrong length are refused: they belong to another window.
    let wrong = posteriors("--");
    let err = ctc::align_chunk(&w, &wrong, &["CAT"]).unwrap_err();
    assert_eq!(err.code, "ANALYSIS_FAILED");
    assert_eq!(err.details, serde_json::json!({"stage": "align"}));
}

/// The source length is given in samples, so the last window feeds exactly the samples that
/// exist: 160,712 samples (10,044.5 ms) give 501 frames, where the rounded-up 10,045 ms
/// (160,720 samples) would claim 502 and refuse the aligner's real answer.
#[test]
fn source_length_is_in_samples() {
    let total = 160_712;
    assert_eq!(ctc::frames_for_samples(total), 501);
    assert_eq!(ctc::frames_for_samples(10_045 * SPMS), 502);
    let w = ctc::windows(
        &[Chunk {
            start_ms: 500,
            end_ms: 10_045,
        }],
        total,
    )
    .unwrap()[0];
    assert_eq!((w.start_sample(), w.end_sample()), (0, total));
    assert_eq!(w.samples(), total);
    assert_eq!(w.frames(), 501);
    assert_eq!(w.end_ms, 10_045, "the last, partial millisecond counts");
    let lp = posteriors(&"-".repeat(501));
    let c = ctc::align_chunk(&w, &lp, &["A"]).unwrap();
    assert_eq!(c.alignment.frames, 0..501);
    // A chunk past the last sample's millisecond is refused.
    let err = ctc::windows(
        &[Chunk {
            start_ms: 500,
            end_ms: 10_046,
        }],
        total,
    )
    .unwrap_err();
    assert_eq!(err.code, "ANALYSIS_FAILED");
    // A window that is not clamped ends on its margin, in whole milliseconds.
    let w = ctc::windows(
        &[Chunk {
            start_ms: 500,
            end_ms: 5_000,
        }],
        total,
    )
    .unwrap()[0];
    assert_eq!((w.end_ms, w.end_sample()), (6_000, 6_000 * SPMS));
    // The owned end is on the result, for end rules applied after alignment (Task 9).
    assert_eq!(c.window.own_end_ms, 10_045);
}

#[test]
fn chunk_margins_do_not_double_count() {
    let chunks = [
        Chunk {
            start_ms: 2_000,
            end_ms: 5_000,
        },
        Chunk {
            start_ms: 5_400,
            end_ms: 9_000,
        },
        Chunk {
            start_ms: 13_000,
            end_ms: 14_000,
        },
    ];
    let ws = ctc::windows(&chunks, 14_500 * SPMS).unwrap();
    assert_eq!(ws.len(), 3);
    // Each window reaches a full margin either side, clamped to the source.
    assert_eq!((ws[0].start_ms, ws[0].end_ms), (1_000, 6_000));
    assert_eq!((ws[1].start_ms, ws[1].end_ms), (4_400, 10_000));
    assert_eq!((ws[2].start_ms, ws[2].end_ms), (12_000, 14_500));
    assert_eq!(CHUNK_MARGIN_MS, 1_000);
    // Ownership stops at the midpoint of the pause between neighbours, so the margins overlap
    // in audio but never in owned time; a pause over two margins long leaves a gap.
    assert_eq!((ws[0].own_start_ms, ws[0].own_end_ms), (1_000, 5_200));
    assert_eq!((ws[1].own_start_ms, ws[1].own_end_ms), (5_200, 10_000));
    assert_eq!((ws[2].own_start_ms, ws[2].own_end_ms), (12_000, 14_500));
    for w in &ws {
        let owned = w.owned_frames(w.frames() as usize);
        assert!(w.frame_start_ms(owned.start) >= w.own_start_ms);
        assert!(w.frame_start_ms(owned.end - 1) < w.own_end_ms);
        assert!(owned.start == 0 || w.frame_start_ms(owned.start - 1) < w.own_start_ms);
    }

    // Chunk 0 says "GO", chunk 1 says "NOW". Chunk 0's right margin hears the start of "NOW"
    // (at 5.4 s) and puts a confident O there: chunk 0's word must not reach into it.
    let w = ws[0];
    let n = w.frames() as usize;
    let frame_at = |ms: u64| ((ms - w.start_ms) / FRAME_MS) as usize;
    let mut script = vec!['-'; n];
    script[frame_at(4_800)] = 'G';
    script[frame_at(4_820)] = 'O';
    script[frame_at(5_400)] = 'N';
    script[frame_at(5_420)..frame_at(5_600)].fill('O');
    let lp0 = posteriors(&script.iter().collect::<String>());
    let c0 = ctc::align_chunk(&w, &lp0, &["GO"]).unwrap();
    let t0 = c0.times[0].expect("GO is aligned");
    assert_eq!(t0.start_ms, 4_800);
    assert!(
        t0.end_ms <= w.own_end_ms,
        "{t0:?} reaches past {}",
        w.own_end_ms
    );
    assert!(c0.alignment.frames.end <= frame_at(5_200));

    let w = ws[1];
    let n = w.frames() as usize;
    let frame_at = |ms: u64| ((ms - w.start_ms) / FRAME_MS) as usize;
    let mut script = vec!['-'; n];
    script[frame_at(4_800)] = 'G';
    script[frame_at(4_820)] = 'O';
    script[frame_at(5_400)] = 'N';
    script[frame_at(5_420)] = 'O';
    script[frame_at(5_440)] = 'W';
    let lp1 = posteriors(&script.iter().collect::<String>());
    let c1 = ctc::align_chunk(&w, &lp1, &["NOW"]).unwrap();
    let t1 = c1.times[0].expect("NOW is aligned");
    assert_eq!(
        t1,
        WordTime {
            start_ms: 5_400,
            end_ms: 5_460
        }
    );
    assert!(t0.end_ms <= t1.start_ms, "no instant belongs to two chunks");
    assert!(c1.alignment.frames.start >= frame_at(5_200));
}

#[test]
fn windows_refuse_bad_chunks() {
    let bad: [(&[Chunk], u64); 4] = [
        (
            &[Chunk {
                start_ms: 5,
                end_ms: 5,
            }],
            1_500,
        ),
        (
            &[Chunk {
                start_ms: 0,
                end_ms: 30_001,
            }],
            40_000,
        ),
        (
            &[
                Chunk {
                    start_ms: 0,
                    end_ms: 900,
                },
                Chunk {
                    start_ms: 800,
                    end_ms: 1_000,
                },
            ],
            1_500,
        ),
        (
            &[Chunk {
                start_ms: 0,
                end_ms: 2_000,
            }],
            1_500,
        ),
    ];
    for (chunks, duration) in bad {
        let err = ctc::windows(chunks, duration * SPMS).unwrap_err();
        assert_eq!(err.code, "ANALYSIS_FAILED", "{chunks:?}");
    }
    assert!(ctc::windows(&[], 0).unwrap().is_empty());
    let w: Window = ctc::windows(
        &[Chunk {
            start_ms: 0,
            end_ms: 30_000,
        }],
        40_000 * SPMS,
    )
    .unwrap()[0];
    assert_eq!(
        w.frames(),
        1_549,
        "a 30 s chunk clamped at the source start: 31 s"
    );
}

#[test]
fn logits_become_log_probabilities() {
    let mut logits = vec![0f32; 2 * VOCAB_LEN];
    logits[5] = 3.0;
    logits[VOCAB_LEN] = 1.0e4; // a huge logit stays finite
    let lp = LogProbs::from_logits(&logits, 2).unwrap();
    assert_eq!(lp.frames(), 2);
    for t in 0..2 {
        let total: f64 = lp.row(t).iter().map(|v| libm::exp(*v)).sum();
        assert!((total - 1.0).abs() < 1e-12, "frame {t} sums to {total}");
    }
    assert!(lp.log_prob(0, 5) > lp.log_prob(0, BLANK));
    assert!((lp.blank_prob(1) - 1.0).abs() < 1e-12);
    assert!(lp.blank_prob(0) > 0.0 && lp.blank_prob(0) < 0.05);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut l = vec![0f32; VOCAB_LEN];
        l[3] = bad;
        assert_eq!(
            LogProbs::from_logits(&l, 1).unwrap_err().code,
            "ANALYSIS_FAILED"
        );
    }
    assert!(LogProbs::from_logits(&[0.0; 31], 1).is_err(), "shape");
    assert!(LogProbs::from_log_probs(vec![f64::NAN; VOCAB_LEN], 1).is_err());
    assert!(
        LogProbs::from_log_probs(vec![0.5; VOCAB_LEN], 1).is_err(),
        "positive log-prob"
    );
    assert!(LogProbs::from_log_probs(vec![f64::NEG_INFINITY; VOCAB_LEN], 1).is_ok());
}

#[test]
fn align_refuses_bad_ranges() {
    let lp = posteriors("----");
    assert!(ctc::align(&lp, 2..9, &["A"]).is_err());
    #[allow(clippy::reversed_empty_ranges)]
    let reversed = 3..1;
    assert!(ctc::align(&lp, reversed, &["A"]).is_err());
    let long = LogProbs::from_log_probs(
        vec![0.0; (ctc::MAX_ALIGN_FRAMES + 1) * VOCAB_LEN],
        ctc::MAX_ALIGN_FRAMES + 1,
    )
    .unwrap();
    let err = ctc::align(&long, 0..long.frames(), &["A"]).unwrap_err();
    assert_eq!(err.code, "ANALYSIS_FAILED");
    assert_eq!(err.details, serde_json::json!({"stage": "align"}));
}

/// Ties resolve the same way every run: the path stays rather than advances, and a gap frame
/// emits the blank when the separator is no likelier.
#[test]
fn ties_are_fixed() {
    let flat = LogProbs::from_log_probs(vec![-(VOCAB_LEN as f64).ln(); 6 * VOCAB_LEN], 6).unwrap();
    let a = ctc::align(&flat, 0..6, &["AB"]).unwrap();
    let b = ctc::align(&flat, 0..6, &["AB"]).unwrap();
    assert_eq!(a, b);
    assert!(a.path.iter().all(|s| s.token != WORD_SEP));
    // A tie at the end prefers the trailing gap, and each earlier tie prefers staying.
    assert_eq!(path_script(&a), "AB----");
    assert_eq!(span(&a.words[0]), FrameSpan { first: 0, last: 1 });
}

/// The cost of one 30 s chunk (the longest window, ~85 words); `--ignored --nocapture` prints it.
#[test]
#[ignore = "timing only"]
fn timing_30s_chunk() {
    let w = ctc::windows(
        &[Chunk {
            start_ms: 1_000,
            end_ms: 31_000,
        }],
        32_000 * SPMS,
    )
    .unwrap()[0];
    let n = w.frames() as usize;
    let words: Vec<String> = (0..85)
        .map(|i| ["THE", "QUICK", "BROWN", "FOX", "JUMPS"][i % 5].to_string())
        .collect();
    let refs: Vec<&str> = words.iter().map(String::as_str).collect();
    let mut logits = vec![0f32; n * VOCAB_LEN];
    let mut x = 0x2545_f491_4f6c_dd1du64;
    for v in &mut logits {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *v = (x >> 40) as f32 / (1u64 << 22) as f32;
    }
    let start = std::time::Instant::now();
    let lp = LogProbs::from_logits(&logits, n).unwrap();
    let softmax = start.elapsed();
    let c = ctc::align_chunk(&w, &lp, &refs).unwrap();
    let total = start.elapsed();
    assert!(c.alignment.score.is_some());
    println!(
        "30 s chunk: {n} frames, {} words: log-softmax {softmax:?}, total {total:?}",
        refs.len()
    );
}
