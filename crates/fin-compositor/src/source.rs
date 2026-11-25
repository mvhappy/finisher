//! Source pixels for a layer, and the layer walk both compositors share.

use fin_core::eval::{FramePlan, ItemKind, Layer};
use fin_core::{Rational, Resolution};
use fin_media::{ColourTags, HdrInfo, PixelFormat, Rotation, Size};
use serde_json::{Value, json};

use self::enter::{Nesting, enter};
use crate::adjust::{self, Adjustment};
use crate::blend_frames;
use crate::geometry::RectF64;
use crate::group::{Budget, Group};
use crate::memory::{Ledger, draw_bytes, input_bytes, stage_bytes, upload_bytes};
use crate::output::Skipped;
use crate::picture::{FramePair, PictureProvider};
use crate::placement::{axis_scale, never_placed, part_in_display, place_in};

mod enter;
mod quads;
use crate::stages::{ChainIssue, Part, Resources, StageChain, StageContext};
use crate::transition::{Close, Onto, Step, schedule};

/// A decoded source picture as a compositor reads it: coded orientation, planes with strides
/// (in bytes).
///
/// - `I420` (dav1d): `planes` are Y, U and V, one byte per sample.
/// - `Nv12` (platform decoders): `planes[0]` is Y, `planes[1]` interleaved UV (U then V, one
///   byte each, so a row holds 2 × chroma width bytes); `planes[2]` is unused (empty, stride 0).
/// - `P010` (platform decoders): as `Nv12` in little-endian 16-bit words, the 10-bit value in
///   the high bits (`word >> 6`).
///
/// Strides are whole texels: a UV pair for interleaved chroma, a word for P010.
#[derive(Debug, Clone, Copy)]
pub struct SourceFrame<'a> {
    /// `I420`, `Nv12` or `P010`.
    pub format: PixelFormat,
    pub size: Size,
    pub planes: [&'a [u8]; 3],
    pub strides: [usize; 3],
    /// Resolved tags (the untagged rule applied).
    pub colour: ColourTags,
    /// The source's HDR metadata (`clli`, `mdcv`): a PQ source's peak for the tone mapping
    /// (spec §10.1); `None` for SDR and for HDR without it (1,000 nits).
    pub hdr: Option<HdrInfo>,
    pub rotation: Rotation,
    pub pixel_aspect: Rational,
    /// The size the base box is fitted from when it is not this picture's own
    /// (`display_size(size, rotation, pixel_aspect)`): a proxy's original's display size, so
    /// a layer lands where it does from the original under every `fit` (`none` included).
    /// Sampling (the mip level, texel lookups) still follows `size`.
    pub display: Option<Size>,
}

/// Why a layer has no source picture (`CODEC_UNAVAILABLE`, `ORIGINALS_MISSING`, …).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerIssue {
    pub code: String,
    pub details: Value,
}

/// Gives each clip layer its source picture at the layer's source time (the nearest frame).
/// 6A's provider: every `SourceProvider` is a [`PictureProvider`](crate::PictureProvider).
pub trait SourceProvider {
    fn frame(&mut self, layer: &Layer) -> Result<SourceFrame<'_>, LayerIssue>;
}

/// Whether a compositor can read `src`: 4:2:0 as `I420`, `Nv12` or `P010` (see
/// [`SourceFrame`]), a non-empty picture, planes as long as their strides and rows say, strides
/// whole texels (an NV12 or P010 UV pair, a P010 word: the GPU copies texel rows). Otherwise the details of `UNSUPPORTED_PIXEL_FORMAT`.
pub(crate) fn readable(src: &SourceFrame) -> Result<(), Value> {
    let (w, h) = (src.size.width as usize, src.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    // A plane `k` of `ph` rows of `pw` bytes, its stride a multiple of `unit` bytes.
    let fits = |k: usize, pw: usize, ph: usize, unit: usize| {
        src.strides[k] >= pw
            && src.strides[k].is_multiple_of(unit)
            && ph
                .checked_mul(src.strides[k])
                .is_some_and(|n| src.planes[k].len() >= n)
    };
    let ok = match src.format {
        PixelFormat::I420 => fits(0, w, h, 1) && fits(1, cw, ch, 1) && fits(2, cw, ch, 1),
        PixelFormat::Nv12 => fits(0, w, h, 1) && fits(1, 2 * cw, ch, 2),
        PixelFormat::P010 => fits(0, 2 * w, h, 2) && fits(1, 4 * cw, ch, 4),
        _ => {
            return Err(json!({
                "format": src.format,
                "reason": "the compositor reads 4:2:0 as I420, NV12 or P010"
            }));
        }
    };
    if w == 0 || h == 0 || !ok {
        return Err(
            json!({ "format": src.format, "reason": "the planes are smaller than the picture" }),
        );
    }
    if src.display.is_some_and(|d| d.width == 0 || d.height == 0) {
        return Err(json!({ "format": src.format, "reason": "the display size is empty" }));
    }
    Ok(())
}

fn skipped(l: &Layer, code: &str, details: Value) -> Skipped {
    Skipped {
        item: l.item.clone(),
        kind: l.kind,
        code: code.to_string(),
        details,
        drawn: false,
    }
}

/// The skip of a part of a drawn layer its chain left out, `drawn: true` (the layer is in the
/// frame, without the part): `notYet` as 6A reported it (`{reason: notYet}` and the effect's
/// id and kind, or the mask's matte), any other issue with its own details and the part named.
fn part_skipped(l: &Layer, c: ChainIssue) -> Skipped {
    let not_yet = c.issue.code == "LAYER_UNAVAILABLE" && c.issue.details["reason"] == "notYet";
    let mut details = if not_yet {
        json!({ "reason": "notYet" })
    } else {
        c.issue.details
    };
    if !details.is_object() {
        details = json!({ "value": details });
    }
    match c.part {
        Part::Effect { id, kind } => {
            details["effect"] = json!(id);
            details["effectKind"] = json!(kind);
        }
        Part::Mask { matte } => details["mask"] = json!(matte),
    }
    Skipped {
        drawn: true,
        ..skipped(l, &c.issue.code, details)
    }
}

/// What `l`'s stages are built for: its picture's processed level and size and the axis
/// scale (6D Decision 5); level 0 at the picture's size when the layer has no stage to build
/// (no effect, no mask: not placed twice). `None` when a layer with stages lands nowhere: it
/// is not drawn, so it has no chain and no part of it is reported. A group is a picture of its
/// target's size shown at the nested resolution, display-oriented.
fn context(
    l: &Layer,
    coded: Size,
    display: Size,
    rotation: Rotation,
    part: Option<RectF64>,
    frame: Resolution,
    out: Size,
) -> Option<StageContext> {
    if l.effects.is_empty() && l.mask.is_none() {
        return Some(StageContext {
            level: 0,
            processed: coded,
            axis_scale: [1.0, 1.0],
            input_level: 0,
            rotation,
            part: None,
        });
    }
    let p = place_in(l, coded, display, rotation, part, frame, out)?;
    let (level, processed) = StageChain::processed_size(coded, p.level);
    Some(StageContext {
        level,
        processed,
        axis_scale: axis_scale(&p, processed),
        input_level: 0,
        rotation,
        part: part.map(|r| part_in_display(r, display)),
    })
}

/// What the walk hands a compositor to draw, bottom layer first. Every draw is onto the
/// current accumulation: the frame's, or the innermost open group's.
pub(crate) enum Draw<'a, 'p> {
    /// A clip or image layer with a readable picture (a blended clip's two frames, settled by
    /// [`blend_frames::settle`]) and its stage chain, onto the accumulations [`Onto`] names.
    Layer(&'a Layer, &'a FramePair<'p>, &'a StageChain, Onto),
    /// An adjustment layer's effects on the accumulation so far (6D Decision 10).
    Adjust(&'a Adjustment, Onto),
    /// A transition opens: a second accumulation starts as a copy of the current one (`below`,
    /// [`crate::transition`]).
    Open,
    /// It closes: the current accumulation (the lower side's composite) mixed with the second
    /// (the upper side's), which is dropped.
    Close(Close),
    /// A nested group opens (6D Decision 11): a transparent accumulation of the group's size
    /// becomes the current one, its frame the group's; the parent's is kept as it is.
    Push(&'a Group),
    /// The group closes: its accumulation, a premultiplied picture of the group's size shown
    /// at its display size, is drawn as layer `l` with its stage chain onto the parent's
    /// accumulations [`Onto`] names (none: its draw was refused, it is dropped undrawn), and
    /// dropped; the parent's is current again.
    Pop(&'a Layer, &'a Group, &'a StageChain, Option<Onto>),
}

/// A group being walked: its layer and what drawing it needs once its children are done.
struct Opened<'a> {
    layer: &'a Layer,
    group: Group,
    chain: StageChain,
    /// The group layer's step in its parent's schedule.
    step: Step,
    /// The accumulations charged to the frame's [`Budget`] (0 when walked for skips alone).
    charged: u32,
    /// The bytes held in the frame's [`Ledger`] while it is open (its pairs), and its own
    /// draw's intermediates.
    held: u64,
    pop: u64,
    /// Its side of a transition and where its own skips start ([`settle`], at its pop).
    side: (bool, usize),
}

/// One level of the walk's explicit stack: a timeline's layers (the plan's, or a group's
/// children) and where the walk is in them.
struct Level<'a> {
    layers: &'a [Layer],
    steps: Vec<Step>,
    next: usize,
    /// The level's frame (timeline) resolution and accumulation size.
    frame: Resolution,
    out: Size,
    /// Whether its layers are drawn: a group whose side weighs 0 (or inside one) is walked
    /// for its skips alone, as such a layer's picture is still fetched.
    drawing: bool,
    /// The group whose children this is (`None` at the top).
    group: Option<Opened<'a>>,
    /// Whether a transition is open in it.
    open: bool,
}

impl<'a> Level<'a> {
    fn new(layers: &'a [Layer], frame: Resolution, out: Size, drawing: bool) -> Level<'a> {
        Level {
            layers,
            steps: schedule(layers),
            next: 0,
            frame,
            out,
            drawing,
            group: None,
            open: false,
        }
    }
}

/// The layer walk both compositors share (spec §2.7): bottom layer first, `draw` is called for
/// each clip and image layer with a readable picture and its stage chain (effects, then the
/// mask, 6D Decision 5), for each adjustment layer that changes something ([`adjust::build`],
/// built for the current accumulation's frame and size: inside a group, the group's), and
/// around each nested group's children (`Push`, then `Pop` with the group's chain, 6D
/// Decision 11, [`crate::group`]); everything left out is returned in order. Groups nest
/// through an explicit stack of levels, never Rust recursion; the provider is told each
/// level's frame and size as the walk enters and leaves it ([`PictureProvider::nest`]).
/// Transitions follow [`crate::transition::schedule`], per level: `Open` before a
/// transition's lower layer, `Close` after its upper one (whether or not either is drawn),
/// each layer onto the accumulations its step names, and a side whose weight is 0 not drawn
/// (its picture is still fetched and its skips reported; a group's children are walked for
/// theirs). Layers this build cannot draw (other kinds) are `LAYER_UNAVAILABLE` (`reason:
/// notYet`), as is each side of a transition of a kind it does not draw (with `transition` and
/// `transitionKind`; drawn as a cut at the midpoint; a side that does not show reports no
/// part of itself, [`settle`]); a layer without a source (a group
/// without children) is `noSource`; a group past [`MAX_DEPTH`] timelines is `NESTED_CYCLE`,
/// and one past the frame's group budget ([`crate::group::Budget`], checked before anything is
/// allocated) `MEDIA_LIMIT {limit: groupMemory}`; the provider's issues keep their codes;
/// unreadable pictures are `UNSUPPORTED_PIXEL_FORMAT`. A clip with `frame_blend: Blend` is
/// drawn from its two frames around its source time ([`blend_frames`], 6D Decision 26), both
/// charged. A layer that is not drawn gets exactly
/// one skip, `drawn` false; the effects and mask the chain of a drawn layer leaves out (kinds
/// no stage knows: `notYet` with the effect's kind; a LUT or matte the provider could not
/// give: `LUT_INVALID`, `MATTE_MISSING`, with the mask's matte) are each reported with
/// `drawn: true`. A layer that lands nowhere (its placement is `None`) is not drawn and has no
/// skip at all: it is not in the frame, and its LUTs and matte are not fetched when that is
/// known before its picture (a provider's issue with its picture is still its one skip); a
/// group that lands nowhere is not walked.
pub(crate) fn walk<E>(
    plan: &FramePlan,
    src: &mut dyn PictureProvider,
    out: Size,
    mut draw: impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(Vec<Skipped>, u64), E> {
    let mut st = State {
        nesting: Nesting {
            src,
            root: (plan.resolution, out),
            away: false,
        },
        skips: Vec::new(),
        budget: Budget::default(),
        ledger: Ledger::default(),
    };
    let mut stack = vec![Level::new(&plan.layers, plan.resolution, out, true)];
    // The root's upper pair is charged up front when a transition opens in it, as a group's.
    st.ledger = Ledger::new(out, stack[0].steps.iter().any(|s| s.open));
    levels(plan, out, &mut stack, &mut st, &mut draw)?;
    Ok((std::mem::take(&mut st.skips), st.ledger.peak()))
}

/// What the walk carries across levels.
struct State<'s> {
    nesting: Nesting<'s>,
    skips: Vec<Skipped>,
    /// The groups' accumulations ([`Budget`]: the cheap early refusal from the plan).
    budget: Budget,
    /// The frame's working set ([`Ledger`]: every texture, the cap that bounds the frame).
    ledger: Ledger,
}

/// The walk's loop over its explicit `stack` of levels (see [`walk`]).
fn levels<'a, E>(
    plan: &'a FramePlan,
    out: Size,
    stack: &mut Vec<Level<'a>>,
    st: &mut State<'_>,
    draw: &mut impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(), E> {
    while let Some(level) = stack.last_mut() {
        let layers = level.layers;
        let Some(l) = layers.get(level.next) else {
            // The level is done: a group is drawn onto its parent.
            let done = stack.pop().expect("the level just read");
            let Some(g) = done.group else {
                break;
            };
            let parent = stack.last().expect("a group has a parent level");
            st.nesting.nest(parent.frame, parent.out);
            let mut shown = g.side.0;
            if let (true, Some(onto)) = (done.drawing, g.step.onto) {
                // Its children's uploads may have taken the room its draw had at its push.
                let onto = match st.ledger.take(0, g.pop) {
                    Ok(()) => Some(onto),
                    Err(bytes) => {
                        let cap = st.ledger.cap();
                        st.skips.push(over_memory(g.layer, bytes, cap));
                        shown = false;
                        None
                    }
                };
                draw(Draw::Pop(g.layer, &g.group, &g.chain, onto))?;
            }
            // Its draw outcome is known only now: its skips settle here.
            settle(g.layer, (shown, g.side.1), st);
            st.budget.give(g.group.size, g.charged);
            st.ledger.free(g.held);
            if let (true, Some(c)) = (parent.drawing, g.step.close) {
                close(stack, c, draw)?;
            }
            continue;
        };
        let (step, drawing, frame, at) = (
            level.steps[level.next],
            level.drawing,
            level.frame,
            level.out,
        );
        level.next += 1;
        // The layer's own skips start here; they settle once its draw outcome is known.
        let before = st.skips.len();
        let side = (drawing && step.onto.is_some(), before);
        if step.open && drawing {
            level.open = true;
            draw(Draw::Open)?;
        }
        let open = stack.last().is_some_and(|v| v.open);
        if l.kind == ItemKind::Nested {
            let at_level = At {
                step,
                drawing,
                open,
                depth: stack.len(),
                frame,
                out: at,
            };
            let entered = enter(l, at_level, plan, out, side, st);
            if let Some(next) = entered {
                let opened = next.group.as_ref().expect("a group level");
                if next.drawing {
                    draw(Draw::Push(&opened.group))?;
                }
                st.nesting.nest(opened.group.frame, opened.group.size);
                stack.push(next);
                // Its close comes after its children.
                continue;
            }
            settle(l, side, st);
        } else {
            let at_level = At {
                step,
                drawing,
                open,
                depth: stack.len(),
                frame,
                out: at,
            };
            layer(l, at_level, st, draw)?;
            settle(l, side, st);
        }
        if let (true, Some(c)) = (drawing, step.close) {
            close(stack, c, draw)?;
        }
    }
    Ok(())
}

/// Settles layer `l`'s skips (those from index `before` on; a group's children's are left as
/// they are) once its draw outcome is known: `shown` when its step draws it. A layer not
/// drawn for its own reason keeps exactly one skip, that reason (the first; its parts are
/// dropped). A side of a transition of a kind this build does not draw (arch D47, #314: a
/// pack's, until 8H) gets `LAYER_UNAVAILABLE {reason: notYet, transition, transitionKind}`,
/// `drawn` when the side shows (the cut at the midpoint, [`crate::transition`]); a side that
/// does not show reports no part of itself. A layer that lands nowhere has no skip.
fn settle(l: &Layer, (shown, before): (bool, usize), st: &mut State<'_>) {
    let tail: Vec<Skipped> = st.skips.drain(before..).collect();
    let failed = tail.iter().any(|s| s.item == l.item && !s.drawn);
    let pack = l
        .transition
        .as_ref()
        .filter(|t| t.kind.builtin().is_none() && !never_placed(l));
    let parts = !failed && (shown || pack.is_none());
    let mut whole = false;
    for s in tail {
        let keep = s.item != l.item || if s.drawn { parts } else { !whole };
        whole |= s.item == l.item && !s.drawn;
        if keep {
            st.skips.push(s);
        }
    }
    let Some(t) = pack.filter(|_| !failed) else {
        return;
    };
    let details = json!({ "reason": "notYet", "transition": t.id, "transitionKind": t.kind });
    st.skips.push(Skipped {
        drawn: shown,
        ..skipped(l, "LAYER_UNAVAILABLE", details)
    });
}

/// Closes the innermost level's open transition.
fn close<E>(
    stack: &mut [Level<'_>],
    c: Close,
    draw: &mut impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(), E> {
    let level = stack.last_mut().expect("a level");
    level.open = false;
    draw(Draw::Close(c))
}

/// Where a layer is met: its step, whether its level draws and has a transition open, the
/// level's depth (the root is 1), frame and accumulation size.
#[derive(Clone, Copy)]
struct At {
    step: Step,
    drawing: bool,
    open: bool,
    depth: usize,
    frame: Resolution,
    out: Size,
}

impl At {
    /// How many times a layer drawn here is drawn: twice onto both accumulations of an open
    /// transition.
    fn draws(&self) -> u64 {
        if self.open && self.step.onto == Some(Onto::All) {
            2
        } else {
            1
        }
    }
}

/// `MEDIA_LIMIT {limit: gpuMemory, bytes, budget}`: past the frame's memory cap.
fn over_memory(l: &Layer, bytes: u64, cap: u64) -> Skipped {
    skipped(
        l,
        "MEDIA_LIMIT",
        json!({ "limit": "gpuMemory", "bytes": bytes, "budget": cap }),
    )
}

/// One layer that is not a group, met `at` (drawn, or walked for its skips alone). A draw that
/// would take the frame past its memory cap is not drawn (`MEDIA_LIMIT {limit: gpuMemory}`).
fn layer<E>(
    l: &Layer,
    at: At,
    st: &mut State<'_>,
    draw: &mut impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(), E> {
    let onto = at.step.onto.filter(|_| at.drawing);
    let src = &mut *st.nesting.src;
    if l.kind == ItemKind::Adjustment {
        let res = Resources::fetch(l, src);
        let (adjustment, issues) = adjust::build(l, at.frame, at.out, &res);
        if let (Some(a), Some(onto)) = (&adjustment, onto) {
            // Its stage inputs (LUTs, the mask's matte) stay for the frame; its effect and
            // mask chains' passes for the draw.
            let mask = a.mask.as_ref();
            let uploads = at.draws() * (input_bytes(&a.chain) + mask.map_or(0, input_bytes));
            let passes = stage_bytes(&a.chain) + mask.map_or(0, stage_bytes);
            if let Err(bytes) = st.ledger.take(uploads, passes) {
                st.skips.push(over_memory(l, bytes, st.ledger.cap()));
                return Ok(());
            }
            // Drawn (if invisibly): its parts left out are reported.
            st.skips
                .extend(issues.into_iter().map(|c| part_skipped(l, c)));
            return draw(Draw::Adjust(a, onto));
        }
        st.skips
            .extend(issues.into_iter().map(|c| part_skipped(l, c)));
        return Ok(());
    }
    // Captions (6D Task 20) and graphics (Lottie, Task 23) are asked of the provider too: one
    // that has no picture for them answers `notYet` itself.
    let drawable = matches!(
        l.kind,
        ItemKind::Clip | ItemKind::Image | ItemKind::Caption | ItemKind::Graphic
    );
    if !drawable || l.children.is_some() {
        st.skips.push(skipped(
            l,
            "LAYER_UNAVAILABLE",
            json!({ "reason": "notYet" }),
        ));
        return Ok(());
    }
    // A caption's picture is its own raster (6D Task 20): it reads no asset.
    if l.source.is_none() && l.kind != ItemKind::Caption {
        st.skips.push(skipped(
            l,
            "LAYER_UNAVAILABLE",
            json!({ "reason": "noSource" }),
        ));
        return Ok(());
    }
    // Before the picture, which holds the provider; none for a layer that lands nowhere (its
    // picture's issues are still reported).
    let res = if never_placed(l) {
        Resources::default()
    } else {
        Resources::fetch(l, src)
    };
    // One picture, or a blended clip's two frames (6D Decision 26, [`blend_frames`]).
    let pair = match blend_frames::fetch(l, src) {
        Ok(pair) => pair,
        Err(issue) => {
            st.skips.push(skipped(l, &issue.code, issue.details));
            return Ok(());
        }
    };
    let pair = match blend_frames::settle(pair) {
        Ok(pair) => pair,
        Err(details) => {
            st.skips
                .push(skipped(l, "UNSUPPORTED_PIXEL_FORMAT", details));
            return Ok(());
        }
    };
    let pic = &pair.a;
    let size = pic.size();
    let (display, rotation, part) = (pic.display(), pic.rotation(), pic.part());
    let Some(context) = context(l, size, display, rotation, part, at.frame, at.out) else {
        return Ok(());
    };
    let (chain, issues) = StageChain::build(l, context, &res);
    if onto.is_some() {
        // Its uploads (a blended clip's second frame too) stay for the frame; its
        // intermediates (and the mix's) for the draw.
        let uploads = upload_bytes(size) + blend_frames::upload_bytes(&pair);
        let uploads = at.draws() * (uploads + input_bytes(&chain));
        let draw = draw_bytes(size, &chain, at.out) + blend_frames::transient_bytes(&pair);
        if let Err(bytes) = st.ledger.take(uploads, draw) {
            st.skips.push(over_memory(l, bytes, st.ledger.cap()));
            return Ok(());
        }
    }
    // Only a drawn layer reports what of it is left out.
    st.skips
        .extend(issues.into_iter().map(|c| part_skipped(l, c)));
    if let Some(onto) = onto {
        draw(Draw::Layer(l, &pair, &chain, onto))?;
        if l.kind == ItemKind::Caption {
            quads::draw(l, at, onto, &res, st, draw)?;
        }
    }
    // What its picture left out (an SVG's unpinned text), as part skips of the drawn layer.
    let notes = st.nesting.src.notes(l);
    st.skips.extend(notes.into_iter().map(|i| Skipped {
        drawn: true,
        ..skipped(l, &i.code, i.details)
    }));
    Ok(())
}
