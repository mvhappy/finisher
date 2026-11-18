//! Word addressing over transcripts (plan 8C Task 3, Decision 4, arch §9.2): `w:<a>..w:<b>`
//! (0-based, inclusive), `--quote` over the normalised display text, the clip's view of a
//! transcript with global indices, and the echo `{words, text, sourceMs, timeline}`.

use fin_core::analysis::{
    SourceRange, Span, TWord, Transcript, TranscriptModels, WordRange, WordTiming, check_range,
    clip_span, echo, find_quote, normalise, parse_words, words_within,
};
use fin_core::{CoreError, Item, ItemBody, Rational};
use serde_json::{Value, json};

fn word(text: &str, start: u64, end: u64) -> TWord {
    TWord {
        text: text.into(),
        spoken: None,
        start_ms: start,
        end_ms: end,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    }
}

fn transcript(words: Vec<TWord>) -> Transcript {
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "none".into(),
        },
        words,
        segments: vec![],
        silences: vec![],
    }
}

/// `n` words `w0`, `w1`, …, word `i` at `[i × 500, i × 500 + 400]` ms.
fn numbered(n: u64) -> Transcript {
    transcript(
        (0..n)
            .map(|i| word(&format!("w{i}"), i * 500, i * 500 + 400))
            .collect(),
    )
}

/// Words from a sentence, one every 500 ms.
fn sentence(text: &str) -> Transcript {
    transcript(
        text.split(' ')
            .enumerate()
            .map(|(i, w)| word(w, i as u64 * 500, i as u64 * 500 + 400))
            .collect(),
    )
}

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

fn wr(first: u32, last: u32) -> WordRange {
    WordRange { first, last }
}

/// No clip: the whole transcript is searched.
const ALL: Option<SourceRange> = None;

/// The source window `[from, to)` in whole milliseconds.
fn ms(from: u64, to: u64) -> SourceRange {
    SourceRange::from_ms(Span {
        start_ms: from,
        end_ms: to,
    })
    .unwrap()
}

fn assert_invalid(e: &CoreError, reason: &str) {
    assert_eq!(e.code, "WORD_RANGE_INVALID", "{e:?}");
    assert_eq!(e.details["reason"], reason, "{e:?}");
}

// ---------------------------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------------------------

#[test]
fn parse_inclusive_range() {
    let w = parse_words("w:182..w:240").unwrap();
    assert_eq!(w, wr(182, 240));
    // Inclusive of both ends: the arch example reads as 59 words.
    assert_eq!(w.len(), 59);
    assert_eq!(w.to_string(), "w:182..w:240");
    assert_eq!(parse_words("w:0..w:0").unwrap(), wr(0, 0));
    assert_eq!(parse_words("w:0..w:0").unwrap().to_string(), "w:0");
    assert_eq!(
        parse_words("w:4294967295..w:4294967295").unwrap(),
        wr(u32::MAX, u32::MAX)
    );
    // The wire shape names both ends.
    assert_eq!(
        serde_json::to_value(wr(3, 9)).unwrap(),
        json!({"first": 3, "last": 9})
    );
}

#[test]
fn parse_single_word() {
    let w = parse_words("w:7").unwrap();
    assert_eq!(w, wr(7, 7));
    assert_eq!(w.len(), 1);
    assert_eq!(w.to_string(), "w:7");
}

#[test]
fn parse_refuses_reversed_and_overflow() {
    let e = parse_words("w:9..w:3").unwrap_err();
    assert_invalid(&e, "reversed");
    // 2³² does not fit an index.
    for bad in [
        "w:4294967296",
        "w:0..w:4294967296",
        "w:99999999999999999999",
    ] {
        let e = parse_words(bad).unwrap_err();
        assert_invalid(&e, "syntax");
    }
    for bad in [
        "",
        "w:",
        "w:-1",
        "w:+1",
        "w:1..",
        "w:1..2",
        "W:1",
        "w:1..w:2..w:3",
        "w: 1",
        "1..3",
        "w:1 ",
        "w:1.5",
        "w:01",
        "w:0x1",
    ] {
        let e = parse_words(bad).unwrap_err();
        assert_invalid(&e, "syntax");
        assert_eq!(e.details["words"], bad);
    }
}

// ---------------------------------------------------------------------------------------------
// Ranges against a transcript and a clip
// ---------------------------------------------------------------------------------------------

#[test]
fn range_outside_transcript_invalid() {
    let t = numbered(10);
    check_range(&t, None, wr(0, 9)).unwrap();
    check_range(&t, None, wr(4, 4)).unwrap();
    for bad in [wr(0, 10), wr(10, 10), wr(3, u32::MAX)] {
        let e = check_range(&t, None, bad).unwrap_err();
        assert_invalid(&e, "outOfRange");
        assert_eq!(e.details["transcriptWords"], 10);
    }
    let e = check_range(&numbered(0), None, wr(0, 0)).unwrap_err();
    assert_invalid(&e, "outOfRange");
    assert_eq!(e.details["transcriptWords"], 0);
}

/// Words 40–90 of a 120-word transcript sit in the clip's source range `[20 s, 45.4 s]`.
fn clip_over_40_to_90(id: &str) -> Item {
    // Word 40 starts at 20,000 ms, word 90 ends at 45,400 ms.
    Item::clip(id, "a1", r(5, 1), r(20, 1), r(127, 5))
}

#[test]
fn clip_view_uses_global_indices() {
    let t = numbered(120);
    let clip = clip_over_40_to_90("c1");
    let span = clip_span(&clip).unwrap();
    assert_eq!(
        span,
        SourceRange {
            start: r(20, 1),
            end: r(227, 5)
        }
    );
    assert_eq!(span, ms(20_000, 45_400));
    assert_eq!(words_within(&t, span), Some(wr(40, 90)));
    check_range(&t, Some(span), wr(40, 90)).unwrap();
    check_range(&t, Some(span), wr(55, 60)).unwrap();
    for bad in [wr(10, 10), wr(39, 41), wr(90, 91), wr(100, 110)] {
        let e = check_range(&t, Some(span), bad).unwrap_err();
        assert_invalid(&e, "outsideClip");
        assert_eq!(e.details["clip"], "w:40..w:90");
    }
    // Past the transcript is out of range before it is outside the clip.
    let e = check_range(&t, Some(span), wr(0, 500)).unwrap_err();
    assert_invalid(&e, "outOfRange");

    // A word belongs to the clip when its midpoint is in the clip's half-open range, so the two
    // pieces of a split own each word exactly once. Word 45 is [22,500, 22,900], midpoint 22,700.
    let left = ms(20_000, 22_700);
    let right = ms(22_700, 45_400);
    assert_eq!(words_within(&t, left), Some(wr(40, 44)));
    assert_eq!(words_within(&t, right), Some(wr(45, 90)));
    // A clip between two words shows none, and refuses every index.
    let gap = ms(20_401, 20_499);
    assert_eq!(words_within(&t, gap), None);
    let e = check_range(&t, Some(gap), wr(40, 40)).unwrap_err();
    assert_invalid(&e, "outsideClip");
    assert_eq!(e.details["clip"], Value::Null);

    // A clip edge inside a millisecond stays exact, never rounded to one.
    let fractional = Item::clip("c2", "a1", r(0, 1), r(1, 3), r(1, 1));
    assert_eq!(
        clip_span(&fractional).unwrap(),
        SourceRange {
            start: r(1, 3),
            end: r(4, 3)
        }
    );
    // Only clips have a source range.
    let image = Item::new(
        "i1",
        r(0, 1),
        r(1, 1),
        ItemBody::Image { asset: "a2".into() },
    );
    assert_eq!(clip_span(&image).unwrap_err().code, "INVALID_OP");
}

// ---------------------------------------------------------------------------------------------
// Quotes
// ---------------------------------------------------------------------------------------------

#[test]
fn quote_matches_normalised_text() {
    let t = sentence("So, Hello WORLD! It's a test — of quotes. hello");
    // Case, punctuation and whitespace are ignored; words match whole.
    for q in [
        "hello world",
        "Hello, World!",
        "  HELLO\t\nworld ",
        "hello... world?",
    ] {
        assert_eq!(find_quote(&t, ALL, q).unwrap(), wr(1, 2), "{q}");
    }
    assert_eq!(find_quote(&t, ALL, "its a test").unwrap(), wr(3, 5));
    // A word that is only punctuation (the dash) is skipped over.
    assert_eq!(find_quote(&t, ALL, "test of").unwrap(), wr(5, 7));
    assert_eq!(find_quote(&t, ALL, "so").unwrap(), wr(0, 0));
    // A quote matches whole words only, never a part of one.
    let e = find_quote(&t, ALL, "ell").unwrap_err();
    assert_invalid(&e, "quoteNotFound");
    // The range a clip shows is the only one searched.
    let late = Some(ms(4_000, 10_000));
    assert_eq!(find_quote(&t, late, "hello").unwrap(), wr(9, 9));
    // An empty quote (or one of punctuation only) matches nothing.
    for q in ["", "  ", "?!"] {
        let e = find_quote(&t, ALL, q).unwrap_err();
        assert_invalid(&e, "quoteNotFound");
    }
}

#[test]
fn quote_not_found_and_ambiguous() {
    let t = sentence("the cat sat on the mat and the cat ran");
    let e = find_quote(&t, ALL, "the cat").unwrap_err();
    assert_invalid(&e, "quoteAmbiguous");
    assert_eq!(e.details["candidates"], json!(["w:0..w:1", "w:7..w:8"]));
    assert_eq!(e.details["words"], "the cat");

    let e = find_quote(&t, ALL, "the dog").unwrap_err();
    assert_invalid(&e, "quoteNotFound");
    assert_eq!(e.details["candidates"], json!([]));

    // Inside a clip over words 4–9, "the cat" is unique; outside it the earlier match is a
    // candidate the error names.
    let tail = Some(ms(2_000, 5_000));
    assert_eq!(find_quote(&t, tail, "the cat").unwrap(), wr(7, 8));
    let head = Some(ms(0, 2_000));
    let e = find_quote(&t, head, "cat ran").unwrap_err();
    assert_invalid(&e, "quoteNotFound");
    assert_eq!(e.details["candidates"], json!(["w:8..w:9"]));

    // Candidates are capped; the count is not.
    let many = sentence(&vec!["la"; 50].join(" "));
    let e = find_quote(&many, ALL, "la").unwrap_err();
    assert_invalid(&e, "quoteAmbiguous");
    assert_eq!(e.details["count"], 50);
    assert_eq!(e.details["candidates"].as_array().unwrap().len(), 20);
    assert_eq!(e.details["candidates"][0], "w:0");
}

#[test]
fn quote_matches_display_not_spoken() {
    let mut words = vec![
        word("costs", 0, 400),
        word("$20", 500, 900),
        word("today", 1_000, 1_400),
    ];
    words[1].spoken = Some("twenty dollars".into());
    let t = transcript(words);
    assert_eq!(find_quote(&t, ALL, "$20").unwrap(), wr(1, 1));
    assert_eq!(find_quote(&t, ALL, "costs $20 today").unwrap(), wr(0, 2));
    let e = find_quote(&t, ALL, "twenty dollars").unwrap_err();
    assert_invalid(&e, "quoteNotFound");
}

// ---------------------------------------------------------------------------------------------
// The echo
// ---------------------------------------------------------------------------------------------

#[test]
fn echo_has_source_and_timeline_times() {
    let t = sentence("one two three four five six");
    // A clip at 10 s on the timeline reading the source from 1/3 s at 2× speed for 2 s, so it
    // covers source [1/3 s, 13/3 s).
    let clip = Item::new(
        "c1",
        r(10, 1),
        r(2, 1),
        ItemBody::Clip {
            asset: "a1".into(),
            source_in: r(1, 3),
            speed: r(2, 1),
        },
    );
    let span = clip_span(&clip).unwrap();
    assert_eq!(words_within(&t, span), Some(wr(1, 5)));

    // Words 2–3 are [1,000, 1,400] and [1,500, 1,900] ms of source.
    let e = echo(&t, wr(2, 3), Some(&clip)).unwrap();
    assert_eq!(e.words, [2, 3]);
    assert_eq!(e.text, "three four");
    assert_eq!(e.source_ms, [1_000, 1_900]);
    // timeline = start + (source − sourceIn) / speed, exactly.
    let tl = e.timeline.unwrap();
    assert_eq!(tl[0], r(31, 3)); // 10 + (1 − 1/3) / 2
    assert_eq!(tl[1], r(647, 60)); // 10 + (19/10 − 1/3) / 2
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        json!({
            "words": [2, 3],
            "text": "three four",
            "sourceMs": [1000, 1900],
            "timeline": ["31/3", "647/60"],
        })
    );

    // A word the clip's edge cuts (its midpoint inside) is held at the clip's edge on the
    // timeline; its source times are the word's own.
    let short = Item::new(
        "c2",
        r(0, 1),
        r(1, 1),
        ItemBody::Clip {
            asset: "a1".into(),
            source_in: r(3, 5),
            speed: r(2, 1),
        },
    );
    // Covers source [0.6 s, 2.6 s): words 1 (mid 700) … 4 (mid 2,200); word 5 (mid 2,700) out.
    assert_eq!(words_within(&t, clip_span(&short).unwrap()), Some(wr(1, 4)));
    let e = echo(&t, wr(1, 1), Some(&short)).unwrap();
    assert_eq!(e.source_ms, [500, 900]);
    // Word 1 starts at 0.5 s, before the clip's 0.6 s: held at the clip's start.
    assert_eq!(e.timeline.unwrap(), [r(0, 1), r(3, 20)]);

    // Without a clip (an asset's transcript) there is no timeline.
    let e = echo(&t, wr(0, 5), None).unwrap();
    assert_eq!(e.text, "one two three four five six");
    assert_eq!(e.source_ms, [0, 2_900]);
    assert!(e.timeline.is_none());
    assert!(serde_json::to_value(&e).unwrap().get("timeline").is_none());

    // The echo checks its range.
    assert_invalid(&echo(&t, wr(0, 6), None).unwrap_err(), "outOfRange");
    assert_invalid(&echo(&t, wr(0, 0), Some(&clip)).unwrap_err(), "outsideClip");
}

// ---------------------------------------------------------------------------------------------
// Review regressions (codex-o, 2026-11-17)
// ---------------------------------------------------------------------------------------------

/// A clip edge is an exact rational: a word whose midpoint is past it belongs to the clip even
/// when the edge falls inside the millisecond before that midpoint.
#[test]
fn clip_edges_are_exact_not_rounded() {
    // Word 0 is [333, 334] ms, midpoint 333.5 ms; word 1 is [1,000, 1,400] ms.
    let t = transcript(vec![word("edge", 333, 334), word("next", 1_000, 1_400)]);
    // A split at 1/3 s (333.33… ms): the midpoint is after it, so the right piece owns the word.
    let left = Item::clip("l", "a1", r(0, 1), r(0, 1), r(1, 3));
    let right = Item::clip("r", "a1", r(1, 3), r(1, 3), r(1, 1));
    assert_eq!(words_within(&t, clip_span(&left).unwrap()), None);
    assert_eq!(words_within(&t, clip_span(&right).unwrap()), Some(wr(0, 1)));
    check_range(&t, Some(clip_span(&right).unwrap()), wr(0, 0)).unwrap();
    let e = echo(&t, wr(0, 0), Some(&right)).unwrap();
    assert_eq!(e.source_ms, [333, 334]);
    // The edge exactly on the midpoint (333.5 ms = 667/2000 s): half-open, so the piece that
    // starts there owns it.
    let left = Item::clip("l", "a1", r(0, 1), r(0, 1), r(667, 2000));
    let right = Item::clip("r", "a1", r(667, 2000), r(667, 2000), r(1, 1));
    assert_eq!(words_within(&t, clip_span(&left).unwrap()), None);
    assert_eq!(words_within(&t, clip_span(&right).unwrap()), Some(wr(0, 1)));
    // An end just before the midpoint (333.4 ms) leaves the word out.
    let short = Item::clip("s", "a1", r(0, 1), r(0, 1), r(1667, 5000));
    assert_eq!(words_within(&t, clip_span(&short).unwrap()), None);
}

/// A `WordRange` built or deserialised with its ends reversed is refused, never indexed.
#[test]
fn reversed_range_refused_not_panicking() {
    let t = numbered(10);
    let reversed: WordRange = serde_json::from_value(json!({"first": 1, "last": 0})).unwrap();
    assert_eq!(reversed, wr(1, 0));
    assert_eq!(reversed.len(), 0);
    assert!(reversed.is_empty());
    assert!(!wr(0, 0).is_empty());
    assert_eq!(wr(u32::MAX, 0).len(), 0);
    let e = check_range(&t, None, reversed).unwrap_err();
    assert_eq!(
        e.details,
        json!({"reason": "reversed", "words": "w:1..w:0"})
    );
    let clip = clip_over_40_to_90("c1");
    let e = check_range(&numbered(120), Some(clip_span(&clip).unwrap()), wr(60, 50)).unwrap_err();
    assert_invalid(&e, "reversed");
    // The echo refuses it rather than panicking on an empty slice.
    assert_invalid(&echo(&t, reversed, None).unwrap_err(), "reversed");
    assert_invalid(&echo(&t, wr(u32::MAX, 0), None).unwrap_err(), "reversed");
}

/// Quotes match under full Unicode case folding, not lowercasing.
#[test]
fn quote_case_folds_beyond_lowercase() {
    let t = sentence("Die Straße ist lang");
    assert_eq!(find_quote(&t, ALL, "STRASSE").unwrap(), wr(1, 1));
    assert_eq!(find_quote(&t, ALL, "die strasse").unwrap(), wr(0, 1));
    assert_eq!(find_quote(&t, ALL, "STRAẞE IST").unwrap(), wr(1, 2));
    let t = sentence("DIE STRASSE");
    assert_eq!(find_quote(&t, ALL, "Straße").unwrap(), wr(1, 1));
    // Ligatures, final sigma, long s, Greek iota subscript.
    for (a, b) in [
        ("ﬁne", "FINE"),
        ("ΟΔΟΣ", "οδος"),
        ("οδός", "ΟΔΌΣ"),
        ("ſtraſſe", "STRASSE"),
        ("ᾳ", "ΑΙ"),
        ("ǅ", "ǆ"),
    ] {
        assert_eq!(normalise(a), normalise(b), "{a} ~ {b}");
    }
    // Full folding ignores language: dotless ı stays apart from i (and I folds to i).
    assert_eq!(normalise("ılık"), "ılık");
    assert_ne!(normalise("ılık"), normalise("ilik"));
    assert_eq!(normalise("ILIK"), normalise("ilik"));
    let t = sentence("sıcak ılık");
    assert_invalid(&find_quote(&t, ALL, "ilik").unwrap_err(), "quoteNotFound");
    assert_invalid(&find_quote(&t, ALL, "ILIK").unwrap_err(), "quoteNotFound");
    assert_eq!(find_quote(&t, ALL, "ılık").unwrap(), wr(1, 1));
}

/// The fold is a fixpoint and blind to case: a character, its uppercase and its lowercase all
/// normalise alike, for every scalar value (the toolchain's Unicode tables, so the same on
/// every target). The one exception is dotless ı, whose uppercase `I` folds to `i`.
#[test]
fn normalise_folds_every_scalar_value() {
    for c in (0..=0x10_FFFFu32).filter_map(char::from_u32) {
        let n = normalise(&c.to_string());
        let at = c as u32;
        assert_eq!(normalise(&n), n, "not idempotent at U+{at:04X}");
        let up: String = c.to_uppercase().collect();
        let low: String = c.to_lowercase().collect();
        if c != 'ı' {
            assert_eq!(normalise(&up), n, "uppercase differs at U+{at:04X}");
        }
        assert_eq!(normalise(&low), n, "lowercase differs at U+{at:04X}");
    }
}

/// Every refusal carries the contract's `{reason, words}`, `words` being the words as the
/// caller gave them (a `w:` range or the quote), plus the reason's own diagnostics.
#[test]
fn every_refusal_has_reason_and_words() {
    let t = sentence("the cat sat on the mat and the cat ran");
    let shapes: Vec<(CoreError, Value)> = vec![
        (
            parse_words("w:01").unwrap_err(),
            json!({"reason": "syntax", "words": "w:01"}),
        ),
        (
            parse_words("w:9..w:3").unwrap_err(),
            json!({"reason": "reversed", "words": "w:9..w:3"}),
        ),
        (
            check_range(&t, None, wr(3, 2)).unwrap_err(),
            json!({"reason": "reversed", "words": "w:3..w:2"}),
        ),
        (
            check_range(&t, None, wr(0, 10)).unwrap_err(),
            json!({"reason": "outOfRange", "words": "w:0..w:10", "transcriptWords": 10}),
        ),
        (
            check_range(
                &numbered(120),
                Some(clip_span(&clip_over_40_to_90("c")).unwrap()),
                wr(10, 10),
            )
            .unwrap_err(),
            json!({"reason": "outsideClip", "words": "w:10", "clip": "w:40..w:90"}),
        ),
        (
            find_quote(&t, ALL, "the dog").unwrap_err(),
            json!({"reason": "quoteNotFound", "words": "the dog", "candidates": [], "count": 0}),
        ),
        (
            find_quote(&t, ALL, "the cat").unwrap_err(),
            json!({
                "reason": "quoteAmbiguous",
                "words": "the cat",
                "candidates": ["w:0..w:1", "w:7..w:8"],
                "count": 2,
            }),
        ),
    ];
    for (e, want) in shapes {
        assert_eq!(e.code, "WORD_RANGE_INVALID", "{e:?}");
        assert_eq!(e.details, want, "{e:?}");
        assert!(e.fix.is_some(), "{e:?}");
    }
}
