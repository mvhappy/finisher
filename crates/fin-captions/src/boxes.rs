//! The plan check and the background boxes (plan 6D Decision 18).
//!
//! **The check.** The renderer draws the glyphs of its own shaping, so the words' boxes from
//! that shaping must be the plan's layout to the 1/64 px (`fin-text`'s `shape` and `measure`
//! run one pass, so equal fonts and an equal request give equal boxes): any difference, or a
//! different number of words, is `PLAN_MISMATCH {reason: glyphs}` (the job fails; the caller
//! adds the plan time `at`).
//!
//! **The boxes.** Behind each line with ink, a rectangle `padding` px around the line's box
//! (its ink box horizontally, its line advance vertically: `LineBox {x, width, top, height}`),
//! with corners of `radius` px, clamped to half the box's shorter side on both axes (a larger
//! radius gives round ends, as a pill); lines' boxes that overlap are drawn as their union. A
//! line's box follows its words' animation (6D Task 20, [`LineMotion`]).

use fin_core::CoreError;
use fin_core::eval::{CaptionPaint, CaptionPlan};
use fin_core::layout::{TextLayout, WordBox};
use serde_json::json;
use zeno::{Command, Fill, PathBuilder, Scratch, Style};

use crate::ShapedText;
use crate::animate::LineMotion;
use crate::limits::Plan;
use crate::paint::{length, premultiply};
use crate::raster::Mask;

fn word_json(b: &WordBox) -> serde_json::Value {
    json!({ "line": b.line, "x": b.x, "width": b.width })
}

fn mismatch(message: String, details: serde_json::Value) -> CoreError {
    CoreError::new("PLAN_MISMATCH", message)
        .with_details(details)
        .with_fix(
            "re-measure the captions (the font files or the shaping code differ from the plan's)",
        )
}

/// Whether `shaped` is the glyph run of `plan`'s layout: the same words with the same boxes.
/// `CAPTIONS_UNMEASURED` is the caller's (a plan without a layout is not drawn); here a plan
/// without one is a mismatch.
pub fn check_plan(plan: &CaptionPlan, shaped: &ShapedText) -> Result<(), CoreError> {
    let Some(layout) = plan.layout.as_ref() else {
        return Err(mismatch(
            "the caption has no layout to draw".into(),
            json!({ "reason": "glyphs", "layout": null }),
        ));
    };
    let (planned, drawn, words) = (layout.words.len(), shaped.words.len(), plan.words.len());
    if planned != drawn || planned != words {
        return Err(mismatch(
            format!("the plan lays out {planned} words, its glyphs {drawn}"),
            json!({ "reason": "glyphs", "words": { "layout": planned, "shaped": drawn, "plan": words } }),
        ));
    }
    for (i, (p, s)) in layout.words.iter().zip(&shaped.words).enumerate() {
        if *p != s.word_box {
            return Err(mismatch(
                format!("word {i}'s glyphs do not make the plan's box"),
                json!({
                    "reason": "glyphs",
                    "word": i,
                    "plan": word_json(p),
                    "shaped": word_json(&s.word_box),
                }),
            ));
        }
    }
    Ok(())
}

/// One line's background box in output px: its top-left, size and corner radius (at most half
/// its shorter side, on both axes, so a radius past it makes round ends, never an ellipse).
pub(crate) struct RoundRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
}

/// The background boxes of `layout`'s lines, in line order with their line's index (none
/// without a visible background), at `scale` output px per frame px, each line's moved by its
/// words' common offset and left out when its opacity is 0 (`lines`, [`LineMotion`]), each
/// planned (and checked) in `plan` before any is drawn.
pub(crate) fn line_boxes(
    layout: &TextLayout,
    paint: &CaptionPaint,
    scale: f64,
    lines: &[LineMotion],
    plan: &mut Plan,
) -> Result<Vec<(usize, RoundRect)>, CoreError> {
    let Some(b) = paint.background.as_ref() else {
        return Ok(Vec::new());
    };
    if premultiply(b.color)[3] <= 0.0 {
        return Ok(Vec::new());
    }
    let (pad, radius) = (length(b.padding), length(b.radius));
    let mut out = Vec::with_capacity(layout.lines.len());
    for (i, line) in layout.lines.iter().enumerate() {
        let m = lines[i];
        if line.width <= 0 || line.height <= 0 || m.opacity <= 0.0 {
            continue;
        }
        let (ox, oy) = (paint.origin[0] + m.offset[0], paint.origin[1] + m.offset[1]);
        let x = (ox + f64::from(line.x) / 64.0 - pad) * scale;
        let y = (oy + f64::from(line.top) / 64.0 - pad) * scale;
        let w = (f64::from(line.width) / 64.0 + 2.0 * pad) * scale;
        let h = (f64::from(line.height) / 64.0 + 2.0 * pad) * scale;
        // Planned in the `f32`s zeno draws with (`add_round_rect`: right = x + w), so a sum
        // that rounds up a column is planned too.
        let (fx, fy, fw, fh) = (x as f32, y as f32, w as f32, h as f32);
        let (x1, y1) = (f64::from(fx + fw), f64::from(fy + fh));
        plan.add("background box", f64::from(fx), f64::from(fy), x1, y1)?;
        let r = (radius * scale).min(w / 2.0).min(h / 2.0);
        out.push((i, RoundRect { x, y, w, h, r }));
    }
    Ok(out)
}

/// The coverage of `rect`.
pub(crate) fn render(rect: &RoundRect, scratch: &mut Scratch) -> Mask {
    let mut path: Vec<Command> = Vec::new();
    let RoundRect { x, y, w, h, r } = *rect;
    let (r, w, h) = (r as f32, w as f32, h as f32);
    path.add_round_rect((x as f32, y as f32), w, h, r, r);
    Mask::render(&path[..], Style::Fill(Fill::NonZero), scratch)
}
