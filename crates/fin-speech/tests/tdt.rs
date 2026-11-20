//! Parakeet-TDT greedy decoding (plan 8C Task 10) over scripted joints: the token and
//! duration sequence, the prediction state carried only past emitted tokens, the loop guards,
//! the refusals and the words with their frame times.

use fin_core::CoreError;
use fin_speech::ctc::WordTime;
use fin_speech::tdt::{
    self, DURATIONS, FRAME_MS, JointOut, MAX_SYMBOLS, TdtConfig, TdtToken, Vocab,
};

const BLANK: u32 = 4;

/// What the loop asks the joint: `(frame, last token, state)`.
type Query = (usize, u32, u32);

/// Logits with `hot` at 2.0 and the rest at 0.0.
fn one_hot(len: usize, hot: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; len];
    v[hot] = 2.0;
    v
}

/// The joint's answer: `token` (or the blank) with the duration index `d`.
fn answer(token: u32, d: usize, state: u32) -> JointOut<u32> {
    JointOut {
        token_logits: one_hot(BLANK as usize + 1, token as usize),
        duration_logits: one_hot(DURATIONS.len(), d),
        state,
    }
}

fn config() -> TdtConfig<'static> {
    TdtConfig {
        blank: BLANK,
        durations: &DURATIONS,
        max_symbols: MAX_SYMBOLS,
    }
}

fn stage(e: &CoreError) -> &str {
    e.details["stage"].as_str().unwrap_or("")
}

#[test]
fn tdt_greedy_on_scripted_joint() {
    assert_eq!(DURATIONS, [0, 1, 2, 3, 4]);
    assert_eq!((MAX_SYMBOLS, FRAME_MS), (10, 80));
    // (frame, last token, state) the loop must ask, and what the joint answers: (token, duration).
    let script: [(Query, (u32, u32)); 7] = [
        ((0, BLANK, 0), (1, 0)), // emit 1, stay on frame 0
        ((0, 1, 1), (BLANK, 2)), // blank, skip 2 frames
        ((2, 1, 1), (2, 1)),     // emit 2, advance 1
        ((3, 2, 2), (3, 0)),     // emit 3, stay
        ((3, 3, 3), (0, 3)),     // emit 0, advance 3
        ((6, 0, 4), (BLANK, 0)), // blank with duration 0: advances by 1
        ((7, 0, 4), (BLANK, 4)), // blank, advance 4: past the 10 frames
    ];
    let mut calls = 0usize;
    let mut joint = |frame: usize, last: u32, state: &u32| -> Result<JointOut<u32>, CoreError> {
        let (want, (token, d)) = script[calls];
        assert_eq!((frame, last, *state), want, "query {calls}");
        calls += 1;
        // The state after a token counts the tokens emitted (a blank's state is discarded).
        Ok(answer(token, d as usize, state + 1))
    };
    let got = tdt::greedy(10, 0u32, &config(), &mut joint).unwrap();
    assert_eq!(calls, script.len());
    let ids: Vec<(u32, u32, u32)> = got.iter().map(|t| (t.id, t.frame, t.duration)).collect();
    assert_eq!(ids, vec![(1, 0, 0), (2, 2, 1), (3, 3, 0), (0, 3, 3)]);
    // softmax(2, 0, 0, 0, 0)[0] = e² / (e² + 4).
    let e2 = 2.0f64.exp();
    for t in &got {
        assert!((t.prob - e2 / (e2 + 4.0)).abs() < 1e-12, "{t:?}");
    }

    // Ties take the lower index, both for the token and for the duration.
    let mut tie = |_: usize, _: u32, s: &u32| -> Result<JointOut<u32>, CoreError> {
        Ok(JointOut {
            token_logits: vec![1.0, 3.0, 3.0, 0.0, 3.0],
            duration_logits: vec![0.0, 5.0, 5.0, 0.0, 0.0],
            state: *s,
        })
    };
    let got = tdt::greedy(2, 0u32, &config(), &mut tie).unwrap();
    let ids: Vec<(u32, u32, u32)> = got.iter().map(|t| (t.id, t.frame, t.duration)).collect();
    assert_eq!(ids, vec![(1, 0, 1), (1, 1, 1)]);

    // No frames, no queries.
    let mut never = |_: usize, _: u32, _: &u32| -> Result<JointOut<u32>, CoreError> {
        panic!("queried with no frames")
    };
    assert!(
        tdt::greedy(0, 0u32, &config(), &mut never)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn tdt_max_symbols_bounded() {
    // A joint that always emits token 0 with duration 0 would never advance: the loop takes at
    // most `max_symbols` per frame, then moves on.
    let mut calls = Vec::new();
    let mut joint = |frame: usize, _: u32, s: &u32| -> Result<JointOut<u32>, CoreError> {
        calls.push(frame);
        Ok(answer(0, 0, *s))
    };
    let got = tdt::greedy(3, 0u32, &config(), &mut joint).unwrap();
    assert_eq!(got.len(), 3 * MAX_SYMBOLS as usize);
    for (f, frame) in [0u32, 1, 2].into_iter().enumerate() {
        let at: Vec<&TdtToken> = got.iter().filter(|t| t.frame == frame).collect();
        assert_eq!(at.len(), MAX_SYMBOLS as usize, "frame {f}");
    }
    assert_eq!(calls.len(), 3 * MAX_SYMBOLS as usize);

    // A smaller bound is honoured; a zero bound or no durations is refused.
    let small = TdtConfig {
        max_symbols: 2,
        ..config()
    };
    let mut joint = |_: usize, _: u32, s: &u32| Ok(answer(0, 0, *s));
    assert_eq!(tdt::greedy(5, 0u32, &small, &mut joint).unwrap().len(), 10);
    for bad in [
        TdtConfig {
            max_symbols: 0,
            ..config()
        },
        TdtConfig {
            durations: &[],
            ..config()
        },
    ] {
        let e = tdt::greedy(5, 0u32, &bad, &mut joint).unwrap_err();
        assert_eq!(stage(&e), "asr");
    }
}

#[test]
fn tdt_refuses_bad_logits() {
    let cases: [JointOut<u32>; 3] = [
        JointOut {
            token_logits: vec![0.0; 4],
            duration_logits: vec![0.0; 5],
            state: 0,
        },
        JointOut {
            token_logits: vec![0.0; 5],
            duration_logits: vec![0.0; 4],
            state: 0,
        },
        JointOut {
            token_logits: vec![0.0, f32::NAN, 0.0, 0.0, 0.0],
            duration_logits: vec![0.0; 5],
            state: 0,
        },
    ];
    for (i, out) in cases.into_iter().enumerate() {
        let mut once = Some(out);
        let mut joint = |_: usize, _: u32, _: &u32| Ok(once.take().expect("one query"));
        let e = tdt::greedy(1, 0u32, &config(), &mut joint).unwrap_err();
        assert_eq!(
            (e.code.as_str(), stage(&e)),
            ("ANALYSIS_FAILED", "asr"),
            "case {i}"
        );
    }
    // The callback's own error passes through.
    let mut joint = |_: usize, _: u32, _: &u32| -> Result<JointOut<u32>, CoreError> {
        Err(CoreError::new("ANALYSIS_FAILED", "onnx").with_detail("stage", "runtime"))
    };
    let e = tdt::greedy(1, 0u32, &config(), &mut joint).unwrap_err();
    assert_eq!(stage(&e), "runtime");
}

#[test]
fn tdt_words_from_pieces() {
    let vocab = Vocab::new(&["▁the", "▁ca", "t", "s", "<0xC3>", "<0xA9>", "▁caf"]);
    assert_eq!(vocab.blank(), 7);
    let tok = |id: u32, frame: u32, duration: u32, prob: f64| TdtToken {
        id,
        frame,
        duration,
        prob,
    };
    // "▁ca" "t" "s" "▁the" "▁caf" "<0xC3>" "<0xA9>": " cats the café".
    let tokens = [
        tok(1, 0, 0, 0.5),
        tok(2, 0, 1, 0.7),
        tok(3, 3, 0, 0.9),
        tok(0, 3, 3, 0.8),
        tok(6, 8, 1, 1.0),
        tok(4, 9, 0, 0.5),
        tok(5, 9, 2, 0.75),
    ];
    let words = tdt::words(&tokens, &vocab, 1_000).unwrap();
    let got: Vec<(&str, Option<WordTime>)> =
        words.iter().map(|w| (w.text.as_str(), w.time)).collect();
    let t = |start_ms, end_ms| Some(WordTime { start_ms, end_ms });
    assert_eq!(
        got,
        vec![
            // frames 0..4 (its last token at frame 3, duration 0 counts as 1), cut at the next
            // word's start (frame 3).
            ("cats", t(1_000, 1_240)),
            ("the", t(1_240, 1_480)),
            ("café", t(1_640, 1_880)),
        ]
    );
    assert!((words[0].conf - 0.7).abs() < 1e-12, "mean of 0.5, 0.7, 0.9");
    assert!(
        (words[2].conf - 0.75).abs() < 1e-12,
        "mean of 1.0, 0.5, 0.75"
    );
    let e = tdt::words(&[tok(7, 0, 1, 1.0)], &vocab, 0).unwrap_err();
    assert_eq!(stage(&e), "asr", "the blank is not a piece");
}

/// SentencePiece's control pieces carry no text.
#[test]
fn tdt_control_pieces_give_no_bytes() {
    let vocab = Vocab::new(&["<unk>", "<s>", "</s>", "<pad>", "▁hi"]);
    let tok = |id: u32, frame: u32| TdtToken {
        id,
        frame,
        duration: 1,
        prob: 1.0,
    };
    let tokens = [tok(4, 0), tok(0, 1), tok(1, 2), tok(2, 3), tok(3, 4)];
    let words = tdt::words(&tokens, &vocab, 0).unwrap();
    let got: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(got, vec!["hi"]);
}
