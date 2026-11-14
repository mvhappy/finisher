//! The compositor's picture provider for `media.look` (6D Decision 23): one source module per
//! picture kind behind one [`PictureProvider`], dispatched by the layer's kind (and, for image
//! layers, the manifest's asset kind). Clip layers read their frames through [`Sources`] as in
//! 6A; images (`images.rs`), SVG (`svgs.rs`), Lottie templates (`lotties.rs`), captions
//! (`captions_src.rs`), mattes (`mattes.rs`) and LUTs (`luts.rs`) each fill their own module
//! as their 6D task lands, answering `LAYER_UNAVAILABLE {reason: notYet}` until then.
//! Adjustment and nested layers have no picture a provider gives (the compositor makes groups
//! itself, 6D Decision 3).

use std::sync::Arc;

use fin_compositor::{LayerIssue, Lut3d, Picture, PictureProvider, SourceFrame, SourceProvider};
use fin_core::AssetKind;
use fin_core::eval::{ItemKind, Layer, MaskPlan};
use serde_json::json;

use super::sources::Sources;
use super::{captions_src, images, lotties, luts, mattes, svgs};

/// `LAYER_UNAVAILABLE {reason: notYet}`: a picture kind whose source module has not landed.
pub(super) fn not_yet() -> LayerIssue {
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "notYet" }),
    }
}

/// One frame's pictures: the clip sources and the other kinds' modules.
pub struct Pictures<'a> {
    pub sources: Sources<'a>,
}

impl<'a> Pictures<'a> {
    pub fn new(sources: Sources<'a>) -> Self {
        Pictures { sources }
    }
}

impl PictureProvider for Pictures<'_> {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        match l.kind {
            ItemKind::Clip => self.sources.frame(l).map(Picture::Yuv),
            ItemKind::Image => {
                let kind = l
                    .source
                    .as_ref()
                    .and_then(|s| self.sources.manifest.asset(&s.asset))
                    .map(|a| a.kind);
                if kind == Some(AssetKind::Svg) {
                    svgs::picture(self.sources.manifest, l)
                } else {
                    images::picture(self.sources.manifest, l)
                }
            }
            ItemKind::Graphic => lotties::picture(self.sources.manifest, l),
            ItemKind::Caption => captions_src::picture(l),
            ItemKind::Adjustment | ItemKind::Nested => Err(not_yet()),
        }
    }

    fn matte(&mut self, l: &Layer, mask: &MaskPlan) -> Result<SourceFrame<'_>, LayerIssue> {
        mattes::matte(self.sources.manifest, l, mask)
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        luts::lut(self.sources.manifest, asset)
    }
}
