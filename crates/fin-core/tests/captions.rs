//! Caption blocks, SRT, text alignment, presets and safe zones (plan 4C Task 18), and the
//! `caption import` builder (`compose::caption_import`, Decision 17).

use crate::common;

use common::*;
use fin_core::captions::presets::{preset, presets, safe_zones};
use fin_core::captions::{
    BlockDraft, SafeZone, align_text, area_box, blocks, frozen_v1, parse_srt, safe_box,
};
use fin_core::compose::caption_import;
use fin_core::params::{ScopeOf, check_range, check_shape, find, get_style};
use fin_core::{CaptionStyle, ItemBody, Op, Rational, Resolution, Track, TrackKind, Word};

fn w(text: &str, start: &str, end: &str) -> Word {
    Word {
        text: text.into(),
        start: r(start),
        end: r(end),
    }
}

fn texts(b: &BlockDraft) -> Vec<&str> {
    b.words.iter().map(|w| w.text.as_str()).collect()
}

fn style(max_chars: u32, max_lines: u32, gap: &str, max_duration: Option<&str>) -> CaptionStyle {
    CaptionStyle {
        max_chars,
        max_lines,
        gap: r(gap),
        max_duration: max_duration.map(r),
        ..CaptionStyle::default()
    }
}

#[test]
fn blocks_split_on_gap_chars_lines_duration() {
    // A pause of 1 s (≥ gap 1/2) starts a new block; block times are absolute, word times
    // relative to the block.
    let words = [
        w("one", "0", "1/2"),
        w("two", "1/2", "1"),
        w("three", "2", "5/2"),
    ];
    let got = blocks(&words, &style(32, 2, "1/2", None)).unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].start, got[0].end), (r("0"), r("1")));
    assert_eq!(texts(&got[0]), ["one", "two"]);
    assert_eq!((got[1].start, got[1].end), (r("2"), r("5/2")));
    assert_eq!(got[1].words[0], w("three", "0", "1/2"));
    // A gap of 0 never splits.
    assert_eq!(blocks(&words, &style(32, 2, "0", None)).unwrap().len(), 1);
    // Lines of at most 7 characters, at most 2 lines: "aa bb" "cc dd" | "ee".
    let words: Vec<Word> = ["aa", "bb", "cc", "dd", "ee"]
        .iter()
        .enumerate()
        .map(|(i, t)| w(t, &i.to_string(), &(i + 1).to_string()))
        .collect();
    let got = blocks(&words, &style(7, 2, "0", None)).unwrap();
    let got: Vec<Vec<&str>> = got.iter().map(texts).collect();
    assert_eq!(got, [vec!["aa", "bb", "cc", "dd"], vec!["ee"]]);
    // One line each.
    let got = blocks(&words, &style(5, 1, "0", None)).unwrap();
    let got: Vec<Vec<&str>> = got.iter().map(texts).collect();
    assert_eq!(got, [vec!["aa", "bb"], vec!["cc", "dd"], vec!["ee"]]);
    // Characters are Unicode scalar values, not bytes: "привет" is 6.
    let words = [w("привет", "0", "1"), w("мир", "1", "2")];
    assert_eq!(blocks(&words, &style(10, 1, "0", None)).unwrap().len(), 1);
    // A word longer than a line gets a line of its own (it overflows; measurement says so).
    let words = [w("supercalifragilistic", "0", "1"), w("x", "1", "2")];
    let got = blocks(&words, &style(5, 1, "0", None)).unwrap();
    assert_eq!(
        got.iter().map(texts).collect::<Vec<_>>(),
        [vec!["supercalifragilistic"], vec!["x"]]
    );
    // maxDuration: a block never spans more (a single word may).
    let words: Vec<Word> = (0..5)
        .map(|i| w("w", &i.to_string(), &(i + 1).to_string()))
        .collect();
    let got = blocks(&words, &style(100, 5, "0", Some("2"))).unwrap();
    assert_eq!(
        got.iter().map(|b| (b.start, b.end)).collect::<Vec<_>>(),
        [(r("0"), r("2")), (r("2"), r("4")), (r("4"), r("5"))]
    );
    assert!(blocks(&[], &style(32, 2, "1/2", None)).unwrap().is_empty());
}

#[test]
fn srt_parses_and_distributes() {
    let frame = r("1/30");
    let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:03,000\r\nHello <i>big</i>\r\nworld\r\n\r\n\
               2\n00:00:04.500 --> 00:00:05,500\n{\\an8}Bye\n\n";
    let got = parse_srt(srt, frame).unwrap();
    // "Hello big world" over 2 s by characters (5 + 3 + 5 = 13), on the millisecond grid.
    assert_eq!(
        got.words,
        [
            w("Hello", "1", "1769/1000"),
            w("big", "1769/1000", "2231/1000"),
            w("world", "2231/1000", "3"),
            w("Bye", "9/2", "11/2"),
        ]
    );
    assert!(got.warnings.is_empty());
    // A cue whose text is only tags is dropped with a warning; hours count.
    let got = parse_srt(
        "1\n01:00:00,000 --> 01:00:01,000\n<b></b>\n\n2\n01:00:02,000 --> 01:00:03,000\nx\n",
        frame,
    )
    .unwrap();
    assert_eq!(got.words, [w("x", "3602", "3603")]);
    assert_eq!(codes(&got), [("SRT_EMPTY_CUE", 2)]);
    assert!(parse_srt("", frame).unwrap().words.is_empty());
}

fn codes(srt: &fin_core::captions::Srt) -> Vec<(&'static str, usize)> {
    srt.warnings.iter().map(|w| (w.code, w.line)).collect()
}

#[test]
fn srt_is_lenient_where_files_are_sloppy() {
    let frame = r("1/30");
    // Cues out of order are sorted; an overlapping cue ends where the next starts.
    let got = parse_srt(
        "2\n00:00:02,000 --> 00:00:04,000\nb\n\n1\n00:00:01,000 --> 00:00:03,000\na\n",
        frame,
    )
    .unwrap();
    assert_eq!(got.words, [w("a", "1", "2"), w("b", "2", "4")]);
    assert_eq!(codes(&got), [("SRT_OVERLAP_TRIMMED", 6)]);
    // 1 to 3 fraction digits, read as a decimal fraction.
    let got = parse_srt("00:00:01,5 --> 00:00:02,25\nhi\n", frame).unwrap();
    assert_eq!(got.words, [w("hi", "3/2", "9/4")]);
    // Only real tags are dropped: other angle brackets and braces are text.
    let got = parse_srt(
        "1\n00:00:00,000 --> 00:00:02,000\n<FONT color=\"red\">a</font> <u>b</u> 1<2 {note}\n",
        frame,
    )
    .unwrap();
    let texts: Vec<&str> = got.words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, ["a", "b", "1<2", "{note}"]);
    // A cue under a frame (here after its overlap trim) is dropped.
    let got = parse_srt(
        "1\n00:00:01,000 --> 00:00:02,000\na\n\n2\n00:00:01,010 --> 00:00:03,000\nb\n",
        frame,
    )
    .unwrap();
    assert_eq!(got.words, [w("b", "101/100", "3")]);
    assert_eq!(
        codes(&got),
        [("SRT_OVERLAP_TRIMMED", 2), ("SRT_SHORT_CUE", 2)]
    );
}

#[test]
fn srt_errors_name_the_line() {
    for (srt, line) in [
        ("1\n00:00:01,000 -> 00:00:02,000\nhi\n", 2),
        (
            "1\n00:00:01,000 --> 00:00:02,000\nhi\n\nx\n00:00:03,000 --> 00:00:04,000\nyo\n",
            5,
        ),
        ("1\n00:00:03,000 --> 00:00:02,000\nhi\n", 2),
        ("1\n00:00:01,000 --> 00:00:02,000\n", 2),
        ("1\n00:61:01,000 --> 00:62:02,000\nhi\n", 2),
        ("1\n00:00:01,0000 --> 00:00:02,000\nhi\n", 2),
        ("1\n00:00:01, --> 00:00:02,000\nhi\n", 2),
    ] {
        let e = parse_srt(srt, r("1/30")).unwrap_err();
        assert_eq!(e.code, "SRT_INVALID", "{srt:?}");
        assert_eq!(e.details["line"], line, "{srt:?}: {e:?}");
        assert!(e.fix.is_some());
    }
}

#[test]
fn align_keeps_matching_times() {
    let old = [
        w("Hello", "0", "1"),
        w("there", "1", "2"),
        w("world", "2", "3"),
    ];
    // Same words (case and punctuation aside) keep their times; the text is the new one.
    let got = align_text(&old, "hello, there World!").unwrap();
    assert_eq!(
        got,
        [
            w("hello,", "0", "1"),
            w("there", "1", "2"),
            w("World!", "2", "3"),
        ]
    );
    // A replaced word takes the old word's span.
    let got = align_text(&old, "Hello friend world").unwrap();
    assert_eq!(got[1], w("friend", "1", "2"));
    assert_eq!((got[0].start, got[2].end), (r("0"), r("3")));
    // A removed word leaves its span.
    let got = align_text(&old, "Hello world").unwrap();
    assert_eq!(got, [w("Hello", "0", "1"), w("world", "2", "3")]);
}

#[test]
fn align_distributes_by_chars() {
    let old = [w("a", "0", "1"), w("b", "3", "4")];
    // Two new words between the anchors share the gap [1, 3] by characters (1 : 3).
    let got = align_text(&old, "a x yyy b").unwrap();
    assert_eq!(got[1], w("x", "1", "3/2"));
    assert_eq!(got[2], w("yyy", "3/2", "3"));
    // No gap: the inserted word shares the previous anchor's span (1 : 2).
    let old = [w("ab", "0", "3"), w("c", "3", "4")];
    let got = align_text(&old, "ab d c").unwrap();
    assert_eq!(got, [w("ab", "0", "2"), w("d", "2", "3"), w("c", "3", "4")]);
    // At the start with no gap: the next anchor's span.
    let old = [w("ab", "0", "3")];
    let got = align_text(&old, "d ab").unwrap();
    assert_eq!(got, [w("d", "0", "1"), w("ab", "1", "3")]);
    // Nothing matches: the whole old span by characters.
    let old = [w("x", "1", "2"), w("y", "2", "4")];
    let got = align_text(&old, "aaa b").unwrap();
    assert_eq!(got, [w("aaa", "1", "13/4"), w("b", "13/4", "4")]);
    assert!(align_text(&old, "  ").unwrap().is_empty());
}

#[test]
fn align_rounds_shared_times_to_the_millisecond_grid() {
    let old = [w("a", "0", "1/3"), w("z", "1", "10/7")];
    let got = align_text(&old, "a bb ccc dddd z").unwrap();
    // The four new words split [1/3, 1] in 2 : 3 : 4 (bb, ccc, dddd), each boundary rounded to
    // the millisecond: 1/3 + 4/27 = 0.4814…, 1/3 + 10/27 = 0.7037…; the run keeps its ends.
    assert_eq!(got[1].start, r("1/3"));
    assert_eq!(got[1].end, r("481/1000"));
    assert_eq!(got[2].end, r("88/125"));
    assert_eq!(got[3].end, r("1"));
    assert_eq!(got[4], w("z", "1", "10/7"));
    for p in got.windows(2) {
        assert!(p[0].start <= p[0].end && p[0].end <= p[1].start, "{got:?}");
    }
    // A span under a millisecond a word stays ordered (empty words, the last at the end).
    let old = [w("a", "0", "1/2000")];
    let got = align_text(&old, "x y z").unwrap();
    assert_eq!(got.last().unwrap().end, r("1/2000"));
    for p in got.windows(2) {
        assert!(p[0].start <= p[0].end && p[0].end <= p[1].start, "{got:?}");
    }
    // Words are text split on whitespace: line breaks and tabs never reach a word.
    let got = align_text(&old, "a\nbb\tz").unwrap();
    assert_eq!(
        got.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
        ["a", "bb", "z"]
    );
    // Overflow is an error, not an empty list.
    let huge = [w("a", "0", &format!("{}", i64::MAX))];
    assert_eq!(align_text(&huge, "b cc").unwrap_err().code, "TIME_OVERFLOW");
}

/// The catalogue and the frozen v1 tables (arch D48) both hold valid presets and zones.
#[test]
fn presets_and_zones_are_valid() {
    check_tables(
        safe_zones(),
        presets(),
        &fin_core::captions::presets::default_style(),
    );
    check_tables(
        frozen_v1::zones(),
        frozen_v1::presets(),
        &frozen_v1::default_style(),
    );
    assert!(preset("preset:bold").is_some() && preset("bold").is_none());
    assert!(frozen_v1::preset("preset:bold").is_some() && frozen_v1::preset("bold").is_none());
    assert_eq!(CaptionStyle::default(), frozen_v1::default_style());
}

fn check_tables(zones: &[SafeZone], presets: &[CaptionStyle], base: &CaptionStyle) {
    let names: Vec<&str> = zones.iter().map(|z| z.name).collect();
    for want in ["tiktok", "reels", "shorts", "generic-9x16", "generic-16x9"] {
        assert!(names.contains(&want), "{names:?}");
    }
    for z in zones {
        assert!(
            z.left + z.right < z.width && z.top + z.bottom < z.height,
            "{z:?}"
        );
        assert!(!z.source.is_empty() && z.checked.len() == 10, "{z:?}");
    }
    assert!(!presets.is_empty());
    for s in std::iter::once(base).chain(presets) {
        if !s.id.is_empty() {
            assert!(s.id.starts_with("preset:") && !s.name.is_empty(), "{s:?}");
        }
        assert!(names.contains(&s.safe_zone.as_str()), "{s:?}");
        // Every value a preset holds passes its registry spec.
        for spec in fin_core::params::specs()
            .iter()
            .filter(|x| x.scope == fin_core::params::Scope::Style)
        {
            let found = find(&ScopeOf::Style, &spec.path).unwrap();
            if let Some(v) = get_style(s, &spec.path).unwrap() {
                check_shape(found, &spec.path, &v).unwrap();
                check_range(found, &spec.path, &v).unwrap();
            }
        }
    }
    // The box a caption may fill: the zone scaled to the timeline resolution.
    let tiktok = zones.iter().find(|z| z.name == "tiktok").unwrap();
    let [x, y, bw, bh] = safe_box(
        tiktok,
        fin_core::Resolution {
            width: 1080,
            height: 1920,
        },
    );
    let k = 1080.0 / f64::from(tiktok.width);
    assert_eq!(x, f64::from(tiktok.left) * k);
    assert_eq!(bw, 1080.0 - f64::from(tiktok.left + tiktok.right) * k);
    assert!(y > 0.0 && bh > 0.0 && y + bh < 1920.0);
}

#[test]
fn caption_import_inserts_one_item_per_block() {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    let words = parse_srt(
        "1\n00:00:00,000 --> 00:00:01,000\nHi there\n\n2\n00:00:02,000 --> 00:00:03,000\nBye\n",
        r("1/30"),
    )
    .unwrap()
    .words;
    let c = caption_import(&p, "t3", secs(10), &words, "preset:bold").unwrap();
    // The preset's copy (#316), then one insert per block, naming the copy.
    assert_eq!(c.ops.len(), 3);
    assert_eq!(c.ops[0].name(), "style.add");
    assert_eq!(c.echo["blocks"], 2);
    assert_eq!(c.echo["style"], "$copy");
    let Op::ItemInsert(first) = &c.ops[1] else {
        panic!("{:?}", c.ops[1]);
    };
    assert_eq!((first.at, first.duration), (secs(10), secs(1)));
    let ItemBody::Caption { block } = &first.body else {
        panic!();
    };
    assert_eq!(block.style, "$copy");
    // 2/7 s on the millisecond grid.
    assert_eq!(block.words[1].start, r("143/500"));
    let a = apply(&p, c.ops);
    assert_eq!(
        starts(&a.project, 2),
        [("cap1".into(), secs(10)), ("cap2".into(), secs(12))]
    );
    // An unknown style is NOT_FOUND; a style is read off the project.
    assert_eq!(
        caption_import(&p, "t3", secs(0), &words, "st9")
            .unwrap_err()
            .code,
        "NOT_FOUND"
    );
    assert_eq!(
        caption_import(&p, "t3", secs(0), &[], "preset:bold")
            .unwrap()
            .ops
            .len(),
        0
    );
    let _ = Rational::zero();
}

/// Review #42: a block whose times cannot be made relative to its start used to be dropped
/// (`filter_map`), so an import returned `Ok` with only the other words.
#[test]
fn block_time_overflow_fails_the_import() {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    let words = [
        w(
            "huge",
            "1/9223372036854775807",
            "9223372036854775807/9223372036854775806",
        ),
        w("plain", "2", "3"),
    ];
    assert_eq!(
        blocks(&words, &style(32, 2, "0", None)).unwrap_err().code,
        "TIME_OVERFLOW"
    );
    let err = caption_import(&p, "t3", secs(0), &words, "preset:bold").unwrap_err();
    assert_eq!(err.code, "TIME_OVERFLOW", "{err:?}");
    // The ordinary word alone still imports.
    assert_eq!(
        caption_import(&p, "t3", secs(0), &words[1..], "preset:bold")
            .unwrap()
            .ops
            .len(),
        2
    );
}

/// #316 (arch D48): a zone copied as an area (`SafeZone::area`) lays out bit for bit as the
/// named zone, for every catalogue zone and three resolutions (one not a multiple of any
/// reference size), and keeps the name as provenance.
#[test]
fn copied_area_equals_the_named_zone_bit_for_bit() {
    let resolutions = [(1080, 1920), (1920, 1080), (1279, 719)];
    for z in safe_zones() {
        let area = z.area();
        assert_eq!(area.zone.as_deref(), Some(z.name));
        assert_eq!(area.check(), Ok(()), "{}", z.name);
        for (width, height) in resolutions {
            let res = Resolution { width, height };
            let named = safe_box(z, res).map(f64::to_bits);
            let copied = area_box(&area, res).map(f64::to_bits);
            assert_eq!(named, copied, "{} at {width}x{height}", z.name);
        }
    }
}
