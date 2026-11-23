//! The state predicates (plan Decision 7): one pass and one fail each, with its reason, and the
//! edge cases Task 3 names. Projects are built with fin-core's own ops through `apply_tx`.

use std::sync::atomic::{AtomicUsize, Ordering};

use fin_core::{MemIds, Op, Project, Rational, SCHEMA_VERSION, Tx, apply_tx, new_project};
use fin_eval::checks::{CheckError, check, evaluate, score_state};
use fin_eval::checks_inputs::{HistoryInput, Inputs, LayoutsInput, SetupInput};
use fin_eval::task::{Check, EvalTask, Pred};
use fin_eval::words::{Reference, Word};
use serde_json::{Value, json};

// ---- building projects ----

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn ph(prefix: &str) -> String {
    format!("${prefix}{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn apply(p: &Project, ops: Vec<Value>) -> Project {
    let ops: Vec<Op> = ops
        .into_iter()
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    let tx = Tx {
        tx_id: "tx-test".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    };
    let mut ids = MemIds::after(p);
    apply_tx(p, &tx, &mut ids).unwrap().project
}

fn clip(track: &str, at: &str, asset: &str, source_in: &str, dur: &str) -> Value {
    json!({
        "op": "item.insert", "id": ph("c"), "track": track, "at": at, "duration": dur,
        "mode": "overwrite", "kind": "clip", "asset": asset, "sourceIn": source_in,
    })
}

fn caption(track: &str, at: &str, dur: &str, words: &[(&str, &str, &str)]) -> Value {
    let words: Vec<Value> = words
        .iter()
        .map(|(t, s, e)| json!({"text": t, "start": s, "end": e}))
        .collect();
    json!({
        "op": "item.insert", "id": ph("k"), "track": track, "at": at, "duration": dur,
        "mode": "overwrite", "kind": "caption", "words": words, "style": "preset:bold",
    })
}

fn graphic(track: &str, at: &str, dur: &str, title: &str) -> Value {
    json!({
        "op": "item.insert", "id": ph("g"), "track": track, "at": at, "duration": dur,
        "mode": "overwrite", "kind": "graphic", "asset": "a3", "slots": {"title": title},
    })
}

fn set(item: &str, path: &str, value: Value) -> Value {
    json!({"op": "param.set", "item": item, "path": path, "value": value})
}

/// Timeline `tl1` at 30 fps, 1080×1920: a/v asset `a1` (60 s), audio asset `a2`, template `a3`
/// (one text slot `title`); V1 (`t1`) holds clips `c1`, `c2`, `c3` of a1 touching at 4 s and
/// 8 s; A1 (`t2`) holds `c4`, a2 from 0 for 12 s; caption tracks C1 (`t3`) and C2 (`t4`).
fn base() -> Project {
    let p = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    apply(
        &p,
        vec![
            json!({"op": "asset.add", "id": "$a", "kind": "media", "location": {"root": {"kind": "project"}, "path": "media/a.mov"},
                "fingerprint": "fp2:0000000000000000000000000000000000000000000000000000000000000000", "duration": "60",
                "video": {"width": 1920, "height": 1080, "rate": "30"},
                "audio": {"sampleRate": 48000, "channels": 2}}),
            json!({"op": "asset.add", "id": "$b", "kind": "media", "location": {"root": {"kind": "project"}, "path": "media/b.wav"},
                "fingerprint": "fp2:0000000000000000000000000000000000000000000000000000000000000000", "duration": "60",
                "audio": {"sampleRate": 48000, "channels": 2}}),
            json!({"op": "asset.add", "id": "$g", "kind": "lottieTemplate", "location": {"root": {"kind": "project"}, "path": "media/t.json"},
                "fingerprint": "fp2:0000000000000000000000000000000000000000000000000000000000000000", "duration": "5",
                "lottie": {"width": 1080, "height": 1920, "rate": "30", "duration": "5",
                    "slots": [{"id": "title", "kind": "text"}, {"id": "tint", "kind": "color"}]}}),
            clip("t1", "0", "$a", "0", "4"),
            clip("t1", "4", "$a", "10", "4"),
            clip("t1", "8", "$a", "20", "4"),
            clip("t2", "0", "$b", "0", "12"),
            json!({"op": "track.add", "id": "$t3", "timeline": "tl1", "kind": "caption"}),
            json!({"op": "track.add", "id": "$t4", "timeline": "tl1", "kind": "caption"}),
        ],
    )
}

fn pred(v: Value) -> Pred {
    serde_json::from_value(v).unwrap()
}

/// Judges `pred` on `inputs`, panicking on a task error.
fn judge(p: &Pred, inputs: &Inputs<'_>) -> (bool, String) {
    check(p, inputs).unwrap_or_else(|e| panic!("task error: {e}"))
}

fn on(p: &Project, v: Value) -> (bool, String) {
    judge(&pred(v), &Inputs::snapshot(p))
}

#[track_caller]
fn passes(got: (bool, String)) {
    assert!(got.0, "expected a pass: {}", got.1);
}

#[track_caller]
fn fails(got: (bool, String), reason: &str) {
    assert!(!got.0, "expected a fail: {}", got.1);
    assert!(
        got.1.contains(reason),
        "reason {:?} lacks {reason:?}",
        got.1
    );
}

fn range(a: i64, b: i64) -> Value {
    json!({"startUs": a, "endUs": b})
}

// ---- over the snapshot ----

#[test]
fn item_count_pass_and_fail() {
    let p = base();
    passes(on(
        &p,
        json!({"type": "itemCount", "kind": "clip", "track": "V1", "op": "eq", "n": 3}),
    ));
    passes(on(
        &p,
        json!({"type": "itemCount", "kind": "clip", "timeline": "Timeline 1", "op": "eq", "n": 4}),
    ));
    fails(
        on(
            &p,
            json!({"type": "itemCount", "kind": "clip", "track": "V1", "op": "eq", "n": 4}),
        ),
        "3 clip item(s) on track \"V1\", want = 4",
    );
    fails(
        on(
            &p,
            json!({"type": "itemCount", "kind": "clip", "timeline": "Vertical", "op": "ge", "n": 0}),
        ),
        "no timeline \"Vertical\"",
    );
}

#[test]
fn item_at_pass_and_fail() {
    let p = apply(&base(), vec![graphic("t1", "12", "3", "Hi")]);
    let at =
        |a, b| json!({"type": "itemAt", "kind": "graphic", "range": range(a, b), "tolFrames": 1});
    passes(on(&p, at(12_000_000, 15_000_000)));
    fails(
        on(&p, at(0, 3_000_000)),
        "no graphic within 1 frame(s) of 0.000s–3.000s",
    );
}

#[test]
fn item_at_off_by_two_frames_fails() {
    // 3 s and 2 frames (at 30 fps).
    let p = apply(&base(), vec![graphic("t1", "12", "46/15", "Hi")]);
    let at = |tol| json!({"type": "itemAt", "kind": "graphic", "range": range(12_000_000, 15_000_000), "tolFrames": tol});
    fails(on(&p, at(1)), "end +2.00 f");
    passes(on(&p, at(2)));
}

#[test]
fn duration_pass_and_fail() {
    let p = base();
    passes(on(&p, json!({"type": "duration", "targetUs": 12_000_000})));
    fails(
        on(&p, json!({"type": "duration", "targetUs": 13_000_000})),
        "lasts 12.000s, want 13.000s ± 0.500s",
    );
}

#[test]
fn duration_tolerance_is_inclusive() {
    let p = base();
    passes(on(
        &p,
        json!({"type": "duration", "targetUs": 12_500_000, "tolUs": 500_000}),
    ));
    passes(on(
        &p,
        json!({"type": "duration", "targetUs": 11_500_000, "tolUs": 500_000}),
    ));
    fails(
        on(
            &p,
            json!({"type": "duration", "targetUs": 12_500_001, "tolUs": 500_000}),
        ),
        "lasts",
    );
}

#[test]
fn timeline_format_pass_and_fail() {
    let p = apply(
        &base(),
        vec![
            json!({"op": "timeline.add", "id": "$tl", "name": "Wide", "rate": "30",
            "resolution": {"width": 1920, "height": 1080}}),
        ],
    );
    passes(on(
        &p,
        json!({"type": "timelineFormat", "width": 1080, "height": 1920}),
    ));
    passes(on(
        &p,
        json!({"type": "timelineFormat", "timeline": "Wide", "width": 1920, "height": 1080}),
    ));
    fails(
        on(
            &p,
            json!({"type": "timelineFormat", "width": 1920, "height": 1080}),
        ),
        "is 1080×1920, want 1920×1080",
    );
}

fn dissolve(between: [&str; 2], dur: &str) -> Value {
    json!({"op": "transition.set", "id": ph("x"), "track": "t1", "between": between,
        "kind": "dissolve", "duration": dur})
}

fn all_dissolves(frames: u32) -> Value {
    json!({"type": "transitionAll", "kind": "dissolve", "durationFrames": frames})
}

#[test]
fn transition_all_pass_and_fail() {
    let p = apply(
        &base(),
        vec![dissolve(["c1", "c2"], "2/5"), dissolve(["c2", "c3"], "2/5")],
    );
    passes(on(&p, all_dissolves(12)));
    fails(
        on(&base(), all_dissolves(12)),
        "2 of 2 cut(s) lack a dissolve",
    );
}

#[test]
fn transition_all_missing_one_cut_fails() {
    let p = apply(&base(), vec![dissolve(["c1", "c2"], "2/5")]);
    fails(
        on(&p, all_dissolves(12)),
        "1 of 2 cut(s) lack a dissolve of 12 frames: cut c2|c3 at 8.000s on t1: no transition",
    );
}

#[test]
fn transition_all_wrong_length_fails() {
    let p = apply(
        &base(),
        vec![dissolve(["c1", "c2"], "2/5"), dissolve(["c2", "c3"], "1/3")],
    );
    fails(
        on(&p, all_dissolves(12)),
        "c2|c3 at 8.000s on t1: Dissolve of 10.00 frames",
    );
}

#[test]
fn caption_coverage_pass_and_fail() {
    let p = apply(
        &base(),
        vec![
            caption("t3", "0", "2", &[("one", "0", "1")]),
            caption("t3", "2", "2", &[("two", "0", "1")]),
        ],
    );
    let cov = |b, min| json!({"type": "captionCoverage", "range": range(0, b), "min": min});
    passes(on(&p, cov(4_000_000, 0.95)));
    fails(
        on(&p, cov(8_000_000, 0.95)),
        "captions cover 50.0 % of 0.000s–8.000s",
    );
}

#[test]
fn caption_coverage_counts_overlap_once() {
    // [0, 2) on C1 and [1, 3) on C2 cover 3 s of 4, not 4.
    let p = apply(
        &base(),
        vec![
            caption("t3", "0", "2", &[("one", "0", "1")]),
            caption("t4", "1", "2", &[("two", "0", "1")]),
        ],
    );
    let cov = |min| json!({"type": "captionCoverage", "range": range(0, 4_000_000), "min": min});
    passes(on(&p, cov(0.75)));
    fails(on(&p, cov(0.76)), "75.0 %");
}

#[test]
fn caption_text_pass_and_fail() {
    let p = apply(
        &base(),
        vec![caption(
            "t3",
            "0",
            "2",
            &[("Hello", "0", "1"), ("there", "1", "2")],
        )],
    );
    let text = |t: &str| json!({"type": "captionText", "range": range(0, 2_000_000), "text": t});
    passes(on(&p, text("Hello   there\n")));
    fails(
        on(&p, text("Hello there!")),
        "read \"Hello there\", want \"Hello there!\"",
    );
}

#[test]
fn caption_text_joins_blocks_in_order() {
    // Inserted out of order; a block mostly outside the range is not part of its text.
    let p = apply(
        &base(),
        vec![
            caption(
                "t3",
                "2",
                "2",
                &[("general", "0", "1"), ("kenobi", "1", "2")],
            ),
            caption("t3", "0", "2", &[("hello", "0", "1"), ("there", "1", "2")]),
            caption("t3", "39/10", "2", &[("outside", "0", "1")]),
        ],
    );
    let text = |t: &str| json!({"type": "captionText", "range": range(0, 4_000_000), "text": t});
    passes(on(&p, text("hello there general kenobi")));
    fails(
        on(&p, text("general kenobi hello there")),
        "2 caption block(s)",
    );
}

#[test]
fn text_equals_pass_and_fail() {
    let p = apply(&base(), vec![graphic("t1", "12", "3", "Opening night")]);
    let eq = |sel: &str, t: &str| json!({"type": "textEquals", "selector": sel, "text": t});
    passes(on(&p, eq("graphic@13s", "Opening night")));
    let id = &p.timelines[0].tracks[0].items[3].id;
    passes(on(&p, eq(&format!("{id}#title"), "Opening night")));
    fails(
        on(&p, eq("graphic@f390", "Opening Night")),
        "reads \"Opening night\", want \"Opening Night\"",
    );
    fails(
        on(&p, eq("graphic@1s", "Opening night")),
        "no graphic at 1.000s",
    );
}

#[test]
fn gain_below_pass_and_fail() {
    let gain = json!({"type": "gainBelow", "track": "A1", "range": range(4_000_000, 6_000_000), "db": -60.0});
    fails(
        on(&base(), gain.clone()),
        "the loudest gain on track t2 in 4.000s–6.000s is 0.0 dB",
    );
    // Split c4 at 4 s and 6 s and pull the middle piece down.
    let p = apply(
        &base(),
        vec![
            json!({"op": "item.split", "item": "c4", "offset": "4", "id": "$m"}),
            json!({"op": "item.split", "item": "$m", "offset": "2", "id": "$n"}),
            set("$m", "audio.gain", json!(-80.0)),
        ],
    );
    passes(on(&p, gain.clone()));
    // The same range checked with a looser bound than the item's gain fails.
    fails(
        on(
            &p,
            json!({"type": "gainBelow", "track": "A1", "range": range(4_000_000, 6_000_000), "db": -90.0}),
        ),
        "-80.0 dB",
    );
}

// ---- over the word table ----

/// Words of a2 (on A1, which plays 0–12 s of it).
fn words() -> Vec<Word> {
    let w = |id: &str, a: f64, b: f64, text: &str| Word {
        asset: "a2".into(),
        id: id.into(),
        start_us: (a * 1e6) as i64,
        end_us: (b * 1e6) as i64,
        text: text.into(),
        filler: text == "um",
        speaker: Some("A".into()),
    };
    vec![
        w("w1", 1.0, 1.5, "Hello,"),
        w("w2", 1.5, 2.0, "world."),
        w("w3", 3.0, 3.5, "um"),
        w("w4", 14.0, 14.5, "Goodbye"),
        w("w5", 15.0, 15.5, "hello"),
        w("w6", 15.5, 16.0, "world"),
    ]
}

fn with_words<'a>(p: &'a Project, w: &'a [Word]) -> Inputs<'a> {
    Inputs {
        words: Some(w),
        ..Inputs::snapshot(p)
    }
}

#[test]
fn words_kept_pass_and_fail() {
    let (p, w) = (base(), words());
    let kept = |q: &str, o: Option<u32>| json!({"type": "wordsKept", "quote": q, "occurrence": o});
    passes(judge(
        &pred(kept("hello world", Some(1))),
        &with_words(&p, &w),
    ));
    fails(
        judge(&pred(kept("goodbye", None)), &with_words(&p, &w)),
        "1 of 1 word(s) of \"goodbye\" are dropped: w4",
    );
}

#[test]
fn words_dropped_pass_and_fail() {
    let (p, w) = (base(), words());
    let dropped =
        |q: &str, o: Option<u32>| json!({"type": "wordsDropped", "quote": q, "occurrence": o});
    passes(judge(
        &pred(dropped("HELLO WORLD", Some(2))),
        &with_words(&p, &w),
    ));
    fails(
        judge(&pred(dropped("hello world", Some(1))), &with_words(&p, &w)),
        "2 of 2 word(s)",
    );
}

#[test]
fn words_kept_ambiguous_quote_is_task_error() {
    let (p, w) = (base(), words());
    let checks = vec![Check {
        id: "kept".into(),
        required: true,
        pred: pred(json!({"type": "wordsKept", "quote": "hello world"})),
    }];
    let err = evaluate(&checks, &with_words(&p, &w)).unwrap_err();
    assert_eq!(err.check, "kept");
    assert!(err.message.contains("occurs 2 times"), "{err}");
    // Not in the table at all, or past its last occurrence: task errors too.
    for v in [
        json!({"type": "wordsKept", "quote": "farewell"}),
        json!({"type": "wordsDropped", "quote": "hello", "occurrence": 3}),
    ] {
        assert!(check(&pred(v), &with_words(&p, &w)).is_err());
    }
}

#[test]
fn no_filler_pass_and_fail() {
    let w = words();
    fails(
        judge(&pred(json!({"type": "noFiller"})), &with_words(&base(), &w)),
        "1 of 1 filler(s) kept: w3",
    );
    // Lift 3–3.5 s out of the audio.
    let p = apply(
        &base(),
        vec![
            json!({"op": "item.split", "item": "c4", "offset": "3", "id": "$m"}),
            json!({"op": "item.split", "item": "$m", "offset": "1/2", "id": "$n"}),
            json!({"op": "item.delete", "item": "$m", "mode": "lift"}),
        ],
    );
    passes(judge(
        &pred(json!({"type": "noFiller"})),
        &with_words(&p, &w),
    ));
    // A table that marks no filler cannot judge it.
    let plain: Vec<Word> = w.into_iter().filter(|x| !x.filler).collect();
    assert!(check(&pred(json!({"type": "noFiller"})), &with_words(&p, &plain)).is_err());
}

/// Speakers A (10 words, 9 kept), B (10 words, 1 kept) and their fillers.
fn speakers() -> (Project, Vec<Word>) {
    let p = apply(&base(), vec![]);
    let mut out = Vec::new();
    for (s, offset, kept) in [("A", 0.0_f64, 9), ("B", 20.0, 1)] {
        for i in 0..10 {
            // A1 plays 0–12 s: words at ≥ 12 s are dropped.
            let at = if i < kept {
                i as f64
            } else {
                13.0 + i as f64 + offset
            };
            out.push(Word {
                asset: "a2".into(),
                id: format!("{s}{i}"),
                start_us: (at * 1e6) as i64,
                end_us: ((at + 0.5) * 1e6) as i64,
                text: format!("{s}{i}"),
                filler: false,
                speaker: Some(s.into()),
            });
        }
        // A dropped filler of each speaker, which must not count.
        out.push(Word {
            asset: "a2".into(),
            id: format!("{s}um"),
            start_us: 50_000_000,
            end_us: 50_500_000,
            text: "um".into(),
            filler: true,
            speaker: Some(s.into()),
        });
    }
    (p, out)
}

#[test]
fn speaker_kept_pass_and_fail() {
    let (p, w) = speakers();
    let sk = |min: f64, max: f64| json!({"type": "speakerKept", "speaker": "A", "minKept": min, "maxOthers": max});
    passes(judge(&pred(sk(0.9, 0.1)), &with_words(&p, &w)));
    fails(
        judge(&pred(sk(0.9, 0.05)), &with_words(&p, &w)),
        "\"B\": 1/10 kept (10.0 %, want ≤ 5.0 %)",
    );
}

#[test]
fn speaker_kept_shares() {
    let (p, w) = speakers();
    let sk = |s: &str, min: f64, max: f64| json!({"type": "speakerKept", "speaker": s, "minKept": min, "maxOthers": max});
    // A keeps exactly 9 of its 10 non-filler words (its dropped filler is not counted).
    fails(
        judge(&pred(sk("A", 0.91, 1.0)), &with_words(&p, &w)),
        "\"A\": 9/10 kept (90.0 %, want ≥ 91.0 %)",
    );
    passes(judge(&pred(sk("B", 0.1, 0.9)), &with_words(&p, &w)));
    fails(
        judge(&pred(sk("B", 0.1, 0.89)), &with_words(&p, &w)),
        "\"A\": 9/10 kept",
    );
    assert!(check(&pred(sk("C", 0.5, 0.5)), &with_words(&p, &w)).is_err());
}

/// A reason with its double-quoted text taken out, as the report's `plainReason` does.
fn unquoted(reason: &str) -> String {
    let (mut out, mut in_quote, mut escaped) = (String::new(), false, false);
    for c in reason.chars() {
        match (in_quote, escaped, c) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (true, false, '"') => in_quote = false,
            (true, false, _) => {}
            (false, _, '"') => in_quote = true,
            (false, _, c) => out.push(c),
        }
    }
    out
}

#[test]
fn reasons_hold_no_snapshot_table_or_layout_text_outside_quotes() {
    // A matched word's own text (case and punctuation differ from the quote) and a speaker
    // label from the table, and a font key from the layouts: all are quoted or left out.
    let p = base();
    let mut w = words();
    w[3].text = "GoodBye, planted-secret".into();
    let (_, reason) = judge(
        &pred(json!({"type": "wordsKept", "quote": "goodbye planted secret"})),
        &with_words(&p, &w),
    );
    let plain = unquoted(&reason);
    assert!(
        !plain.contains("GoodBye") && !plain.contains("planted"),
        "{reason}"
    );
    assert!(
        reason.contains("w4"),
        "the word is named by its id: {reason}"
    );

    let (p, mut w) = speakers();
    for x in &mut w {
        if x.speaker.as_deref() == Some("B") {
            x.speaker = Some("Secret Speaker".into());
        }
    }
    let sk = json!({"type": "speakerKept", "speaker": "A", "minKept": 0.9, "maxOthers": 0.05});
    let (ok, reason) = judge(&pred(sk), &with_words(&p, &w));
    assert!(!ok);
    assert!(!unquoted(&reason).contains("Secret"), "{reason}");

    let p = captioned();
    let id = p.timelines[0].tracks[2].items[0].id.clone();
    let l = layouts(json!({
        &id: {"layout": null, "unmeasured": {"reason": "fontMissing", "keys": ["Secret:700:0"]}},
    }));
    let (ok, reason) = judge(&pred(json!({"type": "noOverflow"})), &with_layouts(&p, &l));
    assert!(!ok);
    assert!(!unquoted(&reason).contains("Secret"), "{reason}");
}

// ---- over injected inputs ----

fn layout(overflow: bool) -> Value {
    json!({"layout": {"lines": [], "words": [], "width": 0, "height": 0, "overflow": overflow,
        "missing": [], "faces": []}})
}

fn layouts(v: Value) -> LayoutsInput {
    serde_json::from_value(json!({ "blocks": v })).unwrap()
}

fn captioned() -> Project {
    apply(
        &base(),
        vec![
            caption("t3", "0", "2", &[("one", "0", "1")]),
            caption("t3", "2", "2", &[("two", "0", "1")]),
        ],
    )
}

fn with_layouts<'a>(p: &'a Project, l: &'a LayoutsInput) -> Inputs<'a> {
    Inputs {
        layouts: Some(l),
        ..Inputs::snapshot(p)
    }
}

#[test]
fn no_overflow_pass_and_fail() {
    let p = captioned();
    let ids: Vec<String> = p.timelines[0].tracks[2]
        .items
        .iter()
        .map(|i| i.id.clone())
        .collect();
    let fine = layouts(json!({ &ids[0]: layout(false), &ids[1]: layout(false) }));
    passes(judge(
        &pred(json!({"type": "noOverflow"})),
        &with_layouts(&p, &fine),
    ));
    let over = layouts(json!({ &ids[0]: layout(false), &ids[1]: layout(true) }));
    fails(
        judge(
            &pred(json!({"type": "noOverflow"})),
            &with_layouts(&p, &over),
        ),
        &format!("{}: overflows", ids[1]),
    );
    // Only the blocks in the range count.
    passes(judge(
        &pred(json!({"type": "noOverflow", "range": range(0, 2_000_000)})),
        &with_layouts(&p, &over),
    ));
}

#[test]
fn no_overflow_fails_closed_on_unmeasured() {
    let p = captioned();
    let ids: Vec<String> = p.timelines[0].tracks[2]
        .items
        .iter()
        .map(|i| i.id.clone())
        .collect();
    let l = layouts(json!({
        &ids[0]: {"layout": null, "unmeasured": {"reason": "fontMissing", "keys": ["Inter:700:0"]}},
    }));
    fails(
        judge(&pred(json!({"type": "noOverflow"})), &with_layouts(&p, &l)),
        &format!(
            "{}: unmeasured (FontMissing: \"Inter:700:0\"); {}: not measured",
            ids[0], ids[1]
        ),
    );
}

fn setup(p: &Project) -> SetupInput {
    SetupInput {
        snapshot: p.clone(),
        labels: [("bad".to_string(), "tx-bad".to_string())].into(),
        tx_ids: Vec::new(),
    }
}

fn with_setup<'a>(p: &'a Project, s: &'a SetupInput) -> Inputs<'a> {
    Inputs {
        setup: Some(s),
        ..Inputs::snapshot(p)
    }
}

fn unchanged(kinds: &[&str]) -> Pred {
    pred(json!({"type": "unchangedExcept", "kinds": kinds}))
}

/// `base` with c4's 4–6 s pulled down to −80 dB by two splits.
fn muted_range() -> Project {
    apply(
        &base(),
        vec![
            json!({"op": "item.split", "item": "c4", "offset": "4", "id": "$m"}),
            json!({"op": "item.split", "item": "$m", "offset": "2", "id": "$n"}),
            set("$m", "audio.gain", json!(-80.0)),
        ],
    )
}

#[test]
fn unchanged_except_pass_and_fail() {
    let s = setup(&base());
    let p = muted_range();
    passes(judge(&unchanged(&["gain"]), &with_setup(&p, &s)));
    passes(judge(&unchanged(&[]), &with_setup(&base(), &s)));
    fails(
        judge(&unchanged(&[]), &with_setup(&p, &s)),
        "gain changed at tl1/t2",
    );
    // A new timeline is a `timelineAdded` change, whatever it holds.
    let wide = apply(
        &base(),
        vec![
            json!({"op": "timeline.add", "id": "$tl", "name": "Wide", "rate": "30",
            "resolution": {"width": 1920, "height": 1080}}),
        ],
    );
    passes(judge(
        &unchanged(&["timelineAdded"]),
        &with_setup(&wide, &s),
    ));
}

/// `unchangedExcept {kinds: ["gain"], range: 4–6 s}`, as `mute-range` checks it.
fn gain_in_range() -> Pred {
    pred(
        json!({"type": "unchangedExcept", "kinds": ["gain"], "range": range(4_000_000, 6_000_000)}),
    )
}

#[test]
fn unchanged_except_range_passes_split_and_gain_inside() {
    let s = setup(&base());
    passes(judge(&gain_in_range(), &with_setup(&muted_range(), &s)));
    // Nothing changed passes too (gainBelow is what fails the null solution).
    passes(judge(&gain_in_range(), &with_setup(&base(), &s)));
}

#[test]
fn unchanged_except_range_fails_a_whole_clip_mute() {
    let s = setup(&base());
    let p = apply(&base(), vec![set("c4", "audio.gain", json!(-80.0))]);
    // Without a range the whole-clip mute is an allowed `gain` change; with it, it is not.
    passes(judge(&unchanged(&["gain"]), &with_setup(&p, &s)));
    fails(
        judge(&gain_in_range(), &with_setup(&p, &s)),
        "audio outside 4.000s–6.000s differs from setup",
    );
    // A mute that starts inside the range but runs past its end fails too.
    let late = apply(
        &base(),
        vec![
            json!({"op": "item.split", "item": "c4", "offset": "4", "id": "$m"}),
            set("$m", "audio.gain", json!(-80.0)),
        ],
    );
    fails(
        judge(&gain_in_range(), &with_setup(&late, &s)),
        "audio outside 4.000s–6.000s differs from setup",
    );
}

#[test]
fn unchanged_except_range_fails_a_track_gain_mute() {
    let s = setup(&base());
    let p = apply(
        &base(),
        vec![json!({"op": "track.set", "track": "t2", "path": "gain", "value": -80.0})],
    );
    fails(
        judge(&gain_in_range(), &with_setup(&p, &s)),
        "gain changed at tl1/t2 (track gain), outside any range",
    );
}

#[test]
fn unchanged_except_range_needs_gain_listed() {
    let s = setup(&base());
    let p = pred(
        json!({"type": "unchangedExcept", "kinds": ["clip"], "range": range(4_000_000, 6_000_000)}),
    );
    let err = check(&p, &with_setup(&base(), &s)).unwrap_err();
    assert!(err.contains("`range` confines `gain`"), "{err}");
}

/// `base` with its timeline at 1920×1080 (`new_project` makes 1080×1920).
fn wide_base() -> Project {
    apply(
        &base(),
        vec![
            json!({"op": "timeline.set", "timeline": "tl1", "path": "resolution", "value": [1920.0, 1080.0]}),
        ],
    )
}

/// `orig` with a 9:16 timeline `Vertical` holding one clip.
fn with_vertical(orig: &Project) -> Project {
    apply(
        orig,
        vec![
            json!({"op": "timeline.add", "id": "$tv", "name": "Vertical", "rate": "30",
                "resolution": {"width": 1080, "height": 1920}}),
            json!({"op": "track.add", "id": "$tvv", "timeline": "$tv", "kind": "video"}),
            clip("$tvv", "0", "a1", "0", "4"),
        ],
    )
}

#[test]
fn unchanged_except_timeline_added_refuses_an_in_place_format_change() {
    let orig = wide_base();
    let s = setup(&orig);
    let in_place = apply(
        &orig,
        vec![
            json!({"op": "timeline.set", "timeline": "tl1", "path": "resolution", "value": [1080.0, 1920.0]}),
        ],
    );
    fails(
        judge(&unchanged(&["timelineAdded"]), &with_setup(&in_place, &s)),
        "timeline changed at tl1",
    );
    passes(judge(&unchanged(&["timeline"]), &with_setup(&in_place, &s)));
    // A new timeline is `timelineAdded`, not `timeline`.
    let added = with_vertical(&orig);
    passes(judge(
        &unchanged(&["timelineAdded"]),
        &with_setup(&added, &s),
    ));
    fails(
        judge(&unchanged(&["timeline"]), &with_setup(&added, &s)),
        "timelineAdded changed at tl2 (added)",
    );
}

#[test]
fn added_timeline_selector_names_the_new_timeline() {
    let orig = wide_base();
    let s = setup(&orig);
    let p = with_vertical(&orig);
    let fmt =
        json!({"type": "timelineFormat", "timeline": "@added", "width": 1080, "height": 1920});
    let count =
        json!({"type": "itemCount", "kind": "clip", "timeline": "@added", "op": "eq", "n": 1});
    passes(judge(&pred(fmt.clone()), &with_setup(&p, &s)));
    passes(judge(&pred(count.clone()), &with_setup(&p, &s)));
    // The original is still the main timeline.
    fails(
        judge(
            &pred(json!({"type": "timelineFormat", "width": 1080, "height": 1920})),
            &with_setup(&p, &s),
        ),
        "is 1920×1080",
    );
    // No timeline added, two added, and no setup to tell.
    fails(
        judge(&pred(fmt.clone()), &with_setup(&orig, &s)),
        "no timeline was added since setup",
    );
    let two = apply(
        &p,
        vec![
            json!({"op": "timeline.add", "id": "$tw", "name": "Square", "rate": "30",
            "resolution": {"width": 1080, "height": 1080}}),
        ],
    );
    fails(
        judge(&pred(fmt.clone()), &with_setup(&two, &s)),
        "2 timelines were added since setup",
    );
    fails(judge(&pred(count), &Inputs::snapshot(&p)), "setup.json");
}

#[test]
fn unchanged_except_catches_unrelated_edit() {
    let s = setup(&base());
    // The wanted gain change, plus a trim of a video clip and a dissolve nobody asked for.
    let p = apply(
        &muted_range(),
        vec![
            json!({"op": "item.trim", "item": "c3", "edge": "end", "delta": "-1", "mode": "ripple", "alone": false}),
            dissolve(["c1", "c2"], "2/5"),
        ],
    );
    fails(
        judge(&unchanged(&["gain"]), &with_setup(&p, &s)),
        "changes outside gain since setup: transition changed at tl1/t1; clip changed at tl1/t1",
    );
    // A split alone changes nothing.
    let split = apply(
        &base(),
        vec![json!({"op": "item.split", "item": "c2", "offset": "1", "id": "$q"})],
    );
    passes(judge(&unchanged(&[]), &with_setup(&split, &s)));
}

fn history(records: Value) -> HistoryInput {
    serde_json::from_value(
        json!({"branch": "session", "head": 9, "records": records, "next": null}),
    )
    .unwrap()
}

/// `fin log --json` records, newest first, with the summary fields `fin` prints.
fn rec(rev: u64, tx: &str, kind: &str, extra: Value) -> Value {
    let mut v = json!({"rev": rev, "txId": tx, "kind": kind, "author": "agent:s1",
        "branch": "session", "ops": 1, "changes": 1});
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

/// A setup of three transactions, `tx-bad` (labelled `bad`) followed by two good ones.
fn setup_txs(p: &Project) -> SetupInput {
    serde_json::from_value(json!({
        "snapshot": p, "labels": {"bad": "tx-bad"}, "txIds": ["tx-bad", "tx-good", "tx-good2"],
    }))
    .unwrap()
}

fn only_undone(p: &Project, s: &SetupInput, h: &HistoryInput) -> (bool, String) {
    let inputs = Inputs {
        setup: Some(s),
        history: Some(h),
        ..Inputs::snapshot(p)
    };
    judge(
        &pred(json!({"type": "onlyUndone", "label": "bad"})),
        &inputs,
    )
}

#[test]
fn only_undone_pass_and_fail() {
    let p = base();
    let s = setup_txs(&p);
    let undone = history(json!([
        rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]})),
        rec(3, "e1", "edit", json!({}))
    ]));
    passes(only_undone(&p, &s, &undone));
    let none = history(json!([rec(3, "e1", "edit", json!({}))]));
    fails(only_undone(&p, &s, &none), "\"bad\" (tx-bad) is not undone");
    // Undone, then redone, is not undone.
    let redone = history(json!([
        rec(5, "r1", "redo", json!({"redoes": "u1"})),
        rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]})),
    ]));
    fails(only_undone(&p, &s, &redone), "is not undone");
}

#[test]
fn only_undone_fails_on_a_second_undo() {
    let p = base();
    let s = setup_txs(&p);
    let h = history(json!([
        rec(5, "u2", "undo", json!({"undoes": ["tx-good"]})),
        rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]})),
    ]));
    fails(
        only_undone(&p, &s, &h),
        "\"bad\" (tx-bad) is undone; also undone: tx-good",
    );
}

#[test]
fn only_undone_passes_a_self_corrected_session() {
    let p = base();
    let s = setup_txs(&p);
    // Undo `bad`, make a wrong edit, undo that edit: only setup's units count.
    let h = history(json!([
        rec(6, "u2", "undo", json!({"undoes": ["e2"]})),
        rec(5, "e2", "edit", json!({})),
        rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]})),
    ]));
    passes(only_undone(&p, &s, &h));
}

#[test]
fn only_undone_fails_when_a_good_setup_edit_is_undone() {
    let p = base();
    let s = setup_txs(&p);
    // The session's own edit first, then a linear undo of three units, two of them setup's.
    let h = history(json!([
        rec(
            5,
            "u1",
            "undo",
            json!({"undoes": ["e1", "tx-good2", "tx-bad"]})
        ),
        rec(4, "e1", "edit", json!({})),
    ]));
    fails(
        only_undone(&p, &s, &h),
        "\"bad\" (tx-bad) is undone; also undone: tx-good2",
    );
    // A unit no record names (a revert's merge group) is never taken for the session's own.
    let h = history(json!([
        rec(5, "v1", "revert", json!({"reverts": "g7"})),
        rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]})),
    ]));
    fails(only_undone(&p, &s, &h), "also undone: merge group g7");
    // Without the setup's txIds the units at the setup head are unknown: fail closed.
    let bare = setup(&p);
    let h = history(json!([rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]}))]));
    fails(only_undone(&p, &bare, &h), "txIds");
}

#[test]
fn captions_on_a_muted_track_do_not_show() {
    // Both blocks of `captioned` sit on C1 (t3); muting it hides them.
    let p = apply(
        &captioned(),
        vec![json!({"op": "track.set", "track": "t3", "path": "mute", "value": true})],
    );
    fails(
        on(
            &p,
            json!({"type": "captionCoverage", "range": range(0, 4_000_000), "min": 0.5}),
        ),
        "captions cover 0.0 % of 0.000s–4.000s (0 block(s))",
    );
    fails(
        on(
            &p,
            json!({"type": "captionText", "range": range(0, 4_000_000), "text": "one two"}),
        ),
        "0 caption block(s) in 0.000s–4.000s read \"\"",
    );
    let none = layouts(json!({}));
    passes(judge(
        &pred(json!({"type": "noOverflow"})),
        &with_layouts(&p, &none),
    ));
}

#[test]
fn missing_input_fails_its_predicates() {
    let p = captioned();
    let bare = Inputs::snapshot(&p);
    let cases = [
        (json!({"type": "wordsKept", "quote": "hello"}), "words.json"),
        (
            json!({"type": "wordsDropped", "quote": "hello"}),
            "words.json",
        ),
        (json!({"type": "noFiller"}), "words.json"),
        (
            json!({"type": "speakerKept", "speaker": "A", "minKept": 0.9, "maxOthers": 0.1}),
            "words.json",
        ),
        (json!({"type": "noOverflow"}), "layouts.json"),
        (
            json!({"type": "unchangedExcept", "kinds": []}),
            "setup.json",
        ),
        (json!({"type": "onlyUndone", "label": "bad"}), "setup.json"),
    ];
    for (v, file) in cases {
        fails(judge(&pred(v), &bare), file);
    }
    // With the setup but no history, onlyUndone names the history.
    let s = setup(&p);
    fails(
        judge(
            &pred(json!({"type": "onlyUndone", "label": "bad"})),
            &with_setup(&p, &s),
        ),
        "history.json",
    );
}

#[test]
fn checks_never_mutate() {
    let p = muted_range();
    let before = serde_json::to_string(&p).unwrap();
    let s = setup(&base());
    let w = words();
    let l = layouts(json!({}));
    let h = history(json!([rec(4, "u1", "undo", json!({"undoes": ["tx-bad"]}))]));
    let inputs = Inputs {
        snapshot: &p,
        setup: Some(&s),
        words: Some(&w),
        layouts: Some(&l),
        history: Some(&h),
        replays: None,
    };
    let preds = [
        json!({"type": "itemCount", "kind": "clip", "op": "ge", "n": 1}),
        json!({"type": "itemAt", "kind": "clip", "range": range(0, 4_000_000), "tolFrames": 0}),
        json!({"type": "duration", "targetUs": 12_000_000}),
        json!({"type": "timelineFormat", "width": 1080, "height": 1920}),
        json!({"type": "transitionAll", "kind": "crossfade", "durationFrames": 12}),
        json!({"type": "captionCoverage", "range": range(0, 1_000_000), "min": 0.5}),
        json!({"type": "captionText", "range": range(0, 1_000_000), "text": ""}),
        json!({"type": "textEquals", "selector": "clip@1s", "text": ""}),
        json!({"type": "gainBelow", "track": "A1", "range": range(4_000_000, 6_000_000), "db": -60.0}),
        json!({"type": "wordsKept", "quote": "goodbye"}),
        json!({"type": "wordsDropped", "quote": "goodbye"}),
        json!({"type": "noFiller"}),
        json!({"type": "speakerKept", "speaker": "A", "minKept": 0.5, "maxOthers": 0.5}),
        json!({"type": "noOverflow"}),
        json!({"type": "unchangedExcept", "kinds": ["gain"]}),
        json!({"type": "onlyUndone", "label": "bad"}),
    ];
    let checks: Vec<Check> = preds
        .into_iter()
        .enumerate()
        .map(|(i, v)| Check {
            id: format!("c{i}"),
            required: true,
            pred: pred(v),
        })
        .collect();
    let results = evaluate(&checks, &inputs).unwrap();
    assert_eq!(results.len(), 16);
    assert_eq!(serde_json::to_string(&p).unwrap(), before);
    assert_eq!(s.snapshot, base());
    assert_eq!(w, words());
}

#[test]
fn score_state_reports_success_and_word_f1() {
    let p = base();
    let w = words();
    let task: EvalTask = serde_json::from_value(json!({
        "v": 1, "id": "t", "title": "t", "kind": "speech", "catches": "x", "brief": "b",
        "fixtures": [], "setup": [], "mode": "edit", "role": "editor", "budget": {},
        "checks": [
            {"id": "kept", "required": true, "pred": {"type": "wordsKept", "quote": "hello world", "occurrence": 1}},
            {"id": "info", "required": false, "pred": {"type": "wordsKept", "quote": "goodbye"}},
        ],
        "oracle": [],
    }))
    .unwrap();
    let reference: Reference =
        serde_json::from_value(json!({"keep": [{"asset": "a2", "ranges": [[1000000, 2000000]]}]}))
            .unwrap();
    let score = score_state(&task, &with_words(&p, &w), Some(&reference)).unwrap();
    assert!(score.success, "{score:?}");
    assert!(!score.checks[1].pass);
    let f1 = score.word_f1.unwrap();
    // Kept: w1, w2, w3 (the filler); wanted: w1, w2.
    assert_eq!((f1.precision, f1.recall), (2.0 / 3.0, 1.0));
    let err: CheckError = score_state(
        &EvalTask {
            checks: vec![Check {
                id: "amb".into(),
                required: true,
                pred: pred(json!({"type": "wordsKept", "quote": "hello"})),
            }],
            ..task
        },
        &with_words(&p, &w),
        None,
    )
    .unwrap_err();
    assert_eq!(err.check, "amb");
}
