//! Builders over transcripts (plan 8C Decision 22): captions made from a transcript
//! ([`captions_from_transcript`]) and their resync ([`caption_resync`]). Pure: `fin` reads the
//! artifacts with `analysis.get` and commits what these build.
//!
//! A transcript's times are whole milliseconds of **source** time; a clip shows the words whose
//! midpoint lies in its source range ([`words_within`]). A source time `s` lands on the
//! timeline at `start + (s − sourceIn) / speed`, exactly ([`Rational`]).

use serde_json::{Value, json};

use crate::analysis::{
    ArtifactRef, SourceRange, Span, TWord, Transcript, WordRange, check_range, clip_span, echo,
    normalise, words_within,
};
use crate::captions::{is_shown, shown_words};
use crate::compose::{Composed, caption_import};
use crate::error::CoreError;
use crate::model::{CaptionSource, Item, ItemBody, Project, Word};
use crate::ops::util::{caption_at, item_index, track_index};
use crate::ops::{CaptionSetWords, Op};
use crate::time::{Rational, frame_duration, overflow};

/// A clip's `sourceIn` and `speed` (`INVALID_OP` for another kind, as [`clip_span`]).
pub(crate) fn clip_map(item: &Item) -> Result<(Rational, Rational), CoreError> {
    clip_span(item)?;
    match &item.body {
        ItemBody::Clip {
            source_in, speed, ..
        } => Ok((*source_in, *speed)),
        _ => unreachable!("clip_span accepts clips only"),
    }
}

/// `ms` milliseconds as seconds.
pub(crate) fn secs_of_ms(ms: u64) -> Result<Rational, CoreError> {
    Rational::new(i64::try_from(ms).map_err(|_| overflow())?, 1000)
}

/// Source time `ms` relative to the clip's start on the timeline: `(ms − sourceIn) / speed`.
pub(crate) fn clip_relative(item: &Item, ms: u64) -> Result<Rational, CoreError> {
    let (source_in, speed) = clip_map(item)?;
    secs_of_ms(ms)?.checked_sub(source_in)?.checked_div(speed)
}

/// Ops importing words `words` of `t` (artifact `art`) that clip `clip` shows as captions of
/// `style` on `track` (as [`caption_import`] does, `$cap<n>` from 1). `words: None` takes
/// every word the clip shows; a range is checked against them first ([`check_range`]:
/// `WORD_RANGE_INVALID {reason: outsideClip}` for one the clip does not show). Each word's
/// times map through the clip's `sourceIn` and `speed`, held inside the clip (a word its edge
/// cuts keeps its visible part); each block's `source` is `{artifact, wordRange}`, the
/// transcript words it holds (`[first, end)`). `echo` is the import's
/// `{mode, style, blocks}` with `artifact` and `words` (the range's [`echo`]; `null` when the
/// clip shows no word, and then no ops).
pub fn captions_from_transcript(
    project: &Project,
    clip: &str,
    t: &Transcript,
    art: &ArtifactRef,
    words: Option<WordRange>,
    track: &str,
    style: &str,
) -> Result<Composed, CoreError> {
    let run = || -> Result<Composed, CoreError> {
        let (ti, i) = item_index(project, clip)?;
        let item = &ti.get(project).items[i];
        let window = clip_span(item)?;
        let range = match words {
            Some(r) => {
                check_range(t, Some(window), r)?;
                Some(r)
            }
            None => words_within(t, window),
        };
        let Some(range) = range else {
            return Ok(Composed {
                ops: Vec::new(),
                echo: json!({ "mode": "overwrite", "style": style, "blocks": 0,
                              "artifact": art.to_string(), "words": Value::Null }),
            });
        };
        let picked = &t.words[range.first as usize..=range.last as usize];
        let held = |x: Rational| x.clamp(Rational::zero(), item.duration);
        let mapped = picked
            .iter()
            .map(|w| {
                Ok(Word {
                    text: w.text.clone(),
                    start: held(clip_relative(item, w.start_ms)?),
                    end: held(clip_relative(item, w.end_ms)?),
                })
            })
            .collect::<Result<Vec<_>, CoreError>>()?;
        let mut composed = caption_import(project, track, item.start, &mapped, style)?;
        let mut next = range.first;
        for op in &mut composed.ops {
            if let Op::ItemInsert(ins) = op
                && let ItemBody::Caption { block } = &mut ins.body
            {
                let n = u32::try_from(block.words.len()).map_err(|_| overflow())?;
                block.source = Some(CaptionSource {
                    artifact: art.to_string(),
                    word_range: [next, next + n],
                });
                next += n;
            }
        }
        let ta = track_index(project, track)?;
        let rate = project.timelines[ta.timeline].rate;
        let taken: Vec<Rational> = ta.get(project).items.iter().map(|i| i.start).collect();
        fit_blocks(&mut composed.ops, frame_duration(rate)?, &taken)?;
        let blocks = composed
            .ops
            .iter()
            .filter(|o| matches!(o, Op::ItemInsert(_)))
            .count();
        composed.echo["blocks"] = json!(blocks);
        composed.echo["artifact"] = json!(art.to_string());
        composed.echo["words"] = json!(echo(t, range, Some(item))?);
        Ok(composed)
    };
    run().map_err(|e| crate::apply::hint_not_found(e, project))
}

/// The caption inserts' `(at, duration)`, by op index.
fn inserts(ops: &[Op]) -> Vec<(usize, Rational, Rational)> {
    ops.iter()
        .enumerate()
        .filter_map(|(i, o)| match o {
            Op::ItemInsert(ins) => Some((i, ins.at, ins.duration)),
            _ => None,
        })
        .collect()
}

/// The caption block of insert `op`, mutably.
fn block_of(op: &mut Op) -> Option<(&mut Rational, &mut crate::model::CaptionBlock)> {
    match op {
        Op::ItemInsert(ins) => match &mut ins.body {
            ItemBody::Caption { block } => Some((&mut ins.duration, block)),
            _ => None,
        },
        _ => None,
    }
}

/// Makes every block at least a frame long (review S6), so one short word never fails the
/// whole import: a block shorter than a frame grows to a frame when that ends by the next
/// block's start and by the next item already on the track (`taken`: their starts); else it
/// joins the block before it (the first block: the one after it), whose words and source
/// range it extends. A lone block with no room is left for the insert to refuse. The inserts
/// are numbered `$cap<n>` again.
fn fit_blocks(ops: &mut Vec<Op>, frame: Rational, taken: &[Rational]) -> Result<(), CoreError> {
    while let Some(pos) = inserts(ops).iter().position(|x| x.2 < frame) {
        let caps = inserts(ops);
        let (i, at, len) = caps[pos];
        // Free room: up to the next block and the next item already on the track (an item
        // the block itself covers is the import's to carve).
        let block_end = at.checked_add(len)?;
        let grown = at.checked_add(frame)?;
        let room = caps.get(pos + 1).is_none_or(|next| grown <= next.1)
            && taken.iter().all(|s| *s < block_end || grown <= *s);
        if !room && caps.len() == 1 {
            break; // no neighbour to join: the insert refuses it
        }
        if room {
            if let Some((d, _)) = block_of(&mut ops[i]) {
                *d = frame;
            }
            continue;
        }
        let (into, from) = if pos > 0 {
            (caps[pos - 1], caps[pos])
        } else {
            (caps[pos], caps[pos + 1])
        };
        let later = ops.remove(from.0);
        let Op::ItemInsert(later) = later else {
            unreachable!("inserts lists item inserts")
        };
        let ItemBody::Caption { block: lb } = later.body else {
            unreachable!("captions_from_transcript inserts captions")
        };
        let shift = from.1.checked_sub(into.1)?;
        let end = from.1.checked_add(from.2)?.checked_sub(into.1)?;
        if let Some((d, b)) = block_of(&mut ops[into.0]) {
            *d = (*d).max(end);
            for w in lb.words {
                b.words.push(Word {
                    start: w.start.checked_add(shift)?,
                    end: w.end.checked_add(shift)?,
                    ..w
                });
            }
            if let (Some(s), Some(l)) = (&mut b.source, lb.source) {
                s.word_range[1] = l.word_range[1];
            }
        }
    }
    let mut n = 0;
    for op in ops.iter_mut() {
        if let Op::ItemInsert(ins) = op {
            n += 1;
            ins.id = format!("$cap{n}");
        }
    }
    Ok(())
}

/// `ARTIFACT_STALE {artifact, current}`: the caption cites an artifact the resync was not
/// given.
fn stale(cited: &str, current: &ArtifactRef) -> CoreError {
    CoreError::new(
        "ARTIFACT_STALE",
        format!("the caption cites {cited}, which is not the current transcript {current} and was not given"),
    )
    .with_details(json!({ "artifact": cited, "current": current.to_string() }))
    .with_fix("re-create the captions with fin caption import --from-transcript")
}

fn remap_refused(reason: &str, old: WordRange, span: Span, current: &ArtifactRef) -> CoreError {
    let what = if reason == "remapEmpty" {
        "holds no word"
    } else {
        "cuts a word"
    };
    CoreError::new(
        "WORD_RANGE_INVALID",
        format!(
            "{old}'s source span {}..{} ms {what} of the current transcript {current}",
            span.start_ms, span.end_ms
        ),
    )
    .with_details(json!({ "reason": reason, "words": old.to_string(),
                          "sourceMs": [span.start_ms, span.end_ms],
                          "current": current.to_string() }))
    .with_fix("re-create the captions with fin caption import --from-transcript")
}

/// Whether `edge` (ms) lies inside the middle half of `w`: at least a quarter of the word on
/// each side, so neither side owns it.
fn cuts(w: &TWord, edge: u64) -> bool {
    let (s, e, x) = (
        u128::from(w.start_ms),
        u128::from(w.end_ms),
        u128::from(edge),
    );
    4 * x > 3 * s + e && 4 * x < s + 3 * e
}

/// The words of `current` an old source span holds: those whose midpoint lies in it
/// ([`words_within`]). No word is `remapEmpty`; a word the span's edge cuts in its middle half
/// ([`cuts`]) is `remapAmbiguous`.
fn remap(
    current: &Transcript,
    current_ref: &ArtifactRef,
    old: WordRange,
    span: Span,
) -> Result<WordRange, CoreError> {
    if current
        .words
        .iter()
        .any(|w| cuts(w, span.start_ms) || cuts(w, span.end_ms))
    {
        return Err(remap_refused("remapAmbiguous", old, span, current_ref));
    }
    words_within(current, SourceRange::from_ms(span)?)
        .ok_or_else(|| remap_refused("remapEmpty", old, span, current_ref))
}

/// The ops re-deriving caption `item`'s words from a transcript (Decision 22). The caption's
/// `source` names the artifact and the words (`[first, end)`) it came from:
/// - **the same artifact** as `current_ref`: its words are `current`'s words of that range;
/// - **another** (a newer model or recipe): word indices do not carry across transcripts, so
///   the range is remapped by time: `original` (which must be the cited artifact, else
///   `ARTIFACT_STALE {artifact, current}`) gives the old range's source span, and the new range
///   is `current`'s words whose midpoints fall in it ([`remap`]: `WORD_RANGE_INVALID
///   {reason: remapEmpty | remapAmbiguous}`).
///
/// No source is `INVALID_OP`; a source that is not an artifact ref is `ARTIFACT_STALE`. Times
/// map through the line from the old range's source span to the caption's word span (its first
/// word's start to its last word's end, which a trim moves with the words): exact when the
/// caption was made from the transcript. Words the caption would not show are left out (the
/// source range narrows to those shown; none is `remapEmpty`), the rest held inside the
/// caption. The op is one `caption.setWords` with the new words and `source {current_ref,
/// range}`; when that changes nothing there is no op and `echo.outcome` is `noop` (owner
/// question 8 (a)). `echo` is `{item, artifact, from, remapped, words, outcome?}`, `words` the
/// new range's [`echo`].
pub fn caption_resync(
    project: &Project,
    item: &str,
    current: &Transcript,
    current_ref: &ArtifactRef,
    original: Option<(&ArtifactRef, &Transcript)>,
) -> Result<Composed, CoreError> {
    let run = || -> Result<Composed, CoreError> {
        let (ti, i) = caption_at(project, item)?;
        let it = &ti.get(project).items[i];
        let ItemBody::Caption { block } = &it.body else {
            unreachable!("caption_at finds captions only");
        };
        let Some(src) = &block.source else {
            return Err(CoreError::new(
                "INVALID_OP",
                format!("caption {item} has no transcript source"),
            )
            .with_details(json!({ "item": item }))
            .with_fix("re-create the captions with fin caption import --from-transcript"));
        };
        let cited =
            ArtifactRef::parse(&src.artifact).map_err(|_| stale(&src.artifact, current_ref))?;
        let remapped = cited != *current_ref;
        let from = match original {
            _ if !remapped => current,
            Some((r, t)) if *r == cited => t,
            _ => return Err(stale(&src.artifact, current_ref)),
        };
        let [first, end] = src.word_range;
        // An empty range cites no word to time the caption by.
        if end <= first {
            return Err(words_changed(item, src, current_ref, block.words.len()));
        }
        let old = WordRange {
            first,
            last: end - 1,
        };
        check_range(from, None, old)?;
        let cited_words = &from.words[first as usize..end as usize];
        // A caption whose words no longer stand for its source range (re-review 4): its
        // source's words still there, in order, beside words of other content (a merge with a
        // typed caption or one of another source). Timing it by the source would drop or
        // stretch words: `ARTIFACT_STALE {reason: wordsChanged}`. Retyped words (a missed word
        // added, a typo split) keep the source's span and are timed by it.
        if foreign(cited_words, &block.words) {
            return Err(words_changed(item, src, current_ref, block.words.len()));
        }
        let one_to_one = block.words.len() == cited_words.len()
            && cited_words
                .iter()
                .zip(&block.words)
                .all(|(a, b)| a.text == b.text);
        let range = if remapped {
            let span = Span {
                start_ms: from.words[first as usize].start_ms,
                end_ms: from.words[old.last as usize].end_ms,
            };
            remap(current, current_ref, old, span)?
        } else {
            old
        };
        let noop = |range: WordRange| -> Result<Composed, CoreError> {
            Ok(Composed {
                ops: Vec::new(),
                echo: json!({ "item": item, "artifact": current_ref.to_string(),
                              "from": src.artifact, "remapped": remapped,
                              "words": echo(current, range, None)?, "outcome": "noop" }),
            })
        };
        let shown = shown_words(&block.words, it.duration);
        if shown.is_empty() {
            return Err(crate::analysis::range_invalid(
                "remapEmpty",
                format!("caption {item} shows none of the words of {old}"),
                json!({ "words": old.to_string(), "remapped": remapped,
                        "current": current_ref.to_string() }),
            )
            .with_fix("extend the caption over its words, or re-create the captions with fin caption import --from-transcript"));
        }
        // Untouched words: the source's words, one each, timed on a line from the source
        // (whatever the import or a trim held inside the caption). Of the current artifact
        // they are what a resync would write (review S3); retimed words are not untouched
        // (re-review 3).
        let found = if one_to_one {
            exact_line(from, old, &block.words)?
        } else {
            None
        };
        if found.is_some() && !remapped {
            return noop(old);
        }
        let line = match found {
            Some(line) => line,
            None => span_line(from, old, &block.words)?,
        };
        let Some((range, words)) = timed(line, current, range, it.duration)? else {
            return Err(crate::analysis::range_invalid(
                "remapEmpty",
                format!("caption {item} shows none of the words of {old}"),
                json!({ "words": old.to_string(), "remapped": remapped,
                        "current": current_ref.to_string() }),
            )
            .with_fix("extend the caption over its words, or re-create the captions with fin caption import --from-transcript"));
        };
        let source = CaptionSource {
            artifact: current_ref.to_string(),
            word_range: [range.first, range.last + 1],
        };
        // Nothing changes on screen: the same source and the words the caption shows.
        if !remapped && words == shown_words(&block.words, it.duration) {
            return noop(range);
        }
        let echoed = json!({ "item": item, "artifact": current_ref.to_string(),
                             "from": src.artifact, "remapped": remapped,
                             "words": echo(current, range, None)? });
        let op = CaptionSetWords {
            item: item.to_string(),
            words,
            source: Some(source),
        };
        Ok(Composed {
            ops: vec![op.into()],
            echo: echoed,
        })
    };
    run().map_err(|e| crate::apply::hint_not_found(e, project))
}

/// The normalised tokens of `texts`.
fn tokens<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<String> {
    texts
        .flat_map(|t| {
            normalise(t)
                .split(' ')
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .filter(|t| !t.is_empty())
        .collect()
}

/// Whether `block` holds `cited`'s words (as tokens, in a row) beside other words: content
/// merged in from elsewhere, not a retyping of the source's words.
fn foreign(cited: &[TWord], block: &[Word]) -> bool {
    let src = tokens(cited.iter().map(|w| w.text.as_str()));
    let have = tokens(block.iter().map(|w| w.text.as_str()));
    !src.is_empty() && have.len() > src.len() && have.windows(src.len()).any(|w| w == src)
}

/// A line from source to caption time on which the caption's words are `from`'s words `old`,
/// one each, untouched (re-review 3): every edge lies on it exactly but the first word's start
/// and the last word's end, which the import or a resync may have held inward (never outward);
/// and at least three edges lie on it exactly (two for one word), so a retimed inner edge
/// cannot pass for a steeper line with held outer edges. Tried through each pair of the four
/// outer word edges with distinct source times; `None` when none fits.
fn exact_line(
    from: &Transcript,
    old: WordRange,
    words: &[Word],
) -> Result<Option<[(Rational, Rational); 2]>, CoreError> {
    let src = &from.words[old.first as usize..=old.last as usize];
    let (Some(f), Some(l), Some(a), Some(b)) =
        (src.first(), src.last(), words.first(), words.last())
    else {
        return Ok(None);
    };
    let points = [
        (f.start_ms, a.start),
        (f.end_ms, a.end),
        (l.start_ms, b.start),
        (l.end_ms, b.end),
    ];
    let n = words.len();
    let need = if n == 1 { 2 } else { 3 };
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            let (p, q) = (points[i], points[j]);
            if p.0 == q.0 {
                continue;
            }
            let (x0, x1) = (secs_of_ms(p.0)?, secs_of_ms(q.0)?);
            let slope = q.1.checked_sub(p.1)?.checked_div(x1.checked_sub(x0)?)?;
            let at = |ms: u64| -> Result<Rational, CoreError> {
                p.1.checked_add(secs_of_ms(ms)?.checked_sub(x0)?.checked_mul(slope)?)
            };
            let mut exact = 0;
            let mut fits = true;
            for (k, (t, w)) in src.iter().zip(words).enumerate() {
                for (edge, ms, have) in [(0, t.start_ms, w.start), (1, t.end_ms, w.end)] {
                    let want = at(ms)?;
                    if want == have {
                        exact += 1;
                    } else if !((k == 0 && edge == 0 && have > want)
                        || (k + 1 == n && edge == 1 && have < want))
                    {
                        fits = false;
                    }
                }
            }
            if fits && exact >= need {
                return Ok(Some([(x0, p.1), (x1, q.1)]));
            }
        }
    }
    Ok(None)
}

/// `ARTIFACT_STALE {artifact, current, reason: wordsChanged}`: the caption's words no longer
/// stand for its source range.
fn words_changed(item: &str, src: &CaptionSource, current: &ArtifactRef, n: usize) -> CoreError {
    let [first, end] = src.word_range;
    CoreError::new(
        "ARTIFACT_STALE",
        format!(
            "caption {item}'s {n} words no longer stand for words [{first}, {end}) of {}",
            src.artifact
        ),
    )
    .with_details(
        json!({ "artifact": src.artifact, "current": current.to_string(),
                          "reason": "wordsChanged", "item": item,
                          "wordRange": src.word_range, "words": n }),
    )
    .with_fix("re-create the captions with fin caption import --from-transcript")
}

/// The caption's word span as a line's two points (source seconds, caption seconds): the
/// first word's start and the last word's end, which a typed correction keeps (untouched
/// words have their own line, [`exact_line`]).
fn span_line(
    from: &Transcript,
    old: WordRange,
    words: &[Word],
) -> Result<[(Rational, Rational); 2], CoreError> {
    let (f, l) = (
        &from.words[old.first as usize],
        &from.words[old.last as usize],
    );
    let (Some(a), Some(b)) = (words.first(), words.last()) else {
        return Ok([(Rational::zero(), Rational::zero()); 2]);
    };
    Ok([
        (secs_of_ms(f.start_ms)?, a.start),
        (secs_of_ms(l.end_ms)?, b.end),
    ])
}

/// `current`'s words `range` timed on the caption by the line through `line` (slope 1 when
/// either coordinate of the two points agrees). The words the caption shows, held inside
/// `[0, duration]`, with their range; `None` when it shows none.
fn timed(
    line: [(Rational, Rational); 2],
    current: &Transcript,
    range: WordRange,
    duration: Rational,
) -> Result<Option<(WordRange, Vec<Word>)>, CoreError> {
    let [(a, ca), (b, cb)] = line;
    let slope = if a == b || ca == cb {
        Rational::from_int(1)
    } else {
        cb.checked_sub(ca)?.checked_div(b.checked_sub(a)?)?
    };
    let at = |ms: u64| -> Result<Rational, CoreError> {
        ca.checked_add(secs_of_ms(ms)?.checked_sub(a)?.checked_mul(slope)?)
    };
    let held = |x: Rational| x.clamp(Rational::zero(), duration);
    let mut out: Vec<(u32, Word)> = Vec::new();
    for k in range.first..=range.last {
        let w = &current.words[k as usize];
        let word = Word {
            text: w.text.clone(),
            start: at(w.start_ms)?,
            end: at(w.end_ms)?,
        };
        if is_shown(&word, duration) {
            out.push((
                k,
                Word {
                    start: held(word.start),
                    end: held(word.end),
                    ..word
                },
            ));
        }
    }
    let (Some(f), Some(l)) = (out.first(), out.last()) else {
        return Ok(None);
    };
    let shown = WordRange {
        first: f.0,
        last: l.0,
    };
    Ok(Some((shown, out.into_iter().map(|(_, w)| w).collect())))
}
