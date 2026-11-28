//! The compositor's picture provider for `media.look` (6D Decision 23): one source module per
//! picture kind behind one [`PictureProvider`], dispatched by the layer's kind (and, for image
//! layers, the manifest's asset kind). Clip layers read their frames through [`Sources`] as in
//! 6A (a blended clip's pair too, 6D Decision 26); images (`images.rs`), SVG (`svgs.rs`), Lottie templates (`lotties.rs`), captions
//! (`captions_src.rs`), mattes (`mattes.rs`) and LUTs (`luts.rs`) each fill their own module
//! as their 6D task lands, answering `LAYER_UNAVAILABLE {reason: notYet}` until then.
//! Adjustment and nested layers have no picture a provider gives (the compositor makes groups
//! itself, 6D Decision 3): a nested group's children come through this same provider, which
//! the walk tells the group's frame and target size while it draws them ([`Ctx::frame`],
//! [`Ctx::out`]). What a drawn layer's picture leaves out (an SVG's unpinned text, #275; an
//! image's colour drawn as sRGB, #128) is
//! asked once it is drawn ([`PictureProvider::notes`]) and reported as its part skips.
//!
//! Each module keeps its own `State` (its caches), held by the warm worker in [`States`] and
//! lent to the frame's `Pictures`; a module's picture borrows from its state. What every
//! module reads besides its state is the frame's [`Ctx`].

use std::sync::Arc;

use fin_compositor::{
    FramePair, LayerIssue, Lut3d, MattePicture, Picture, PictureProvider, SourceProvider,
};
use fin_core::eval::{ItemKind, Layer, MaskLayerPlan, MaskPlan, MaskSourcePlan};
use fin_core::model::Resolution;
use fin_core::{AssetKind, CoreError, Project};
use fin_media::Size;
use fin_media::jobs::{LayerReads, RenderManifest, SvgChecks, TemplateChecks};
use serde_json::json;

use super::bound::Inputs;
use super::fonts::Fonts;
use super::lottie_sizes::SizeAsk;
use super::sources::Sources;
use super::{captions_src, images, lotties, luts, mattes, svgs};

/// `LAYER_UNAVAILABLE {reason: notYet}`: a picture kind whose source module has not landed.
pub(super) fn not_yet() -> LayerIssue {
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "notYet" }),
    }
}

/// Every source module's state, kept by the warm worker between jobs.
#[derive(Default)]
pub(crate) struct States {
    pub images: images::State,
    pub svgs: svgs::State,
    pub lotties: lotties::State,
    pub captions: captions_src::State,
    pub mattes: mattes::State,
    pub luts: luts::State,
}

/// What a source module reads besides its own state.
#[allow(
    dead_code,
    reason = "each field is read as the source modules' tasks land"
)]
pub(super) struct Ctx<'a> {
    /// The job's manifest: every asset's originals.
    pub manifest: &'a RenderManifest,
    /// The job's inputs: where each asset's original is bound (`bound.rs`).
    pub inputs: &'a Inputs,
    /// The project's fonts (the measurer, and the bytes of the pinned faces captions and SVG
    /// text draw with).
    pub fonts: &'a Fonts,
    /// The job's snapshot of the project (a caption's request, 6D Task 20).
    pub project: &'a Project,
    /// Whether a layer may read a proxy (`--originals`: never).
    pub reads: LayerReads,
    /// The passing `media.svgCheck`s (`in/svg-checks.json`): an SVG draws only with one.
    pub svg_checks: &'a SvgChecks,
    /// The passing `media.templateCheck`s (`in/template-checks.json`): a template is loaded only
    /// with one of the same bytes.
    pub template_checks: &'a TemplateChecks,
    /// The job's questions to the host about a template's size class (#238), when it has a host.
    pub template_sizes: Option<&'a SizeAsk>,
    /// The output size (the job's effective size; inside a nested group, the group target's):
    /// with `frame`, the `out / timeline` factor of a picture's raster size (Decision 13's
    /// ladder, `fin_media::raster::ladder_size`).
    pub out: Size,
    /// The frame's (timeline) resolution, inside a nested group its timeline's: the space
    /// layer boxes and caption zones are in.
    pub frame: Resolution,
}

/// The passing checks a job's pictures draw with: a look's `in/svg-checks.json` and
/// `in/template-checks.json` (none: nothing of either kind is drawn). Every provider that draws
/// SVG or template layers through [`Pictures`] passes
/// its job's lists here: a look and an export (6E Task 19).
#[derive(Default)]
pub(crate) struct Checks {
    pub svgs: SvgChecks,
    pub templates: TemplateChecks,
    /// A template's size class with no verdict listed: asked of the host (#238).
    pub sizes: SizeAsk,
}

/// One frame's pictures: the clip sources and the other kinds' modules.
pub struct Pictures<'a> {
    pub sources: Sources<'a>,
    fonts: &'a Fonts,
    project: &'a Project,
    states: &'a mut States,
    checks: &'a Checks,
    inputs: Inputs,
    out: Size,
    frame: Resolution,
}

impl<'a> Pictures<'a> {
    /// One frame's pictures, rendered at `out` for a frame of `frame` (timeline) resolution.
    pub(crate) fn new(
        sources: Sources<'a>,
        fonts: &'a Fonts,
        project: &'a Project,
        states: &'a mut States,
        checks: &'a Checks,
        out: Size,
        frame: Resolution,
    ) -> Self {
        let inputs = sources.cache.inputs().clone();
        Pictures {
            sources,
            fonts,
            project,
            states,
            checks,
            inputs,
            out,
            frame,
        }
    }

    /// The `PLAN_MISMATCH` a caption of the frame met (6D Task 20): the look fails with it.
    pub(crate) fn take_fatal(&mut self) -> Option<CoreError> {
        self.states.captions.take_fatal()
    }
}

/// The frame's context, borrowing only the fields it names (so a module's state and the clip
/// sources stay free to borrow mutably beside it).
macro_rules! ctx {
    ($p:expr) => {
        Ctx {
            manifest: $p.sources.manifest,
            inputs: &$p.inputs,
            fonts: $p.fonts,
            project: $p.project,
            reads: $p.sources.mode.reads($p.sources.reads),
            svg_checks: &$p.checks.svgs,
            template_checks: &$p.checks.templates,
            template_sizes: Some(&$p.checks.sizes),
            out: $p.out,
            frame: $p.frame,
        }
    };
}

impl PictureProvider for Pictures<'_> {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let ctx = ctx!(self);
        let s = &mut *self.states;
        match l.kind {
            ItemKind::Clip => self.sources.frame(l).map(Picture::Yuv),
            ItemKind::Image => {
                let kind = l
                    .source
                    .as_ref()
                    .and_then(|s| ctx.manifest.asset(&s.asset))
                    .map(|a| a.kind);
                if kind == Some(AssetKind::Svg) {
                    svgs::picture(&mut s.svgs, &ctx, l)
                } else {
                    images::picture(&mut s.images, &ctx, l)
                }
            }
            ItemKind::Graphic => lotties::picture(&mut s.lotties, &ctx, l),
            ItemKind::Caption => captions_src::picture(&mut s.captions, &ctx, l),
            // Never asked: the compositor draws both itself (6D Decisions 10 and 11).
            // A generator is drawn by its pack's stage (8H; arch D47).
            ItemKind::Adjustment | ItemKind::Nested | ItemKind::Generator => Err(not_yet()),
        }
    }

    /// A blended clip's two frames (6D Decision 26) through [`Sources::frame_pair`]; any other
    /// kind is never asked (the walk asks clips only), and answers its one picture.
    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        if l.kind == ItemKind::Clip {
            return self.sources.frame_pair(l);
        }
        self.picture(l).map(FramePair::single)
    }

    /// A caption layer's word quads (6D Task 20), from the raster its picture was drawn from.
    fn quad(&mut self, l: &Layer, index: usize) -> Option<Picture<'_>> {
        if l.kind != ItemKind::Caption {
            return None;
        }
        captions_src::quad(&self.states.captions, l, index)
    }

    /// A nested group's children are drawn in its timeline's frame at its target's size (6D
    /// Decision 11): the source modules size their rasters and place caption zones by them.
    fn nest(&mut self, frame: Resolution, out: Size) {
        self.frame = frame;
        self.out = out;
    }

    fn matte(&mut self, l: &Layer, mask: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        let ctx = ctx!(self);
        mattes::matte(&mut self.states.mattes, &ctx, &mut self.sources, l, mask)
    }

    /// A mask list entry's matte (arch D47): read as the legacy mask's, its issues naming the
    /// entry.
    fn mask_matte(
        &mut self,
        l: &Layer,
        entry: &MaskLayerPlan,
    ) -> Result<Arc<MattePicture>, LayerIssue> {
        let MaskSourcePlan::Matte { matte, time } = &entry.source else {
            return Err(not_yet());
        };
        let ctx = ctx!(self);
        let state = &mut self.states.mattes;
        mattes::entry_matte(state, &ctx, &mut self.sources, l, &entry.id, matte, *time)
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        let ctx = ctx!(self);
        luts::lut(&mut self.states.luts, &ctx, asset)
    }

    /// An SVG layer's text left out (`FONT_UNPINNED`, `svgUnchecked {why: otherFaces}`; #275);
    /// an image's colour drawn as sRGB (`COLOUR_PROFILE_UNSUPPORTED`; #128).
    fn notes(&mut self, l: &Layer) -> Vec<LayerIssue> {
        if l.kind != ItemKind::Image {
            return Vec::new();
        }
        let mut notes = svgs::notes(&mut self.states.svgs, l);
        notes.extend(images::notes(&mut self.states.images, l));
        notes
    }
}
