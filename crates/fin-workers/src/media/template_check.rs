//! `media.templateCheck` v1 (6D Decisions 17 and 27, spec §11.1): the dotLottie in
//! `in/template.lottie` read by fin-probe's bounded reader (as a look reads it), prepared as a
//! look prepares it (`fin_graphics::lottie::prepare`), loaded by thorvg, and its first, middle
//! and last frames drawn, then the middle one again with every slot a property of the template
//! binds at a value other than its default (`fin_graphics::lottie::{check_values,
//! bound_values}` over `Prepared::bound`: a declared slot no property or asset names is skipped; each text slot a picture of the
//! check's own, written into the template as a look writes `fin-captions`' raster), at
//! [`TEMPLATE_CHECK_SIDE`] px on the longer side. Before that frame each of those values is set
//! alone (no frame drawn), as a look whose plan sets only that slot sets it (#239): thorvg is
//! the judge of which bound slots it applies (`Prepared::bound` counts a `sid` inside an object
//! thorvg skips unparsed, such as a Twist, which registers nothing), so a slot it refuses by
//! itself is the template's `TEMPLATE_INVALID {reason: slots, slot}` here, never first at a look. **Cold and single-use:** a worker started for
//! it serves this one job and exits (a warm worker refuses it), so a template that crashes
//! thorvg, hangs it or exhausts memory ends only this process; `finisherd` maps that end to the
//! verdict (`TEMPLATE_INVALID {reason: crashed|hung|memory}`).
//!
//! **Limits**, as `media.svgCheck`'s (`svg_check.rs`): the host's (the kind's `timeoutS` and its
//! memory rule) and on Linux the worker's own address-space limit
//! ([`svg_check::ADDRESS_SPACE`], set before the input is read: an allocation past it aborts
//! with "memory allocation of N bytes failed"); and the frame's own plan, a
//! [`Budget`](fin_graphics::lottie::budget::Budget) of [`lotties::PLAN_LIMIT`] (the raster and
//! canvas, the template's JSON, the instantiated template and the slot document), refused
//! before drawing as a look refuses it (`MEDIA_LIMIT {limit: lottieBytes}`).
//!
//! What thorvg or the reader refuse is `TEMPLATE_INVALID` (a file that is no dotLottie, an
//! unreadable animation: `{reason: loadFailed}`; a slot document thorvg refuses: `{reason:
//! slots}`, with the `slot` refused alone; a frame it cannot draw: `{reason: renderFailed}`).
//!
//! A change to which templates pass bumps `TEMPLATE_CHECK_RULES` in finisherd
//! (`apps/finisherd/src/jobs/kinds/media.templateCheck.ts`), a part of every verdict's key, so the
//! passes kept under the old rules are checked again (2: each bound slot alone, #239).
//!
//! `test-hooks` builds read a marker in the animation's JSON (`fin-test:templateCheck:…`,
//! `test_family/template_hooks.rs`) that makes the check crash, hang or burst past a lowered
//! address-space limit, so the host's mapping is tested without a real exploit.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

use fin_core::CoreError;
use fin_graphics::lottie::budget::{self, Budget};
use fin_graphics::lottie::{self, Template, TextImage};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::Size;
use fin_media::jobs::{
    TEMPLATE_CHECK_FRAMES, TEMPLATE_CHECK_INPUT, TEMPLATE_CHECK_SIDE, TEMPLATE_SIZE_CHECK_FRAMES,
    TemplateCheckParams, TemplateCheckResult, TemplateSizeCheckParams, TemplateSizeCheckResult,
    template_class_raster, template_size_limits,
};
use serde_json::{Value, json};

use super::svg_check::{self, limit_address_space};
use super::{inputs, job_error, lotties};

/// The largest dotLottie read (as the probe's whole-file limit and a look's).
const READ_LIMIT: u64 = 256 << 20;

/// `e` as a template's verdict: what the reader refuses is `TEMPLATE_INVALID {reason:
/// loadFailed}` (the file is no template thorvg may load).
fn verdict(e: CoreError) -> JobError {
    if e.code == "UNSUPPORTED_CONTAINER" {
        let why = e.details["reason"]
            .as_str()
            .unwrap_or(&e.message)
            .to_string();
        return job_error(lottie::invalid_template(&why));
    }
    job_error(e)
}

/// The raster a check draws: the composition's aspect at [`TEMPLATE_CHECK_SIDE`] on the longer
/// side (each side at least 1 px).
fn check_size(prepared: &lottie::Prepared) -> Result<Size, CoreError> {
    let [w, h] = prepared
        .size
        .filter(|[w, h]| *w > 0.0 && *h > 0.0)
        .ok_or_else(|| lottie::invalid_template("it has no size"))?;
    let side = f64::from(TEMPLATE_CHECK_SIDE);
    let k = side / w.max(h);
    let px = |v: f64| ((v * k).round().clamp(1.0, side)) as u32;
    Ok(Size::new(px(w), px(h)))
}

/// The raster a sized check at `class` draws (#238): the composition's size as a look takes it
/// (`lotties::picture`), at [`template_class_raster`].
fn class_size(prepared: &lottie::Prepared, class: u32) -> Result<Size, CoreError> {
    Ok(template_class_raster(
        lottie::plan::intrinsic(prepared)?,
        class,
    ))
}

/// What a check draws: the base check's raster and its first, middle and last frames, or a
/// sized check's class (its raster and the middle frame); both draw the middle one again with
/// every slot set.
#[derive(Clone, Copy)]
enum Draw {
    Base,
    Sized(u32),
}

/// Draws the frames of a check of the animation `json` within a budget of `limit` (module docs).
fn draw(json: &[u8], what: Draw, limit: u64) -> Result<u32, CoreError> {
    let prepared = lottie::prepare(json)?;
    let original: &[u8] = if prepared.json.is_none() { json } else { &[] };
    let size = match what {
        Draw::Base => check_size(&prepared)?,
        Draw::Sized(class) => class_size(&prepared, class)?,
    };
    let json_len = prepared.json.as_ref().map_or(json.len(), Vec::len);
    let texts = lottie::check_texts(&prepared);
    let text_sizes: Vec<Size> = texts.iter().map(|(_, t)| t.image.size).collect();
    let mut b = Budget::new(limit);
    b.reserve(budget::canvas_cost(size), "raster")?;
    b.reserve(json_len as u64, "template")?;
    b.reserve(budget::instantiated_cost(json_len, &text_sizes), "template")?;
    let refs: Vec<(&str, &TextImage)> = texts.iter().map(|(id, t)| (id.as_str(), t)).collect();
    let body = prepared.instantiate(original, &refs)?;
    let mut template = Template::load(&body)?;
    drop(body);
    b.reserve(budget::kept_cost(json_len, &text_sizes), "template")?;
    let count = template.info().count();
    let middle = count / 2;
    let mut frames = 0;
    let list = match what {
        Draw::Base => vec![0, middle, count - 1],
        Draw::Sized(_) => vec![middle],
    };
    for frame in list {
        drop(template.render(frame, size)?);
        frames += 1;
    }
    // Only the slots some property or asset of the template binds: thorvg applies no others, and
    // its refusal of these is the template's (`TEMPLATE_INVALID {reason: slots}`).
    let values = lottie::bound_values(lottie::check_values(json, &prepared), &prepared.bound);
    let images: Vec<Size> = values
        .values()
        .filter_map(|v| match v {
            lottie::SlotValue::Image(i) => Some(i.size),
            _ => None,
        })
        .collect();
    b.reserve(budget::slot_doc_cost(&images), "slot document")?;
    each_alone(|doc| template.set_slots(doc), &values, &prepared.slots)?;
    if let Some(doc) = lottie::slots_json(&values, &prepared.slots)? {
        template.set_slots(&doc)?;
    }
    drop(template.render(middle, size)?);
    Ok(frames + 1)
}

/// Sets each of `values` alone, as a look whose plan sets only that slot would (#239): a slot
/// thorvg refuses by itself is the template's `TEMPLATE_INVALID {reason: slots, slot}`, even
/// when it is taken beside the others (thorvg drops a value it cannot apply from a document
/// that applies another). Nothing is drawn; the slots are left set to the last one, which the
/// caller's document of them all replaces. Each document is no larger than that one, reserved
/// already. `set` is the template's `set_slots`: one call per value, each with a document of
/// that value alone, so the check's cost grows linearly with the bound slots (#239, #1019).
fn each_alone(
    mut set: impl FnMut(&str) -> Result<(), CoreError>,
    values: &BTreeMap<String, lottie::SlotValue>,
    known: &[String],
) -> Result<(), CoreError> {
    for (id, v) in values {
        let one = BTreeMap::from([(id.clone(), v.clone())]);
        let Some(doc) = lottie::slots_json(&one, known)? else {
            continue;
        };
        set(&doc).map_err(|mut e| {
            e.message = format!("slot {id}: {}", e.message);
            e.details["slot"] = json!(id);
            e
        })?;
    }
    Ok(())
}

/// A cold worker's refusal of a check when warm.
fn cold_only(kind: &str, warm: bool) -> Result<(), JobError> {
    if warm {
        return Err(JobError::new(
            "JOB_KIND_UNKNOWN",
            format!("{kind} runs only in a cold, single-use worker"),
        ));
    }
    Ok(())
}

/// The animation JSON of the input whose BLAKE3 must be `blake3`, under `address_space`.
fn animation(ctx: &mut JobCtx<'_>, blake3: &str, address_space: u64) -> Result<Vec<u8>, JobError> {
    limit_address_space(address_space)?;
    let dir = inputs::job_dir(ctx)?;
    let bytes = inputs::read_bytes(ctx, &dir, TEMPLATE_CHECK_INPUT, READ_LIMIT)?;
    svg_check::same_bytes(&bytes, blake3, TEMPLATE_CHECK_INPUT)?;
    let size = bytes.len() as u64;
    fin_probe::lottie::read_animation(
        &mut Cursor::new(bytes),
        size,
        Path::new(TEMPLATE_CHECK_INPUT),
    )
    .map_err(verdict)
}

/// The frame budget's limit: [`lotties::PLAN_LIMIT`] (a `test-hooks` marker may lower it).
fn plan_limit(_json: &[u8]) -> u64 {
    #[cfg(feature = "test-hooks")]
    if let Some(l) = crate::test_family::template_hooks::plan_limit(_json) {
        return l;
    }
    lotties::PLAN_LIMIT
}

/// Acts on a `test-hooks` marker of a check at `side`, then on a cancel.
fn before_draw(ctx: &mut JobCtx<'_>, _json: &[u8], _side: u32) -> Result<(), JobError> {
    #[cfg(feature = "test-hooks")]
    crate::test_family::template_hooks::run(_json, _side)?;
    if ctx.cancelled().is_some() {
        return Err(JobError::cancelled());
    }
    Ok(())
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: bool) -> Result<Value, JobError> {
    let started = Instant::now();
    cold_only("media.templateCheck", warm)?;
    let p: TemplateCheckParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    let json = animation(ctx, &p.blake3, svg_check::ADDRESS_SPACE)?;
    before_draw(ctx, &json, TEMPLATE_CHECK_SIDE)?;
    let frames = draw(&json, Draw::Base, plan_limit(&json)).map_err(verdict)?;
    debug_assert_eq!(frames, TEMPLATE_CHECK_FRAMES);
    let result = TemplateCheckResult {
        blake3: p.blake3.clone(),
        frames,
        millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        peak_rss_bytes: svg_check::peak_rss_bytes(),
    };
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

/// `media.templateSizeCheck` v1 (#238): the check at the class `side`, under the class's
/// address space (`template_size_limits`), drawing the middle frame and that frame with every
/// slot set at [`template_class_raster`]. The rest is [`run`]'s.
pub fn run_sized(job: &StartJob, ctx: &mut JobCtx<'_>, warm: bool) -> Result<Value, JobError> {
    let started = Instant::now();
    cold_only("media.templateSizeCheck", warm)?;
    let p: TemplateSizeCheckParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    let limits = template_size_limits(p.side)
        .ok_or_else(|| JobError::new("JOB_PARAMS_INVALID", p.check().unwrap_err()))?;
    let json = animation(ctx, &p.blake3, limits.address_space)?;
    before_draw(ctx, &json, p.side)?;
    let frames = draw(&json, Draw::Sized(p.side), plan_limit(&json)).map_err(verdict)?;
    debug_assert_eq!(frames, TEMPLATE_SIZE_CHECK_FRAMES);
    let result = TemplateSizeCheckResult {
        blake3: p.blake3.clone(),
        side: p.side,
        frames,
        millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        peak_rss_bytes: svg_check::peak_rss_bytes(),
    };
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(n: usize) -> (BTreeMap<String, lottie::SlotValue>, Vec<String>) {
        let values: BTreeMap<_, _> = (0..n)
            .map(|i| {
                (
                    format!("s{i}"),
                    lottie::SlotValue::Colour([1.0, 0.0, 0.0, 1.0]),
                )
            })
            .collect();
        let known = values.keys().cloned().collect();
        (values, known)
    }

    /// The check's cost in thorvg's slot parser (#1019, measured rather than timed): 2,000 bound
    /// slots are 2,000 documents of one slot each, none growing with the others.
    #[test]
    fn each_bound_slot_is_one_document_of_itself() {
        let (values, known) = values(2_000);
        let mut docs: Vec<String> = Vec::new();
        each_alone(
            |doc| {
                docs.push(doc.to_owned());
                Ok(())
            },
            &values,
            &known,
        )
        .unwrap();
        assert_eq!(docs.len(), values.len());
        for (doc, (id, v)) in docs.iter().zip(&values) {
            // The document a template of that one slot would get: the same size for every slot,
            // however many the template binds.
            let alone = BTreeMap::from([(id.clone(), v.clone())]);
            let want = lottie::slots_json(&alone, std::slice::from_ref(id)).unwrap();
            assert_eq!(Some(doc), want.as_ref());
        }
    }

    /// A slot thorvg refuses alone is named, and the slots after it are not tried.
    #[test]
    fn a_refused_slot_is_named() {
        let (values, known) = values(20);
        let mut calls = 0;
        let e = each_alone(
            |doc| {
                calls += 1;
                if doc.contains("\"s12\"") {
                    return Err(CoreError::new("TEMPLATE_INVALID", "refused"));
                }
                Ok(())
            },
            &values,
            &known,
        )
        .unwrap_err();
        assert_eq!(e.details["slot"], "s12");
        assert!(e.message.starts_with("slot s12: "), "{}", e.message);
        let at = values.keys().position(|k| k == "s12").unwrap();
        assert_eq!(calls, at + 1);
    }
}
