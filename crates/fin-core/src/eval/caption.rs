//! A caption layer's words and layout. Measurement never blocks a plan (plan 4C Decision 36):
//! without a layout the plan says why — `noMeasurer`, `fontUnpinned` (the keys with no pin) or
//! `fontMissing` (the pinned keys whose bytes the measurer lacks). The request is the one the
//! edit path's overflow check builds ([`measure_caption`]). The paint comes from the effective
//! style (the block's overrides applied; the default style when it does not resolve, as such a
//! caption is unmeasured and not drawn) and the words animate by its preset (plan 6D Decision
//! 19).

use crate::captions::{measure_caption, resolve_style, shown_words};
use crate::error::CoreError;
use crate::eval::caption_animate::animate;
use crate::eval::caption_paint::caption_paint;
use crate::eval::plan::{CaptionPlan, Unmeasured, UnmeasuredReason, WordPlan};
use crate::layout::TextMeasurer;
use crate::model::{CaptionBlock, Item, Project, Resolution};
use crate::time::Rational;

/// The caption's shown words ([`shown_words`]: item-relative times clamped to
/// `[0, duration]`; words a trim hides are not drawn), the spoken one marked, and its layout or the reason it has none. `Err` only when the measurer refuses the
/// request.
pub(crate) fn caption_plan(
    project: &Project,
    item: &Item,
    block: &CaptionBlock,
    local: Rational,
    resolution: Resolution,
    m: Option<&dyn TextMeasurer>,
) -> Result<CaptionPlan, CoreError> {
    let mut words: Vec<WordPlan> = shown_words(&block.words, item.duration)
        .into_iter()
        .map(|w| {
            let active = w.start <= local && local < w.end;
            WordPlan::still(w.text, w.start, w.end, active)
        })
        .collect();
    let measured = match m {
        Some(m) => measure_caption(project, block, item.duration, resolution, m)?,
        None => Err(Unmeasured {
            reason: UnmeasuredReason::NoMeasurer,
            keys: Vec::new(),
        }),
    };
    let (layout, unmeasured) = match measured {
        Ok(layout) => (Some(layout), None),
        Err(why) => (None, Some(why)),
    };
    // A bad override makes paint fall back to the default style (harmless: such a caption is
    // unmeasured and not drawn).
    // An unresolvable style renders the frozen v1 default (arch D48).
    let style = resolve_style(project, block)
        .unwrap_or_else(|_| crate::captions::frozen_v1::default_style());
    // Layout units are 26.6 fixed point (1/64 px); no layout has no height.
    let height = layout.as_ref().map_or(0.0, |l| f64::from(l.height) / 64.0);
    let paint = caption_paint(&style, resolution, height);
    animate(&mut words, &style, &paint, local)?;
    Ok(CaptionPlan {
        words,
        style: block.style.clone(),
        paint,
        layout,
        unmeasured,
    })
}
