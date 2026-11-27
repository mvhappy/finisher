//! Evaluation (sub-project 4 spec §5.4): what the compositor draws at a time and what the mixer
//! plays over a range, as plans. Pure and deterministic: rational times, and `f64` limited to
//! `+ − × ÷ sqrt`, comparisons, `abs`, `min`/`max`/`clamp`, `floor` and conversions from
//! integers (plan 4C Global Constraints, gated by Task 17), so plans hash the same on every
//! platform and on wasm32. A plan never holds NaN or ∞ (`INTERNAL` if it would). The one
//! exception is the caption animation curves (`caption_animate`, plan 6D Decision 19), a
//! render-float module: `libm::` for its sine.

mod audio;
mod audio_effects;
mod audio_nested;
mod audio_preroll;
mod caption;
mod caption_animate;
mod caption_paint;
mod frame;
mod interp;
mod plan;
mod plan_mask;
pub mod range;
mod range_mattes;
pub mod range_raster;
mod resolve;
mod segments;
mod source;
mod transition;

pub use audio::{
    AudioItem, AudioPlan, CurveTerm, GainSegment, PanSegment, Shape, ShapeKind, eval_audio,
};
pub use audio_effects::{AudioEffectPlan, ParamSegment};
pub use audio_preroll::{PRE_ROLL_GRID_SAMPLES, PRE_ROLL_SAMPLES, PreRoll, pre_roll_from};
pub use caption_paint::{
    CaptionPaint, PaintBox, PaintStroke, caption_origin, caption_paint, layout_width,
};
pub(crate) use frame::nested_cycle;
pub use frame::{MAX_NESTED_LAYERS, MAX_NESTING, eval_frame};
pub use interp::{PRESETS, ValueType, bezier_y, colour_hex, interpolate, parse_colour};
pub use plan::{
    CaptionPlan, EffectPlan, FramePlan, GraphicPlan, ItemKind, Layer, MaskPlan, NestedPlan,
    PlanCrop, PlanTransform, PlanValue, Role, SourceRef, TransitionState, Unmeasured,
    UnmeasuredReason, WordPlan,
};
pub use plan_mask::{MaskLayerPlan, MaskSourcePlan};
pub use range::{RangeItem, RangeRefs, RangeTransition, UnmeasuredCaption, references};

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Interp, Project, Timeline};

pub(crate) fn timeline_of<'a>(project: &'a Project, id: &str) -> Result<&'a Timeline, CoreError> {
    project
        .timelines
        .iter()
        .find(|t| t.id == id)
        .ok_or_else(|| {
            CoreError::new("NOT_FOUND", format!("timeline {id} does not exist"))
                .with_details(json!({ "id": id, "kind": "timeline" }))
                .with_fix("use the id of an existing timeline")
        })
}

/// `INTERNAL` naming the first non-finite value (`path` is a JSON-pointer-like location).
fn non_finite(path: &str) -> CoreError {
    CoreError::new(
        "INTERNAL",
        format!("evaluation produced a non-finite value at {path}"),
    )
    .with_details(json!({ "path": path }))
    .with_fix("report this project: its stored values overflow evaluation")
}

fn finite(path: &str, xs: &[f64]) -> Result<(), CoreError> {
    match xs.iter().all(|x| x.is_finite()) {
        true => Ok(()),
        false => Err(non_finite(path)),
    }
}

fn check_value(path: &str, v: &PlanValue) -> Result<(), CoreError> {
    match v {
        PlanValue::Number(n) => finite(path, &[*n]),
        PlanValue::Vec2(v) => finite(path, v),
        PlanValue::Color(c) => finite(path, c),
        PlanValue::Bool(_) | PlanValue::Text(_) | PlanValue::Asset { .. } => Ok(()),
    }
}

/// A caption's paint and its words' animation state.
fn check_caption(at: &str, c: &CaptionPlan) -> Result<(), CoreError> {
    let paint = &c.paint;
    let mut xs: Vec<f64> = paint.color.to_vec();
    xs.extend(paint.origin);
    xs.extend(paint.highlight.unwrap_or_default());
    if let Some(s) = &paint.stroke {
        xs.extend(s.color);
        xs.push(s.width);
    }
    if let Some(b) = &paint.background {
        xs.extend(b.color);
        xs.extend([b.padding, b.radius]);
    }
    finite(&format!("{at}/paint"), &xs)?;
    for (i, w) in c.words.iter().enumerate() {
        let mut xs = vec![w.scale, w.offset[0], w.offset[1], w.opacity];
        xs.extend(w.color.unwrap_or_default());
        finite(&format!("{at}/words/{i}"), &xs)?;
    }
    Ok(())
}

fn check_layers(at: &str, layers: &[Layer]) -> Result<(), CoreError> {
    for (i, l) in layers.iter().enumerate() {
        let p = format!("{at}/{i}");
        let t = &l.transform;
        finite(
            &format!("{p}/transform"),
            &[t.position[0], t.position[1], t.scale[0]],
        )?;
        finite(
            &format!("{p}/transform"),
            &[t.scale[1], t.rotation, t.anchor[0], t.anchor[1]],
        )?;
        let c = &l.crop;
        finite(&format!("{p}/crop"), &[c.left, c.right, c.top, c.bottom])?;
        finite(&format!("{p}/opacity"), &[l.opacity])?;
        for (j, e) in l.effects.iter().enumerate() {
            for (k, v) in &e.params {
                check_value(&format!("{p}/effects/{j}/params/{k}"), v)?;
            }
        }
        if let Some(m) = &l.mask {
            finite(&format!("{p}/mask"), &[m.feather, m.choke])?;
        }
        for (j, m) in l.masks.iter().enumerate() {
            let mut xs = vec![m.feather, m.choke];
            if let MaskSourcePlan::Shape {
                center,
                size,
                rotation,
                radius,
                ..
            } = &m.source
            {
                xs.extend(center.iter().chain(size).chain([rotation, radius]));
            }
            finite(&format!("{p}/masks/{j}"), &xs)?;
        }
        if let Some(tr) = &l.transition {
            finite(&format!("{p}/transition/progress"), &[tr.progress])?;
        }
        if let Some(c) = &l.caption {
            check_caption(&format!("{p}/caption"), c)?;
        }
        if let Some(g) = &l.graphic {
            for (k, v) in &g.slots {
                check_value(&format!("{p}/graphic/slots/{k}"), v)?;
            }
        }
        if let Some(children) = &l.children {
            check_layers(&format!("{p}/children"), children)?;
        }
        if let Some(n) = &l.nested {
            check_mattes(&format!("{p}/nested/mattes"), &n.mattes)?;
        }
    }
    Ok(())
}

/// The layers of each track matte of one timeline instance.
fn check_mattes(
    at: &str,
    mattes: &std::collections::BTreeMap<String, Vec<Layer>>,
) -> Result<(), CoreError> {
    for (track, layers) in mattes {
        check_layers(&format!("{at}/{track}"), layers)?;
    }
    Ok(())
}

pub(crate) fn check_frame(plan: &FramePlan) -> Result<(), CoreError> {
    check_layers("/layers", &plan.layers)?;
    check_mattes("/mattes", &plan.mattes)
}

/// A segment's ends and progress, and its bézier control points (the mixer eases with them).
fn check_segment(path: &str, v: [f64; 2], u: [f64; 2], interp: &Interp) -> Result<(), CoreError> {
    finite(path, &[v[0], v[1], u[0], u[1]])?;
    match *interp {
        Interp::Bezier { x1, y1, x2, y2 } => finite(path, &[x1, y1, x2, y2]),
        Interp::Hold | Interp::Linear => Ok(()),
    }
}

pub(crate) fn check_audio(plan: &AudioPlan) -> Result<(), CoreError> {
    for (i, item) in plan.items.iter().enumerate() {
        for (j, s) in item.gain.iter().enumerate() {
            let p = format!("/items/{i}/gain/{j}");
            check_segment(&p, s.db, s.u, &s.interp)?;
            for sh in &s.shapes {
                finite(&p, &sh.p)?;
            }
            for t in &s.add {
                check_segment(&p, t.v, t.u, &t.interp)?;
            }
        }
        for (j, s) in item.pan.iter().enumerate() {
            let p = format!("/items/{i}/pan/{j}");
            check_segment(&p, s.pan, s.u, &s.interp)?;
            for t in &s.add {
                check_segment(&p, t.v, t.u, &t.interp)?;
            }
        }
        for (j, e) in item.effects.iter().enumerate() {
            let p = format!("/items/{i}/effects/{j}");
            for (name, segs) in &e.numbers {
                for (k, s) in segs.iter().enumerate() {
                    check_segment(&format!("{p}/numbers/{name}/{k}"), s.v, s.u, &s.interp)?;
                }
            }
            for (name, v) in &e.values {
                check_value(&format!("{p}/values/{name}"), v)?;
            }
        }
    }
    Ok(())
}
