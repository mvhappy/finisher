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
    words_within,
};
use crate::captions::is_shown;
use crate::compose::{Composed, caption_import};
use crate::error::CoreError;
use crate::model::{CaptionSource, Item, ItemBody, Project, Word};
use crate::ops::util::{caption_at, item_index};
use crate::ops::{CaptionSetWords, Op};
use crate::time::{Rational, overflow};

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
        composed.echo["artifact"] = json!(art.to_string());
        composed.echo["words"] = json!(echo(t, range, Some(item))?);
        Ok(composed)
    };
    run().map_err(|e| crate::apply::hint_not_found(e, project))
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
        let [first, end] = src.word_range;
        let old = WordRange {
            first,
            last: end.wrapping_sub(1),
        };
        if end == 0 || first >= end {
            return Err(crate::analysis::range_invalid(
                "reversed",
                format!("caption {item}'s source words [{first}, {end}) are empty"),
                json!({ "words": format!("[{first}, {end})") }),
            ));
        }
        let (from, range, remapped) = if cited == *current_ref {
            check_range(current, None, old)?;
            (current, old, false)
        } else {
            let Some((_, t)) = original.filter(|(r, _)| **r == cited) else {
                return Err(stale(&src.artifact, current_ref));
            };
            check_range(t, None, old)?;
            let span = Span {
                start_ms: t.words[first as usize].start_ms,
                end_ms: t.words[old.last as usize].end_ms,
            };
            (t, remap(current, current_ref, old, span)?, true)
        };
        let words = timed(
            from,
            old,
            block_span(&block.words),
            current,
            range,
            it.duration,
        )?;
        let Some((range, words)) = words else {
            let span = Span {
                start_ms: from.words[first as usize].start_ms,
                end_ms: from.words[old.last as usize].end_ms,
            };
            return Err(remap_refused("remapEmpty", old, span, current_ref));
        };
        let source = CaptionSource {
            artifact: current_ref.to_string(),
            word_range: [range.first, range.last + 1],
        };
        let mut echoed = json!({ "item": item, "artifact": current_ref.to_string(),
                                 "from": src.artifact, "remapped": remapped,
                                 "words": echo(current, range, None)? });
        if words == block.words && block.source.as_ref() == Some(&source) {
            echoed["outcome"] = json!("noop");
            return Ok(Composed {
                ops: Vec::new(),
                echo: echoed,
            });
        }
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

/// A caption's word span: its first word's start to its last word's end.
fn block_span(words: &[Word]) -> (Rational, Rational) {
    match (words.first(), words.last()) {
        (Some(a), Some(b)) => (a.start, b.end),
        _ => (Rational::zero(), Rational::zero()),
    }
}

/// `current`'s words `range` timed on the caption: the line taking `from`'s words `old` (their
/// source span) onto `span`, the caption's word span (slope 1 when either span is a point).
/// The words the caption shows, held inside `[0, duration]`, with their range; `None` when it
/// shows none.
fn timed(
    from: &Transcript,
    old: WordRange,
    span: (Rational, Rational),
    current: &Transcript,
    range: WordRange,
    duration: Rational,
) -> Result<Option<(WordRange, Vec<Word>)>, CoreError> {
    let a = secs_of_ms(from.words[old.first as usize].start_ms)?;
    let b = secs_of_ms(from.words[old.last as usize].end_ms)?;
    let (ca, cb) = span;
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
