//! The lines a caption resync times words by (plan 8C Task 19, reviews S3 and re-review 3,
//! 4): from source seconds to caption seconds, through untouched words ([`exact_line`]) or
//! the caption's word span ([`span_line`]), and whether a caption holds content its source
//! does not cover ([`foreign`]).

use crate::analysis::{TWord, Transcript, WordRange, normalise};
use crate::captions::is_shown;
use crate::compose::transcript_captions::secs_of_ms;
use crate::error::CoreError;
use crate::model::Word;
use crate::time::Rational;

/// Whether `block` runs past what its source words `cited` cover in time by more than
/// `frame`: content merged in from elsewhere adds time, while a retyping stays inside the old
/// span (`align_text`). The source's span is mapped by a line through the block's original
/// edges: of the words matching source words in order (normalised texts, earliest pairing, as
/// `align_text` pairs them), the edges no typed word shares (`align_text` lends a matched
/// word's span to a typed word beside it): a start after a matched word or at the block's
/// start, an end before a matched word or at the block's end. With fewer than two such edges
/// at distinct source times nothing tells, and it is not foreign.
pub(super) fn foreign(cited: &[TWord], block: &[Word], frame: Rational) -> Result<bool, CoreError> {
    let mut matched: Vec<Option<&TWord>> = vec![None; block.len()];
    let mut k = 0;
    for (j, w) in block.iter().enumerate() {
        let key = normalise(&w.text);
        if let Some(i) = cited[k..].iter().position(|c| normalise(&c.text) == key) {
            matched[j] = Some(&cited[k + i]);
            k += i + 1;
        }
    }
    let n = block.len();
    let mut points: Vec<(u64, Rational)> = Vec::new();
    for (j, (w, c)) in block.iter().zip(&matched).enumerate() {
        let Some(c) = c else { continue };
        if j == 0 || matched[j - 1].is_some() {
            points.push((c.start_ms, w.start));
        }
        if j + 1 == n || matched[j + 1].is_some() {
            points.push((c.end_ms, w.end));
        }
    }
    let (Some(p), Some(q)) = (
        points.iter().min_by_key(|x| x.0),
        points.iter().max_by_key(|x| x.0),
    ) else {
        return Ok(false);
    };
    let (Some(c0), Some(c1), Some(w0), Some(w1)) =
        (cited.first(), cited.last(), block.first(), block.last())
    else {
        return Ok(false);
    };
    if p.0 == q.0 {
        return Ok(false);
    }
    let (x0, x1) = (secs_of_ms(p.0)?, secs_of_ms(q.0)?);
    let slope = q.1.checked_sub(p.1)?.checked_div(x1.checked_sub(x0)?)?;
    let at = |ms: u64| {
        p.1.checked_add(secs_of_ms(ms)?.checked_sub(x0)?.checked_mul(slope)?)
    };
    let (lo, hi) = (at(c0.start_ms)?, at(c1.end_ms)?);
    Ok(w0.start < lo.checked_sub(frame)? || w1.end > hi.checked_add(frame)?)
}

/// A line from source to caption time on which the caption's words are `from`'s words `old`,
/// one each, untouched (re-review 3): every edge lies on it exactly but the first word's start
/// and the last word's end, which the import or a resync may have held inward (never outward);
/// and at least three edges lie on it exactly (two for one word), so a retimed inner edge
/// cannot pass for a steeper line with held outer edges. Tried through each pair of the four
/// outer word edges with distinct source times; `None` when none fits. A two-word caption held
/// at both outer edges keeps only its inner edges exact, so the line found (if any) runs
/// through a held edge, off by at most the held amounts: nothing in the caption tells it from
/// one retimed inside (#728, plan 8C Task 19). Words apart fit no line through a held edge and
/// go by [`span_line`], so a resync straight after the import retimes them once (#798).
pub(super) fn exact_line(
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

/// The caption's word span as a line's two points (source seconds, caption seconds): the
/// first word's start and the last word's end, which a typed correction keeps (untouched
/// words have their own line, [`exact_line`]).
pub(super) fn span_line(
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
pub(super) fn timed(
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
