//! Boundary features, the tree evaluator and the end rules (plan 8C Task 9, Decisions 24–25).
//! Every model here is built by the test itself (the plan's `gbt-tiny.bin` is the bytes of
//! [`tiny`], made in memory, never a committed file); every emission matrix and mel frame is
//! synthetic.

use fin_speech::boundary::Boundary;
use fin_speech::boundary::features::{
    self, Context, FEATURE_COUNT, FEATURE_NAMES, FEATURE_SET_HASH, FEATURE_SET_TAG, Features,
    MEL_BINS, MelFrames,
};
use fin_speech::boundary::gbt::{LEAF, MAX_TREES, Model, Node, ParseError};
use fin_speech::boundary::rules::{
    self, Correctors, EndRule, Limits, MAX_CORRECTION_MS, MIN_WORD_MS, Rules, StartRule,
    WordFeatures,
};
use fin_speech::ctc::{self, BLANK, Chunk, LogProbs, VOCAB, VOCAB_LEN, WORD_SEP, WordTime};

// ---------------------------------------------------------------- model files

/// A raw `FINGBT1` encoder, independent of `Model::to_bytes`, so bad files can be written.
struct File {
    hash: u64,
    count: u16,
    target: u8,
    reserved: u8,
    base: f32,
    trees: Vec<Vec<Node>>,
}

impl File {
    fn new(trees: Vec<Vec<Node>>) -> File {
        File {
            hash: FEATURE_SET_HASH,
            count: FEATURE_COUNT as u16,
            target: 1,
            reserved: 0,
            base: 1.5,
            trees,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = b"FINGBT1\0".to_vec();
        out.extend_from_slice(&self.hash.to_le_bytes());
        out.extend_from_slice(&self.count.to_le_bytes());
        out.push(self.target);
        out.push(self.reserved);
        out.extend_from_slice(&self.base.to_le_bytes());
        out.extend_from_slice(&(self.trees.len() as u32).to_le_bytes());
        for t in &self.trees {
            out.extend_from_slice(&(t.len() as u32).to_le_bytes());
            for n in t {
                out.extend_from_slice(&n.feature.to_le_bytes());
                out.extend_from_slice(&n.threshold.to_le_bytes());
                out.extend_from_slice(&n.left.to_le_bytes());
                out.extend_from_slice(&n.right.to_le_bytes());
                out.extend_from_slice(&n.leaf.to_le_bytes());
            }
        }
        out
    }
}

/// The tiny test model (`gbt-tiny.bin`): an end model, base 1.5 ms, a split on feature 0 at
/// 0.5 (left −4, right +6), then a split on feature 5 at −2 into a further split on feature 0
/// at 10, then a constant tree of +0.25.
fn tiny_trees() -> Vec<Vec<Node>> {
    vec![
        vec![Node::split(0, 0.5, 1, 2), Node::leaf(-4.0), Node::leaf(6.0)],
        vec![
            Node::split(5, -2.0, 1, 2),
            Node::leaf(-1.0),
            Node::split(0, 10.0, 3, 4),
            Node::leaf(2.0),
            Node::leaf(3.0),
        ],
        vec![Node::leaf(0.25)],
    ]
}

fn tiny() -> Vec<u8> {
    File::new(tiny_trees()).bytes()
}

fn refused(bytes: &[u8]) -> ParseError {
    Model::parse(bytes).expect_err("the file should be refused")
}

fn with_tree(tree: Vec<Node>) -> ParseError {
    let mut trees = tiny_trees();
    trees.push(tree);
    refused(&File::new(trees).bytes())
}

#[test]
fn gbt_parse_refuses_bad_files() {
    let good = tiny();
    let model = Model::parse(&good).expect("the tiny model parses");
    assert_eq!(model.target(), Boundary::End);
    assert_eq!(model.trees(), 3);
    assert_eq!(model.to_bytes(), good, "to_bytes is parse's inverse");
    assert_eq!(
        Model::new(Boundary::End, 1.5, tiny_trees()).expect("new"),
        model
    );

    let mut b = good.clone();
    b[0] ^= 1;
    assert_eq!(refused(&b), ParseError::Magic);
    assert_eq!(refused(&good[..good.len() - 1]), ParseError::Truncated);
    assert_eq!(refused(&good[..20]), ParseError::Truncated);
    assert_eq!(refused(&[]), ParseError::Truncated);
    let mut b = good.clone();
    b.push(0);
    assert_eq!(refused(&b), ParseError::Trailing);

    let file = |f: &dyn Fn(&mut File)| {
        let mut x = File::new(tiny_trees());
        f(&mut x);
        refused(&x.bytes())
    };
    assert_eq!(file(&|x| x.hash ^= 1), ParseError::FeatureHash);
    assert_eq!(
        file(&|x| x.count = FEATURE_COUNT as u16 - 1),
        ParseError::FeatureCount
    );
    assert_eq!(file(&|x| x.target = 2), ParseError::Target);
    assert_eq!(file(&|x| x.reserved = 1), ParseError::Target);
    assert_eq!(file(&|x| x.trees.clear()), ParseError::TreeCount);
    assert_eq!(file(&|x| x.base = f32::INFINITY), ParseError::NotFinite);
    let mut b = File::new(tiny_trees()).bytes();
    b[24..28].copy_from_slice(&(MAX_TREES + 1).to_le_bytes());
    assert_eq!(refused(&b), ParseError::TreeCount);

    assert_eq!(with_tree(vec![]), ParseError::NodeCount);
    let leaf = Node::leaf(1.0);
    assert_eq!(
        with_tree(vec![
            Node::split(FEATURE_COUNT as u16, 0.0, 1, 2),
            leaf,
            leaf
        ]),
        ParseError::Feature
    );
    assert_eq!(
        with_tree(vec![Node::split(0, f32::NAN, 1, 2), leaf, leaf]),
        ParseError::NotFinite
    );
    assert_eq!(
        with_tree(vec![Node::leaf(f32::NEG_INFINITY)]),
        ParseError::NotFinite
    );
    // −0.0 compares and sums like +0.0, so it would be a second file for one model.
    assert_eq!(
        with_tree(vec![Node::split(0, -0.0, 1, 2), leaf, leaf]),
        ParseError::NegativeZero
    );
    assert_eq!(with_tree(vec![Node::leaf(-0.0)]), ParseError::NegativeZero);
    assert_eq!(file(&|x| x.base = -0.0), ParseError::NegativeZero);
    assert_eq!(
        Model::new(
            Boundary::End,
            0.0,
            vec![vec![Node::split(3, -0.0, 1, 2), leaf, leaf]]
        ),
        Err(ParseError::NegativeZero)
    );
    assert_eq!(ParseError::NegativeZero.as_str(), "negativeZero");
    let odd_leaf = Node {
        feature: LEAF,
        threshold: 0.0,
        left: 1,
        right: 0,
        leaf: 1.0,
    };
    assert_eq!(with_tree(vec![odd_leaf, leaf]), ParseError::NotCanonical);
    let odd_split = Node {
        leaf: 2.0,
        ..Node::split(0, 0.0, 1, 2)
    };
    assert_eq!(
        with_tree(vec![odd_split, leaf, leaf]),
        ParseError::NotCanonical
    );
    assert_eq!(
        with_tree(vec![Node::split(0, 0.0, 1, 9), leaf, leaf]),
        ParseError::ChildRange
    );
    // Node 1 points back at the root: 0 → 1 → 0 would never end.
    assert_eq!(
        with_tree(vec![
            Node::split(0, 0.0, 1, 2),
            Node::split(1, 0.0, 0, 3),
            leaf,
            leaf
        ]),
        ParseError::Cycle
    );
    assert_eq!(
        with_tree(vec![Node::split(0, 0.0, 0, 1), leaf]),
        ParseError::Cycle
    );
    // Two splits share node 3; and node 3 that no split points at.
    assert_eq!(
        with_tree(vec![
            Node::split(0, 0.0, 1, 2),
            Node::split(1, 0.0, 3, 4),
            Node::split(2, 0.0, 3, 5),
            leaf,
            leaf,
            leaf
        ]),
        ParseError::Shared
    );
    assert_eq!(
        with_tree(vec![Node::split(0, 0.0, 1, 2), leaf, leaf, leaf]),
        ParseError::Shared
    );
    assert_eq!(
        Model::new(Boundary::Start, 0.0, vec![vec![leaf, leaf]]),
        Err(ParseError::Shared)
    );

    // A start model where an end model is wanted is refused by name, as ANALYSIS_FAILED.
    let err = Model::parse_for(&good, Boundary::Start, "boundary-start-v1.bin")
        .expect_err("wrong target");
    assert_eq!(err.code, "ANALYSIS_FAILED");
    assert!(
        err.message.contains("boundary-start-v1.bin") && err.message.contains("target"),
        "{}",
        err.message
    );
    assert_eq!(
        err.details,
        serde_json::json!({
            "stage": "boundary",
            "model": "boundary-start-v1.bin",
            "reason": "target"
        })
    );
    let err = Model::parse_for(&good[..20], Boundary::End, "gbt-tiny.bin").expect_err("short");
    assert_eq!(err.details["reason"], "truncated");
    Model::parse_for(&good, Boundary::End, "gbt-tiny.bin").expect("right target");
}

fn vector(pairs: &[(usize, f32)]) -> Features {
    let mut v = [0f32; FEATURE_COUNT];
    for &(i, x) in pairs {
        v[i] = x;
    }
    Features(v)
}

#[test]
fn gbt_predict_hand_tree() {
    let m = Model::parse(&tiny()).expect("parses");
    // base 1.5 + tree 0 + tree 1 + 0.25.
    let cases: [(&[(usize, f32)], f64); 6] = [
        (&[(0, 0.0), (5, -3.0)], 1.5 - 4.0 - 1.0 + 0.25),
        (&[(0, 1.0), (5, -3.0)], 1.5 + 6.0 - 1.0 + 0.25),
        (&[(0, 1.0), (5, 0.0)], 1.5 + 6.0 + 2.0 + 0.25),
        (&[(0, 20.0), (5, 0.0)], 1.5 + 6.0 + 3.0 + 0.25),
        // Equal to the threshold goes right (`x < threshold` is the left branch).
        (&[(0, 0.5), (5, -2.0)], 1.5 + 6.0 + 2.0 + 0.25),
        (&[(0, 10.0), (5, -2.0)], 1.5 + 6.0 + 3.0 + 0.25),
    ];
    for (pairs, want) in cases {
        assert_eq!(m.predict(&vector(pairs)), want, "{pairs:?}");
    }
    // The just-below value of a threshold goes left.
    let below = f32::from_bits(0.5f32.to_bits() - 1);
    assert_eq!(
        m.predict(&vector(&[(0, below), (5, -3.0)])),
        1.5 - 4.0 - 1.0 + 0.25
    );
}

#[test]
fn gbt_sum_order_fixed() {
    // Leaves whose f64 sum depends on the order: 1e8, then many small ones, then −1e8.
    let leaves: Vec<f32> = (0..64)
        .map(|i| match i {
            0 => 1.0e8,
            63 => -1.0e8,
            i => 0.1 + i as f32 * 1.0e-3,
        })
        .collect();
    let trees: Vec<Vec<Node>> = leaves
        .iter()
        .map(|&l| vec![Node::split(3, 0.0, 1, 2), Node::leaf(-l), Node::leaf(l)])
        .collect();
    let m = Model::new(Boundary::Start, 0.125, trees).expect("model");
    let f = vector(&[(3, 1.0)]);
    let mut want = 0.125f64;
    for &l in &leaves {
        want += f64::from(l);
    }
    let first = m.predict(&f);
    assert_eq!(first.to_bits(), want.to_bits(), "storage-order f64 sum");
    let again = Model::parse(&m.to_bytes()).expect("round trip");
    for _ in 0..100 {
        assert_eq!(m.predict(&f).to_bits(), first.to_bits());
        assert_eq!(again.predict(&f).to_bits(), first.to_bits());
    }
}

// ---------------------------------------------------------------- the feature set

#[test]
fn feature_set_hash_pinned() {
    assert_eq!(
        FEATURE_SET_HASH, 0x7a3d_2dc2_3d6b_611a,
        "a feature change needs a new FEATURE_SET_TAG"
    );
    assert_eq!(FEATURE_SET_TAG, "fin-speech boundary features v1");
    // Recomputed here: FNV-1a 64 over the tag, then "\n" + name per feature.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    eat(FEATURE_SET_TAG.as_bytes());
    for n in FEATURE_NAMES {
        eat(b"\n");
        eat(n.as_bytes());
    }
    assert_eq!(h, FEATURE_SET_HASH);
    let mut sorted = FEATURE_NAMES.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), FEATURE_COUNT, "feature names are unique");
    assert_eq!(FEATURE_NAMES[0], "ctc_blank_m4");
    assert_eq!(FEATURE_NAMES[FEATURE_COUNT - 1], "word_span_ms");
}

/// Probability mass on the scripted symbol of each frame; the rest is spread evenly.
const ON: f64 = 0.9;

fn id(symbol: &str) -> u8 {
    VOCAB
        .iter()
        .position(|s| *s == symbol)
        .expect("in the vocabulary") as u8
}

/// Scripted posteriors: `-` blank, `|` separator, else a letter.
fn posteriors(script: &str) -> LogProbs {
    let off = libm::log((1.0 - ON) / (VOCAB_LEN as f64 - 1.0));
    let ids: Vec<u8> = script
        .chars()
        .map(|c| match c {
            '-' => BLANK,
            '|' => WORD_SEP,
            c => id(&c.to_string()),
        })
        .collect();
    let mut data = vec![off; ids.len() * VOCAB_LEN];
    for (t, &k) in ids.iter().enumerate() {
        data[t * VOCAB_LEN + usize::from(k)] = libm::log(ON);
    }
    LogProbs::from_log_probs(data, ids.len()).expect("valid")
}

/// 20 frames: HI at frames 3–4 (60–100 ms), YOU at 13–15 (260–320 ms); one chunk over the
/// whole 405 ms source, so its window has exactly 20 frames.
const SCRIPT: &str = "---HI----|---YOU----";
const WORDS: [&str; 3] = ["HI", "42", "YOU"];

/// 41 mel rows: every bin −6, but band b4 (bins 100–127) at −2 for rows at 250–320 ms and −8
/// elsewhere.
fn mel_rows() -> Vec<f32> {
    let mut v = vec![-6.0f32; 41 * MEL_BINS];
    for r in 0..41 {
        let loud = (25..33).contains(&r);
        for b in 100..MEL_BINS {
            v[r * MEL_BINS + b] = if loud { -2.0 } else { -8.0 };
        }
    }
    v
}

fn feature(f: &Features, name: &str) -> f32 {
    f.get(name).unwrap_or_else(|| panic!("no feature {name}"))
}

#[test]
fn features_of_a_scripted_word() {
    let lp = posteriors(SCRIPT);
    let duration = 20 * SCRIPT.len() as u64 + 5;
    let w = ctc::windows(
        &[Chunk {
            start_ms: 0,
            end_ms: duration,
        }],
        duration * 16,
    )
    .expect("windows")[0];
    let chunk = ctc::align_chunk(&w, &lp, &WORDS).expect("aligns");
    assert_eq!(
        chunk.times[0],
        Some(WordTime {
            start_ms: 60,
            end_ms: 100
        })
    );
    assert_eq!(
        chunk.times[2],
        Some(WordTime {
            start_ms: 260,
            end_ms: 320
        })
    );
    let rows = mel_rows();
    let mel = MelFrames::new(&rows, 0).expect("mel");
    let ctx = Context::new(&lp, &chunk, &WORDS, mel).expect("context");

    let on = ON as f32;
    let off = ((1.0 - ON) / 31.0) as f32;
    let hi_end = features::extract(&ctx, 0, Boundary::End)
        .expect("ok")
        .expect("aligned");
    for (name, want) in [
        ("ctc_blank_m4", on),
        ("ctc_blank_m2", off),
        ("ctc_blank_m1", off),
        ("ctc_blank_p0", on),
        ("ctc_sep_m1", off),
        ("ctc_sep_p0", off),
        ("ctc_edge_letter_prob", on),
        ("ctc_edge_run_frames", 1.0),
        ("pause_before_ms", 60.0),
        ("pause_after_ms", 160.0),
        ("letter_edge_id", f32::from(id("I"))),
        ("letter_edge_class", 1.0),
        ("letter_inner_class", 6.0),
        ("letter_neighbour_class", 2.0),
        ("word_letters", 2.0),
        ("word_span_ms", 40.0),
    ] {
        let got = feature(&hi_end, name);
        assert!((got - want).abs() < 1e-6, "HI end {name}: {got} != {want}");
    }

    let you_start = features::extract(&ctx, 2, Boundary::Start)
        .expect("ok")
        .expect("aligned");
    for (name, want) in [
        ("ctc_blank_m1", on),
        ("ctc_blank_p0", off),
        ("ctc_edge_letter_prob", on),
        ("pause_before_ms", 160.0),
        ("pause_after_ms", 85.0),
        ("letter_edge_id", f32::from(id("Y"))),
        ("letter_edge_class", 2.0),
        ("letter_inner_class", 1.0),
        ("letter_neighbour_class", 1.0),
        ("word_letters", 3.0),
        ("word_span_ms", 60.0),
        // b4 rises at the row of 250 ms by 6.
        ("edge_b4_ms", -10.0),
        ("edge_b4_size", 6.0),
        ("mel_b4_pre1", -5.0),
        ("mel_b4_post1", -2.0),
        ("mel_b0_post2", -6.0),
    ] {
        let got = feature(&you_start, name);
        assert!(
            (got - want).abs() < 1e-6,
            "YOU start {name}: {got} != {want}"
        );
    }

    let you_end = features::extract(&ctx, 2, Boundary::End)
        .expect("ok")
        .expect("aligned");
    for (name, want) in [
        ("edge_b4_ms", 10.0),
        ("edge_b4_size", -6.0),
        // b0, and so the all-bin mean, are flat until the rows run out at 410 ms (the floor,
        // −10), a steeper fall than b4's for the mean: (−10) − (100 · −6 + 28 · −8) / 128.
        ("edge_all_ms", 90.0),
        ("edge_all_size", -3.5625),
        ("edge_b0_ms", 90.0),
        ("edge_b0_size", -4.0),
        ("mel_b4_pre2", -2.0),
        ("mel_b4_pre1", -2.0),
        ("mel_b4_post1", -5.0),
        ("mel_b4_post2", -8.0),
        ("ctc_blank_m1", off),
        ("ctc_edge_letter_prob", on),
    ] {
        let got = feature(&you_end, name);
        assert!((got - want).abs() < 1e-6, "YOU end {name}: {got} != {want}");
    }
    assert!(you_end.0.iter().all(|v| v.is_finite()));

    // The word without letters has no boundary.
    assert_eq!(
        features::extract(&ctx, 1, Boundary::Start).expect("ok"),
        None
    );
}

#[test]
fn features_refuse_mismatched_inputs() {
    let lp = posteriors(SCRIPT);
    let duration = 20 * SCRIPT.len() as u64 + 5;
    let w = ctc::windows(
        &[Chunk {
            start_ms: 0,
            end_ms: duration,
        }],
        duration * 16,
    )
    .expect("windows")[0];
    let chunk = ctc::align_chunk(&w, &lp, &WORDS).expect("aligns");
    let rows = mel_rows();
    let mel = MelFrames::new(&rows, 0).expect("mel");
    assert!(
        MelFrames::new(&rows[..rows.len() - 1], 0).is_err(),
        "a partial row"
    );
    let mut nan = rows.clone();
    nan[7] = f32::NAN;
    assert!(MelFrames::new(&nan, 0).is_err(), "a NaN");
    assert!(
        Context::new(&lp, &chunk, &WORDS[..2], mel).is_err(),
        "a word count mismatch"
    );
    let short = posteriors(&SCRIPT[1..]);
    assert!(
        Context::new(&short, &chunk, &WORDS, mel).is_err(),
        "a frame count mismatch"
    );
    // The right count but not the words aligned: another word's letters, a letterless word
    // where a word was aligned, and a word with letters where none was.
    for words in [
        ["HO", "42", "YOU"],
        ["HI", "42", "YOUR"],
        ["HI", "42", "?"],
        ["HI", "AB", "YOU"],
    ] {
        let err = Context::new(&lp, &chunk, &words, mel).expect_err("not the aligned words");
        assert_eq!(err.code, "ANALYSIS_FAILED", "{words:?}");
        assert_eq!(err.details, serde_json::json!({"stage": "boundary"}));
    }
    let ctx = Context::new(&lp, &chunk, &WORDS, mel).expect("context");
    let err = features::extract(&ctx, 3, Boundary::End).expect_err("outside the chunk");
    assert_eq!(err.code, "ANALYSIS_FAILED");
    assert_eq!(err.details, serde_json::json!({"stage": "boundary"}));
}

// ---------------------------------------------------------------- the rules

/// A model that predicts `ms` for any vector.
fn constant(target: Boundary, ms: f32) -> Model {
    Model::new(target, ms, vec![vec![Node::leaf(0.0)]]).expect("model")
}

fn wide() -> Limits {
    Limits {
        lo_ms: 0,
        hi_ms: 10_000,
    }
}

#[test]
fn end_rules_apply() {
    let f = Features([0.0; FEATURE_COUNT]);
    let wf = WordFeatures { start: &f, end: &f };
    let start = constant(Boundary::Start, -12.4);
    let end = constant(Boundary::End, 23.5);
    let models = Correctors {
        start: &start,
        end: Some(&end),
    };
    let raw = WordTime {
        start_ms: 1_000,
        end_ms: 1_400,
    };

    let candidates = EndRule::candidates();
    assert_eq!(candidates.len(), 14, "Decision 24's pre-registered list");
    let names: Vec<String> = candidates.iter().map(ToString::to_string).collect();
    assert_eq!(
        names,
        [
            "raw",
            "raw-40",
            "raw-30",
            "raw-20",
            "raw-10",
            "raw+10",
            "raw+20",
            "raw+30",
            "raw+40",
            "corrector",
            "corrector-20",
            "corrector-10",
            "corrector+10",
            "corrector+20",
        ]
    );
    for (rule, end_ms) in candidates.iter().zip([
        1_400, 1_360, 1_370, 1_380, 1_390, 1_410, 1_420, 1_430, 1_440, 1_424, 1_404, 1_414, 1_434,
        1_444,
    ]) {
        let got = rules::apply(
            raw,
            Rules {
                start: StartRule::Corrector,
                end: *rule,
            },
            &models,
            &wf,
            wide(),
        )
        .expect("applies");
        assert_eq!(
            got,
            WordTime {
                start_ms: 988,
                end_ms
            },
            "{rule}"
        );
        // Wire form round trip.
        assert_eq!(rule.to_string().parse::<EndRule>().expect("parses"), *rule);
        let json = serde_json::to_string(rule).expect("serialises");
        assert_eq!(
            serde_json::from_str::<EndRule>(&json).expect("deserialises"),
            *rule
        );
    }
    for bad in [
        "",
        "Raw",
        "raw+0",
        "raw+15",
        "raw+010",
        "raw+50",
        "corrector+30",
        "corrector+",
        "raw10",
        "raw +10",
        "corrector-40",
    ] {
        assert!(
            bad.parse::<EndRule>().is_err(),
            "`{bad}` is not a candidate"
        );
        assert!(serde_json::from_str::<EndRule>(&format!("\"{bad}\"")).is_err());
    }
    assert!(!EndRule::RawPlus(15).is_registered());
    let unregistered = Rules {
        start: StartRule::Corrector,
        end: EndRule::RawPlus(15),
    };
    assert!(rules::apply(raw, unregistered, &models, &wf, wide()).is_err());

    // The raw rules need no end model; the corrector rules do, and of the right target.
    let no_end = Correctors {
        start: &start,
        end: None,
    };
    let r = |end| Rules {
        start: StartRule::Corrector,
        end,
    };
    assert!(rules::apply(raw, r(EndRule::RawPlus(10)), &no_end, &wf, wide()).is_ok());
    let err = rules::apply(raw, r(EndRule::Corrector), &no_end, &wf, wide())
        .expect_err("needs the end model");
    assert_eq!(err.code, "ANALYSIS_FAILED");
    let swapped = Correctors {
        start: &end,
        end: Some(&start),
    };
    assert!(rules::apply(raw, r(EndRule::RawCtc), &swapped, &wf, wide()).is_err());
    let wrong_end = Correctors {
        start: &start,
        end: Some(&start),
    };
    assert!(rules::apply(raw, r(EndRule::CorrectorPlus(10)), &wrong_end, &wf, wide()).is_err());

    // Halves round away from zero; predictions are clamped to ±MAX_CORRECTION_MS.
    assert_eq!(rules::correction_ms(&constant(Boundary::End, -2.5), &f), -3);
    assert_eq!(rules::correction_ms(&constant(Boundary::End, 2.5), &f), 3);
    assert_eq!(
        rules::correction_ms(&constant(Boundary::End, 1.0e9), &f),
        MAX_CORRECTION_MS
    );
    assert_eq!(
        rules::correction_ms(&constant(Boundary::End, -1.0e9), &f),
        -MAX_CORRECTION_MS
    );
    // Boundaries stay inside the limits.
    let tight = Limits {
        lo_ms: 995,
        hi_ms: 1_420,
    };
    let got = rules::apply(raw, r(EndRule::RawPlus(40)), &models, &wf, tight).expect("applies");
    assert_eq!(
        got,
        WordTime {
            start_ms: 995,
            end_ms: 1_420
        }
    );
    assert!(
        rules::apply(
            raw,
            r(EndRule::RawCtc),
            &models,
            &wf,
            Limits {
                lo_ms: 10,
                hi_ms: 5
            }
        )
        .is_err()
    );
}

#[test]
fn start_never_after_end() {
    let f = Features([0.0; FEATURE_COUNT]);
    let wf = WordFeatures { start: &f, end: &f };
    let end = constant(Boundary::End, -150.0);
    let r = |end| Rules {
        start: StartRule::Corrector,
        end,
    };

    // A start pushed past a short word's end yields: it stops MIN_WORD_MS before the end.
    let late = constant(Boundary::Start, 150.0);
    let models = Correctors {
        start: &late,
        end: Some(&end),
    };
    let raw = WordTime {
        start_ms: 1_000,
        end_ms: 1_060,
    };
    let got = rules::apply(raw, r(EndRule::RawCtc), &models, &wf, wide()).expect("applies");
    assert_eq!(
        got,
        WordTime {
            start_ms: 1_060 - MIN_WORD_MS,
            end_ms: 1_060
        }
    );
    // An end pulled before the start: the start yields again.
    let early = constant(Boundary::Start, 0.0);
    let models = Correctors {
        start: &early,
        end: Some(&end),
    };
    let got = rules::apply(raw, r(EndRule::Corrector), &models, &wf, wide()).expect("applies");
    assert_eq!(
        got,
        WordTime {
            start_ms: 890,
            end_ms: 910
        }
    );
    // At the lower limit the end moves up instead.
    let got = rules::apply(
        raw,
        r(EndRule::Corrector),
        &models,
        &wf,
        Limits {
            lo_ms: 950,
            hi_ms: 2_000,
        },
    )
    .expect("applies");
    assert_eq!(
        got,
        WordTime {
            start_ms: 950,
            end_ms: 970
        }
    );
    // Limits narrower than MIN_WORD_MS still give start ≤ end.
    let got = rules::apply(
        raw,
        r(EndRule::Corrector),
        &models,
        &wf,
        Limits {
            lo_ms: 1_000,
            hi_ms: 1_005,
        },
    )
    .expect("applies");
    assert_eq!(
        got,
        WordTime {
            start_ms: 1_000,
            end_ms: 1_005
        }
    );

    // Every combination of corrections and limits keeps start ≤ end inside the limits.
    for ds in (-200..=200).step_by(25) {
        for de in (-200..=200).step_by(25) {
            let s = constant(Boundary::Start, ds as f32);
            let e = constant(Boundary::End, de as f32);
            let models = Correctors {
                start: &s,
                end: Some(&e),
            };
            for limits in [
                wide(),
                Limits {
                    lo_ms: 990,
                    hi_ms: 1_070,
                },
                Limits {
                    lo_ms: 1_030,
                    hi_ms: 1_040,
                },
            ] {
                for rule in EndRule::candidates() {
                    let got = rules::apply(raw, r(rule), &models, &wf, limits).expect("applies");
                    assert!(
                        got.start_ms <= got.end_ms,
                        "{ds} {de} {rule} {limits:?}: {got:?}"
                    );
                    assert!(
                        got.start_ms >= limits.lo_ms && got.end_ms <= limits.hi_ms,
                        "{got:?}"
                    );
                    if limits.hi_ms - limits.lo_ms >= MIN_WORD_MS {
                        assert!(
                            got.end_ms - got.start_ms >= MIN_WORD_MS,
                            "{ds} {de} {rule}: {got:?}"
                        );
                    }
                }
            }
        }
    }
}

/// A `RawPlus(40)` end on a chunk's last word stops at the owned end (the midpoint of the
/// pause to the next chunk), and every word's limits stop at the midpoints of the pauses to its
/// neighbours.
#[test]
fn raw_plus_never_passes_owned_end() {
    // Chunks 0–400 ms and 600–1000 ms: the first window hears 0–1000 ms (49 frames) but owns
    // only 0–500 ms (frames 0–24). YOU's last letter is frame 24, so its raw end is the owned
    // end.
    let script = format!(
        "{}HI{}YOU{}",
        "-".repeat(10),
        "-".repeat(10),
        "-".repeat(24)
    );
    let lp = posteriors(&script);
    let chunks = [
        Chunk {
            start_ms: 0,
            end_ms: 400,
        },
        Chunk {
            start_ms: 600,
            end_ms: 1_000,
        },
    ];
    let w = ctc::windows(&chunks, 16_000).expect("windows")[0];
    assert_eq!((w.own_end_ms, w.end_ms, w.frames()), (500, 1_000, 49));
    let words = ["HI", "YOU"];
    let chunk = ctc::align_chunk(&w, &lp, &words).expect("aligns");
    assert_eq!(
        chunk.times[0],
        Some(WordTime {
            start_ms: 200,
            end_ms: 240
        })
    );
    assert_eq!(
        chunk.times[1],
        Some(WordTime {
            start_ms: 440,
            end_ms: 500
        })
    );

    // The 200 ms pause between HI and YOU splits at its midpoint, 340 ms.
    assert_eq!(
        Limits::for_word(&chunk, 0),
        Some(Limits {
            lo_ms: 0,
            hi_ms: 340
        })
    );
    assert_eq!(
        Limits::for_word(&chunk, 1),
        Some(Limits {
            lo_ms: 340,
            hi_ms: 500
        })
    );
    assert_eq!(Limits::for_word(&chunk, 2), None);

    let f = Features([0.0; FEATURE_COUNT]);
    let wf = WordFeatures { start: &f, end: &f };
    let start = constant(Boundary::Start, -300.0);
    let end = constant(Boundary::End, 150.0);
    let models = Correctors {
        start: &start,
        end: Some(&end),
    };
    for rule in EndRule::candidates() {
        let rules = Rules {
            start: StartRule::Corrector,
            end: rule,
        };
        for (i, raw) in chunk.times.iter().enumerate() {
            let raw = raw.expect("aligned");
            let limits = Limits::for_word(&chunk, i).expect("limits");
            let got = rules::apply(raw, rules, &models, &wf, limits).expect("applies");
            assert!(
                got.end_ms <= w.own_end_ms,
                "{rule}: {got:?} passes the owned end"
            );
            assert!(
                got.start_ms <= got.end_ms
                    && got.start_ms >= limits.lo_ms
                    && got.end_ms <= limits.hi_ms
            );
        }
    }
    let last = Rules {
        start: StartRule::Corrector,
        end: EndRule::RawPlus(40),
    };
    let limits = Limits::for_word(&chunk, 1).expect("limits");
    let got = rules::apply(chunk.times[1].expect("aligned"), last, &models, &wf, limits)
        .expect("applies");
    assert_eq!(
        got,
        WordTime {
            start_ms: 340,
            end_ms: 500
        }
    );
}

/// Corrected neighbours never overlap: over every end rule and a sweep of start and end
/// corrections, each aligned word ends no later than the next aligned word starts. The fixtures
/// are the two-word chunk above (a 200 ms pause), [`SCRIPT`] (an unaligned word between HI and
/// YOU) and words with no pause at all.
#[test]
fn corrected_neighbours_never_overlap() {
    let single = |script: &str| {
        let duration = 20 * script.len() as u64 + 5;
        (
            posteriors(script),
            vec![Chunk {
                start_ms: 0,
                end_ms: duration,
            }],
            duration * 16,
        )
    };
    let gap = format!(
        "{}HI{}YOU{}",
        "-".repeat(10),
        "-".repeat(10),
        "-".repeat(24)
    );
    let two_chunks = vec![
        Chunk {
            start_ms: 0,
            end_ms: 400,
        },
        Chunk {
            start_ms: 600,
            end_ms: 1_000,
        },
    ];
    let fixtures: Vec<(LogProbs, Vec<Chunk>, u64, Vec<&str>)> = vec![
        (posteriors(&gap), two_chunks, 16_000, vec!["HI", "YOU"]),
        {
            let (lp, c, n) = single(SCRIPT);
            (lp, c, n, WORDS.to_vec())
        },
        {
            let (lp, c, n) = single("--ABCD--");
            (lp, c, n, vec!["AB", "C", "D"])
        },
    ];
    let f = Features([0.0; FEATURE_COUNT]);
    let wf = WordFeatures { start: &f, end: &f };
    let mut checked = 0;
    for (lp, chunks, samples, words) in &fixtures {
        let w = ctc::windows(chunks, *samples).expect("windows")[0];
        let chunk = ctc::align_chunk(&w, lp, words).expect("aligns");
        let aligned: Vec<usize> = (0..words.len())
            .filter(|&i| chunk.times[i].is_some())
            .collect();
        assert!(aligned.len() >= 2, "{words:?}");
        for ds in (-200..=200).step_by(20) {
            for de in (-200..=200).step_by(20) {
                let s = constant(Boundary::Start, ds as f32);
                let e = constant(Boundary::End, de as f32);
                let models = Correctors {
                    start: &s,
                    end: Some(&e),
                };
                for rule in EndRule::candidates() {
                    let rules = Rules {
                        start: StartRule::Corrector,
                        end: rule,
                    };
                    let got: Vec<WordTime> = aligned
                        .iter()
                        .map(|&i| {
                            let limits = Limits::for_word(&chunk, i).expect("limits");
                            let raw = chunk.times[i].expect("aligned");
                            rules::apply(raw, rules, &models, &wf, limits).expect("applies")
                        })
                        .collect();
                    for pair in got.windows(2) {
                        assert!(
                            pair[0].end_ms <= pair[1].start_ms,
                            "{words:?} {ds} {de} {rule}: {got:?} overlap"
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 0);
}
