//! Transcript assembly (plan 8C Task 10): interpolation (with the zero-length slot that two
//! grown neighbours leave), fillers, silences, the words from decoder pieces, the aligner words
//! folded into display words, and a transcript that validates.

use fin_core::CoreError;
use fin_core::analysis::{Transcript, TranscriptModels, WordTiming};
use fin_speech::assemble::{
    self, AsrPiece, AsrWord, ChunkTiming, ChunkWords, MIN_INTERP_MS, Meta, SILENCE_MIN_MS,
};
use fin_speech::boundary::Boundary;
use fin_speech::boundary::features::{Context, MEL_BINS, MelFrames};
use fin_speech::boundary::gbt::{Model, Node};
use fin_speech::boundary::rules::{Correctors, EndRule, Rules, StartRule};
use fin_speech::ctc::{self, BLANK, Chunk, LogProbs, VOCAB, VOCAB_LEN, WORD_SEP, WordTime};
use fin_speech::normalise;
use fin_speech::verbalise::Lang;

fn t(start_ms: u64, end_ms: u64) -> Option<WordTime> {
    Some(WordTime { start_ms, end_ms })
}

fn w(text: &str) -> AsrWord {
    AsrWord {
        text: text.into(),
        conf: 0.9,
        time: None,
    }
}

fn asr(text: &str, time: Option<WordTime>) -> AsrWord {
    AsrWord { time, ..w(text) }
}

fn chunk(start_ms: u64, end_ms: u64) -> Chunk {
    Chunk { start_ms, end_ms }
}

fn aligned(c: Chunk, words: &[(&str, Option<WordTime>)]) -> ChunkWords {
    ChunkWords {
        chunk: c,
        words: words.iter().map(|(x, _)| w(x)).collect(),
        timing: ChunkTiming::Aligned(words.iter().map(|(_, t)| *t).collect()),
    }
}

fn meta(language: &str, duration_ms: u64) -> Meta {
    Meta {
        language: language.into(),
        models: TranscriptModels {
            asr: "nvidia/parakeet-tdt-0.6b-v2".into(),
            aligner: "facebook/wav2vec2-base-960h".into(),
            corrector: "finisher/boundary-start".into(),
        },
        duration_ms,
    }
}

/// `(text, start, end, timing)` of every word.
fn times(tr: &Transcript) -> Vec<(&str, u64, u64, WordTiming)> {
    tr.words
        .iter()
        .map(|w| (w.text.as_str(), w.start_ms, w.end_ms, w.timing))
        .collect()
}

fn stage(e: &CoreError) -> &str {
    e.details["stage"].as_str().unwrap_or("")
}

use WordTiming::{Aligned as A, Asr as S, Interpolated as I};

#[test]
fn assemble_interpolates_unaligned() {
    assert_eq!(MIN_INTERP_MS, 20);
    // A one-word slot takes all of it; a two-word slot gives each 20 ms, then shares the rest
    // by characters (1 : 3), rounded down.
    let c = aligned(
        chunk(0, 5_000),
        &[
            ("hello", t(100, 400)),
            ("&", None),
            ("there", t(700, 1_000)),
            ("x", None),
            ("yyy", None),
            ("end", t(1_300, 1_500)),
        ],
    );
    let tr = assemble::transcript(&meta("en", 5_000), &[c]).unwrap();
    assert_eq!(
        times(&tr),
        vec![
            ("hello", 100, 400, A),
            ("&", 400, 700, I),
            ("there", 700, 1_000, A),
            ("x", 1_000, 1_085, I),
            ("yyy", 1_085, 1_300, I),
            ("end", 1_300, 1_500, A),
        ]
    );

    // The zero-length slot: both neighbours grew to the shared midpoint (Task 9), so `€` (whose
    // words went onto the amount) has no time between them. It borrows 20 ms, 10 from each.
    let c = aligned(
        chunk(0, 1_000),
        &[("costs", t(100, 300)), ("€", None), ("5", t(300, 700))],
    );
    let tr = assemble::transcript(&meta("en", 1_000), &[c]).unwrap();
    assert_eq!(
        times(&tr),
        vec![
            ("costs", 100, 290, A),
            ("€", 290, 310, I),
            ("5", 310, 700, A)
        ]
    );
    assert_eq!(
        tr.words[1].spoken, None,
        "the symbol's empty spoken form is left out"
    );
    assert_eq!(tr.words[2].spoken.as_deref(), Some("five euros"));

    // A neighbour already below 20 ms gives nothing; the other gives it all.
    let c = aligned(
        chunk(0, 1_000),
        &[("a", t(100, 110)), ("€", None), ("5", t(110, 500))],
    );
    let tr = assemble::transcript(&meta("en", 1_000), &[c]).unwrap();
    assert_eq!(
        times(&tr),
        vec![("a", 100, 110, A), ("€", 110, 130, I), ("5", 130, 500, A)]
    );

    // Neither can give: the word is zero-length at the junction, which still validates.
    let c = aligned(
        chunk(0, 1_000),
        &[("a", t(100, 120)), ("€", None), ("5", t(120, 140))],
    );
    let tr = assemble::transcript(&meta("en", 1_000), &[c]).unwrap();
    assert_eq!(
        times(&tr),
        vec![("a", 100, 120, A), ("€", 120, 120, I), ("5", 120, 140, A)]
    );

    // Runs at a chunk's edges reach the chunk's start and end; a chunk with nothing aligned is
    // shared whole.
    let c1 = aligned(
        chunk(1_000, 4_000),
        &[("um", None), ("yes", t(1_500, 1_800)), ("ok", None)],
    );
    let c2 = aligned(chunk(5_000, 6_000), &[("a", None), ("b", None)]);
    let tr = assemble::transcript(&meta("en", 6_000), &[c1, c2]).unwrap();
    assert_eq!(
        times(&tr),
        vec![
            ("um", 1_000, 1_500, I),
            ("yes", 1_500, 1_800, A),
            ("ok", 1_800, 4_000, I),
            ("a", 5_000, 5_500, I),
            ("b", 5_500, 6_000, I),
        ]
    );

    // An aligned word in the margin before its chunk leaves a leading run no room: the free
    // time before it gives half, the word the other half.
    let c = aligned(chunk(1_000, 2_000), &[("uh", None), ("go", t(900, 1_500))]);
    let tr = assemble::transcript(&meta("en", 2_000), &[c]).unwrap();
    assert_eq!(times(&tr), vec![("uh", 890, 910, I), ("go", 910, 1_500, A)]);
}

#[test]
fn assemble_marks_fillers_per_language() {
    let yes = [
        (Lang::En, ["um", "Uh,", "UMM", "hmm."].as_slice()),
        (Lang::Uk, &["е", "Ее…", "мм", "гм"]),
        (Lang::De, &["äh", "Ähm,", "hm"]),
        (Lang::Es, &["eh", "em", "mmm"]),
        (Lang::Fr, &["euh", "Hum", "heu..."]),
        (Lang::Pt, &["hã", "ahn", "hum"]),
    ];
    for (lang, words) in yes {
        assert!(!assemble::fillers(lang).is_empty(), "{lang:?} has a list");
        for x in words {
            assert!(assemble::is_filler(lang, x), "{lang:?} {x:?} is a filler");
        }
    }
    let no = [
        (Lang::En, ["the", "hum", "er", "euh", "ah"].as_slice()),
        (Lang::Uk, &["є", "і", "um"]),
        (Lang::De, &["ja", "um"]),
        (Lang::Es, &["este", "pues"]),
        (Lang::Fr, &["bah", "um"]),
        (Lang::Pt, &["é", "em", "euh"]),
    ];
    for (lang, words) in no {
        for x in words {
            assert!(
                !assemble::is_filler(lang, x),
                "{lang:?} {x:?} is not a filler"
            );
        }
    }
    // Every list is folded and free of punctuation, so a list entry matches itself.
    for (lang, list) in assemble::FILLERS {
        for f in list {
            assert!(assemble::is_filler(lang, f), "{lang:?} {f:?}");
        }
    }

    let c = aligned(
        chunk(0, 2_000),
        &[("Um,", t(0, 100)), ("so", t(200, 300)), ("äh", t(400, 500))],
    );
    let tr = assemble::transcript(&meta("en", 2_000), std::slice::from_ref(&c)).unwrap();
    let flags: Vec<bool> = tr.words.iter().map(|w| w.filler).collect();
    assert_eq!(flags, vec![true, false, false]);
    let tr = assemble::transcript(&meta("de-DE", 2_000), &[c]).unwrap();
    let flags: Vec<bool> = tr.words.iter().map(|w| w.filler).collect();
    assert_eq!(
        flags,
        vec![false, false, true],
        "the language's list, by its primary subtag"
    );
}

#[test]
fn assemble_silences_threshold() {
    assert_eq!(SILENCE_MIN_MS, 250);
    let c1 = aligned(
        chunk(0, 5_000),
        &[
            ("a", t(0, 100)),
            ("b", t(349, 500)), // 249 ms after a: no silence
            ("c", t(750, 900)), // 250 ms: a silence
            ("d", None),        // interpolated: no silence on either side
            ("e", t(3_000, 3_100)),
            ("f", t(4_100, 4_200)), // 1 s: a silence
        ],
    );
    let c2 = ChunkWords {
        chunk: chunk(6_000, 9_000),
        words: vec![asr("g", t(6_000, 6_100)), asr("h", t(7_000, 7_100))],
        timing: ChunkTiming::AlignerFailed,
    };
    let tr = assemble::transcript(&meta("en", 9_000), &[c1, c2]).unwrap();
    let got: Vec<(u64, u64)> = tr.silences.iter().map(|s| (s.start_ms, s.end_ms)).collect();
    assert_eq!(got, vec![(500, 750), (3_100, 4_100)]);
    assert_eq!(tr.words[6].timing, S);
}

#[test]
fn assemble_words_from_pieces() {
    let p = |s: &str, prob: f64, time: Option<WordTime>| AsrPiece {
        bytes: s.as_bytes().to_vec(),
        prob,
        time,
    };
    let long = format!(" {}", "é".repeat(200));
    let pieces = [
        p(" Hel", 0.5, t(0, 80)),
        p("lo\u{7}", 0.7, t(80, 240)),
        p(" \u{202E}x", 1.0, t(240, 320)),
        p(&long, 0.2, t(320, 400)),
        p(" \u{200F}", 0.1, t(400, 480)),
    ];
    let words = assemble::asr_words(&pieces);
    let got: Vec<(&str, Option<WordTime>)> =
        words.iter().map(|w| (w.text.as_str(), w.time)).collect();
    assert_eq!(
        got,
        vec![
            ("Hello", t(0, 240)),
            ("x", t(240, 320)),
            ("é".repeat(128).as_str(), t(320, 400)),
        ],
        "control and bidi characters dropped, 256 bytes at most, an emptied word dropped"
    );
    assert!((words[0].conf - 0.6).abs() < 1e-12);
    assert!((words[1].conf - 1.0).abs() < 1e-12);
    // A word whose pieces are not all timed has no time.
    let words = assemble::asr_words(&[p(" a", 1.0, t(0, 10)), p("b", 1.0, None)]);
    assert_eq!(words[0].time, None);
}

/// Scripted posteriors (as `tests/boundary.rs`): `-` blank, `|` separator, else a letter.
fn posteriors(script: &str) -> LogProbs {
    const ON: f64 = 0.9;
    let off = libm::log((1.0 - ON) / (VOCAB_LEN as f64 - 1.0));
    let mut data = vec![off; script.len() * VOCAB_LEN];
    for (f, c) in script.chars().enumerate() {
        let k = match c {
            '-' => BLANK,
            '|' => WORD_SEP,
            c => VOCAB.iter().position(|s| *s == c.to_string()).unwrap() as u8,
        };
        data[f * VOCAB_LEN + usize::from(k)] = libm::log(ON);
    }
    LogProbs::from_log_probs(data, script.len()).unwrap()
}

#[test]
fn assemble_maps_aligner_words_to_display_words() {
    let display = ["I", "paid", "$20"];
    let aligner = normalise::align_words(Lang::En, &display);
    let texts: Vec<&str> = aligner.iter().map(|a| a.text.as_str()).collect();
    assert_eq!(texts, ["I", "PAID", "TWENTY", "DOLLARS"]);

    // Folding by hand: a display word spans its placed aligner words.
    let raw = [t(100, 200), t(250, 500), t(600, 900), t(950, 1_400)];
    assert_eq!(
        assemble::display_times(&aligner, &raw, 3).unwrap(),
        vec![t(100, 200), t(250, 500), t(600, 1_400)]
    );
    let partial = [t(100, 200), None, None, t(950, 1_400)];
    assert_eq!(
        assemble::display_times(&aligner, &partial, 3).unwrap(),
        vec![t(100, 200), None, t(950, 1_400)]
    );
    assert_eq!(
        stage(&assemble::display_times(&aligner, &raw[..3], 3).unwrap_err()),
        "assemble"
    );
    assert_eq!(
        stage(&assemble::display_times(&aligner, &raw, 2).unwrap_err()),
        "assemble"
    );

    // Through Task 8 and Task 9: a zero-offset start corrector and raw ends keep the raw spans.
    let script = "--I---PAID---TWENTY---DOL-LARS---";
    let lp = posteriors(script);
    let duration = 20 * script.len() as u64 + 5;
    let win = ctc::windows(&[chunk(0, duration)], duration * 16).unwrap()[0];
    let ca = ctc::align_chunk(&win, &lp, &texts).unwrap();
    let rows = vec![-6.0f32; (duration as usize / 10 + 1) * MEL_BINS];
    let mel = MelFrames::new(&rows, 0).unwrap();
    let ctx = Context::new(&lp, &ca, &texts, mel).unwrap();
    let start = Model::new(Boundary::Start, 0.0, vec![vec![Node::leaf(0.0)]]).unwrap();
    let models = Correctors {
        start: &start,
        end: None,
    };
    let rules = Rules {
        start: StartRule::Corrector,
        end: EndRule::RawCtc,
    };
    let got = assemble::chunk_timing(&ctx, &ca, &aligner, 3, rules, &models).unwrap();
    let want = assemble::display_times(&aligner, &ca.times, 3).unwrap();
    assert_eq!(got, ChunkTiming::Aligned(want.clone()));
    assert_eq!(want, vec![t(40, 60), t(120, 200), t(260, 600)]);

    // Letters that cannot fit the frames: the aligner failed for the whole chunk.
    let lp = posteriors("--I--");
    let duration = 20 * 5 + 5;
    let win = ctc::windows(&[chunk(0, duration)], duration * 16).unwrap()[0];
    let ca = ctc::align_chunk(&win, &lp, &texts).unwrap();
    let rows = vec![-6.0f32; (duration as usize / 10 + 1) * MEL_BINS];
    let ctx = Context::new(&lp, &ca, &texts, MelFrames::new(&rows, 0).unwrap()).unwrap();
    let got = assemble::chunk_timing(&ctx, &ca, &aligner, 3, rules, &models).unwrap();
    assert_eq!(got, ChunkTiming::AlignerFailed);
}

#[test]
fn assemble_output_validates() {
    let c1 = aligned(
        chunk(0, 4_000),
        &[
            ("It", t(100, 200)),
            ("costs", t(210, 500)),
            ("$20.", t(520, 1_200)),
            ("Okay", t(1_500, 1_800)),
        ],
    );
    // Parakeet's own times, overlapping and past the chunk: clamped into it, in order.
    let c2 = ChunkWords {
        chunk: chunk(5_000, 9_000),
        words: vec![
            asr("so", t(5_000, 5_200)),
            asr("um", t(5_100, 5_500)),
            asr("yes!", t(5_500, 9_500)),
        ],
        timing: ChunkTiming::AlignerFailed,
    };
    // whisper's words have no times: they share the chunk, 1 : 2 : 1.
    let c3 = ChunkWords {
        chunk: chunk(10_000, 13_000),
        words: vec![w("a"), w("bb"), w("c")],
        timing: ChunkTiming::AlignerFailed,
    };
    let c4 = aligned(chunk(14_000, 15_000), &[]);
    let tr = assemble::transcript(&meta("en", 20_000), &[c1, c2, c3, c4]).unwrap();
    tr.validate(20_000).expect("validates");
    assert_eq!(tr.language, "en");
    assert_eq!(tr.models.corrector, "finisher/boundary-start");
    assert_eq!(
        times(&tr),
        vec![
            ("It", 100, 200, A),
            ("costs", 210, 500, A),
            ("$20.", 520, 1_200, A),
            ("Okay", 1_500, 1_800, A),
            ("so", 5_000, 5_200, S),
            ("um", 5_200, 5_500, S),
            ("yes!", 5_500, 9_000, S),
            ("a", 10_000, 10_755, S),
            ("bb", 10_755, 12_245, S),
            ("c", 12_245, 13_000, S),
        ]
    );
    assert!(
        tr.words[2]
            .spoken
            .as_deref()
            .is_some_and(|s| s.contains("twenty dollars"))
    );
    assert_eq!(tr.words[0].spoken, None);
    assert!(
        tr.words
            .iter()
            .all(|w| w.conf == 0.9 && w.speaker.is_none())
    );
    assert_eq!(
        tr.words.iter().map(|w| w.filler).collect::<Vec<_>>(),
        [
            false, false, false, false, false, true, false, false, false, false
        ]
    );
    let segs: Vec<(u64, u64, [u32; 2])> = tr
        .segments
        .iter()
        .map(|s| (s.start_ms, s.end_ms, s.words))
        .collect();
    assert_eq!(
        segs,
        vec![
            (100, 1_200, [0, 3]),   // ends at "$20."
            (1_500, 1_800, [3, 4]), // the chunk's end
            (5_000, 9_000, [4, 7]), // "yes!" and the chunk's end
            (10_000, 13_000, [7, 10]),
        ]
    );
    let sil: Vec<(u64, u64)> = tr.silences.iter().map(|s| (s.start_ms, s.end_ms)).collect();
    assert_eq!(sil, vec![(1_200, 1_500)]);

    // An empty input is an empty, valid transcript.
    let empty = assemble::transcript(&meta("uk", 0), &[]).unwrap();
    assert!(empty.words.is_empty() && empty.segments.is_empty() && empty.silences.is_empty());

    // Refusals.
    let e = assemble::transcript(&meta("ja", 20_000), &[]).unwrap_err();
    assert_eq!(e.code, "ANALYSIS_LANGUAGE_UNSUPPORTED");
    let a = aligned(chunk(0, 1_000), &[("x", t(0, 10))]);
    let b = aligned(chunk(500, 2_000), &[("y", t(600, 700))]);
    let e = assemble::transcript(&meta("en", 3_000), &[a.clone(), b]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), stage(&e)),
        ("ANALYSIS_FAILED", "assemble"),
        "overlapping chunks"
    );
    let e = assemble::transcript(&meta("en", 900), std::slice::from_ref(&a)).unwrap_err();
    assert_eq!(stage(&e), "assemble", "a chunk past the input");
    let bad = ChunkWords {
        timing: ChunkTiming::Aligned(vec![]),
        ..a
    };
    let e = assemble::transcript(&meta("en", 3_000), &[bad]).unwrap_err();
    assert_eq!(stage(&e), "assemble", "one time per word");
    // Overlapping aligned words cannot come from Task 9; validation names the rule.
    let c = aligned(chunk(0, 1_000), &[("x", t(100, 300)), ("y", t(200, 400))]);
    let e = assemble::transcript(&meta("en", 1_000), &[c]).unwrap_err();
    assert_eq!(
        (stage(&e), e.details["rule"].as_str()),
        ("assemble", Some("wordOrder"))
    );
    // Nor is an overlap hidden by interpolating a word between the two.
    let c = aligned(
        chunk(0, 1_000),
        &[("x", t(100, 300)), ("€", None), ("y", t(200, 400))],
    );
    let e = assemble::transcript(&meta("en", 1_000), &[c]).unwrap_err();
    assert_eq!(e.details["at"].as_str(), Some("/words/2"));
    let c = aligned(chunk(0, 1_000), &[("x", t(100, 300)), ("y", t(200, 400))]);
    let e = assemble::transcript(&meta("en", 1_000), &[c]).unwrap_err();
    assert_eq!(
        (stage(&e), e.details["rule"].as_str()),
        ("assemble", Some("wordOrder"))
    );
}

/// The words drop exactly the characters `Transcript::validate` refuses (fin-core's one list).
#[test]
fn asr_words_drop_what_the_transcript_refuses() {
    for c in (0..=0x10FFFFu32).filter_map(char::from_u32) {
        if c.is_ascii_whitespace() || c == '\u{0B}' {
            continue;
        }
        let text = format!("a{c}b");
        let got = assemble::asr_words(&[AsrPiece {
            bytes: text.clone().into_bytes(),
            prob: 1.0,
            time: None,
        }]);
        let want = if fin_core::analysis::forbidden_char(c) {
            "ab".to_string()
        } else {
            text
        };
        assert_eq!(got.len(), 1, "U+{:04X}", c as u32);
        assert_eq!(got[0].text, want, "U+{:04X}", c as u32);
    }
}
