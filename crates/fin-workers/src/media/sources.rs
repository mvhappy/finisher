//! Source pictures for the compositor: each clip layer's asset through the manifest, its
//! open [`FrameReader`](fin_codecs::FrameReader) (kept by the warm worker), and the nearest
//! frame at the layer's source time (`frame_at`, spec §10.2). A `SourceProvider`: `media.look`
//! reaches it through [`Pictures`](super::pictures::Pictures), which hands it the clip layers
//! (6D Decision 23).
//!
//! Colour: the container's tags (`colr`) win field by field over the bitstream's, and
//! untagged fields follow spec §10.1's rule (`resolve_defaults`).
//!
//! **What a layer reads** is [`LayerReads`]: by default ([`Sources::new`]) originals only, so a
//! source an export (6E) builds never puts a proxy in place of a missing original. A look opts
//! in to [`LayerReads::ProxyFirst`] (owner answer 4, spec §26.7): the listed `1080` proxy is read
//! while the original is the file the manifest describes, **stands in** for an original that is
//! gone (`null` in the manifest, or not found at its path or cloud-only when the layer asks: the
//! frame then carries an `originalOffline` notice), and is passed over for an original the opener
//! refuses for any other reason (another size, mtime or file id, now a link, outside `--replay`,
//! or an I/O error such as EACCES): that layer reads the original, which reports
//! `ORIGINALS_MISSING` with the opener's own reason. An unreadable original is not "offline": under
//! Landlock a save by rename, a mode-000 file, an ACL denial or EMFILE all look like `io`, and
//! drawing a possibly stale proxy over them would hide the fault. Telling these apart opens the
//! original's path once per frame through the no-follow opener (no decode, no caching); a proxy's
//! frames are planned from its `table.bin` alone.
//!
//! **Who builds the provider** is [`SourceMode`] (6E plan Task 10): a look
//! ([`Sources::new`], reading as its [`LayerReads`] say) or an export ([`Sources::render`]),
//! which reads originals only whatever `reads` is set to: a proxy never stands in for an
//! original in an export (owner answer 4), and A4's substitution opt-in is never taken there.
//!
//! **Frame blending** (6D Decision 26): a clip with `frameBlend: blend` gets the two frames
//! around its source time ([`Sources::frame_pair`], `frame_pair_at` on the same table the
//! nearest frame comes from, kept inside the clip's source range `source.in`…`source.out`),
//! both decoded through the same open reader (the earlier first, so a run decodes forward);
//! the earlier is copied out of the reader's cache for the frame, since the compositor holds
//! both at once. A later frame that does not decode (or has another size) leaves one frame
//! drawn alone. A proxy keeps one frame per original frame (spec §7.1), so it blends the same
//! pair with the same weight; a proxy is used only when both its frames decode. A source
//! time outside the original's frames is recorded in [`Sources::out_of_range`] whether the
//! layer draws one frame or a pair.

use std::time::Instant;

use fin_codecs::{DecodedFrame, ProbeResult};
use fin_compositor::{FramePair, LayerIssue, Picture, SourceFrame, SourceProvider};
use fin_core::Rational;
use fin_core::eval::{Layer, SourceRef};
use fin_media::jobs::{
    LayerReads, LookNotice, LookProxyFallback, LookSource, ManifestAsset, ManifestProxy,
    RenderManifest,
};
use fin_media::{ChromaSiting, ColourTags, Matrix, Primaries, Transfer, VideoCodec};
use serde_json::json;

use super::open_cache::{Entry, Got, OpenCache, absent, missing};
use super::pairs::{Pick, decode};
use super::proxy_source::{LOOK_TIER, Refusal};

/// What a provider is built for (module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceMode {
    /// `media.look`: the job's [`LayerReads`].
    #[default]
    Look,
    /// `media.render`: originals only, never a proxy, whatever [`Sources::reads`] says; every
    /// skip then goes through `export::severity` (`render_video.rs`).
    Render,
}

impl SourceMode {
    /// What a layer may read in this mode when the job asks for `asked`.
    pub fn reads(self, asked: LayerReads) -> LayerReads {
        match self {
            SourceMode::Look => asked,
            SourceMode::Render => LayerReads::Originals,
        }
    }
}

/// One frame's view of the worker's sources.
pub struct Sources<'a> {
    pub manifest: &'a RenderManifest,
    pub cache: &'a mut OpenCache,
    pub caps: &'a ProbeResult,
    /// Sources opened and reused while rendering (each layer that asked counts once per frame).
    pub opened: u32,
    pub reused: u32,
    /// The presented frame index each drawn layer got, by item id (a blended clip's: the
    /// earlier of its two frames, or the one frame it drew alone).
    pub chosen: Vec<(String, usize)>,
    /// Microseconds spent getting each source picture (decoding, or the reader's cache), with
    /// the decoder's backend: one entry per drawn layer.
    pub decodes: Vec<(&'static str, u64)>,
    /// The first source this frame decoded from: its codec and the decoder's backend.
    pub first_decode: Option<(VideoCodec, &'static str)>,
    /// Whether that decoder runs on hardware: the decoded frame's word, so the decoder that
    /// opened (after a fallback too), never the first candidate's.
    pub first_decode_hw: Option<bool>,
    /// What a layer may read: [`LayerReads::Originals`] unless the job opts in (module docs).
    pub reads: LayerReads,
    /// Layers this frame drew from a proxy.
    pub proxied: u32,
    /// Assets whose listed proxy could not be used, once each, in the order met.
    pub fallbacks: Vec<LookProxyFallback>,
    /// Assets whose proxy stood in for an original that is gone, once each, in the order met.
    pub notices: Vec<LookNotice>,
    /// What the provider is for: [`SourceMode::Render`] overrides `reads`.
    pub mode: SourceMode,
    /// Layers whose source time fell outside their original's frames (spec §10.2: the first
    /// or last frame is drawn), with that time; an export reports `SOURCE_OUT_OF_RANGE`.
    pub out_of_range: Vec<(String, Rational)>,
    /// The earlier frame of the last blended pair, copied out of its reader (module docs).
    held: Option<DecodedFrame>,
}

/// The original of a layer whose asset lists a proxy, as the layer asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Original {
    /// The file the manifest describes.
    There,
    /// Not on this machine now: the proxy stands in for it.
    Gone,
    /// Another file, or one the opener refuses for any reason but not-found or cloud-only (an
    /// I/O error included): the original's own path reports it, and no proxy is read.
    Changed,
}

impl<'a> Sources<'a> {
    pub fn new(
        manifest: &'a RenderManifest,
        cache: &'a mut OpenCache,
        caps: &'a ProbeResult,
    ) -> Self {
        Sources {
            manifest,
            cache,
            caps,
            opened: 0,
            reused: 0,
            chosen: Vec::new(),
            decodes: Vec::new(),
            first_decode: None,
            first_decode_hw: None,
            reads: LayerReads::default(),
            proxied: 0,
            fallbacks: Vec::new(),
            notices: Vec::new(),
            mode: SourceMode::Look,
            out_of_range: Vec::new(),
            held: None,
        }
    }

    /// An export's provider: [`SourceMode::Render`], originals only.
    pub fn render(
        manifest: &'a RenderManifest,
        cache: &'a mut OpenCache,
        caps: &'a ProbeResult,
    ) -> Self {
        Sources {
            mode: SourceMode::Render,
            ..Sources::new(manifest, cache, caps)
        }
    }

    /// Whether `asset`'s original is there, gone or changed (module docs). A manifest with no
    /// original is gone; otherwise the opener decides: only not found and cloud-only are gone,
    /// anything else (changed facts, a link, a path outside `--replay`, an I/O error) is changed.
    fn original(&self, asset: &ManifestAsset) -> Original {
        // An original the host refused (its path leaves the project folder, its content is not
        // the model's) is never stood in for: what a proxy of it holds is that file's too. One
        // the host could not reach because it is not local (`cloudOnly`) is merely gone: its
        // proxy may stand in (owner answer 4).
        let o = match self.cache.inputs().file(&asset.input) {
            Ok(o) => o,
            Err(Some("cloudOnly") | None) => return Original::Gone,
            Err(Some(_)) => return Original::Changed,
        };
        match o.open() {
            Ok(_) => Original::There,
            Err(r) if matches!(r.reason, "notFound" | "cloudOnly") => Original::Gone,
            Err(_) => Original::Changed,
        }
    }

    /// Where this frame's pictures came from (`LookFrame.source`).
    pub fn source(&self) -> LookSource {
        if self.proxied > 0 {
            LookSource::Proxy
        } else {
            LookSource::Original
        }
    }

    /// Opens the `1080` proxy of `asset` and checks that the frames `time` picks on it decode
    /// (the pair around it when `blend`); the frames it reads. `None`: the layer reads the
    /// original (the reason recorded once).
    fn pick_proxy(
        &mut self,
        asset: &ManifestAsset,
        p: &ManifestProxy,
        s: &SourceRef,
        blend: bool,
    ) -> Option<Pick> {
        let refused = |this: &mut Self, r: Refusal| {
            if !this.fallbacks.iter().any(|f| f.asset == asset.asset) {
                this.fallbacks.push(LookProxyFallback {
                    asset: asset.asset.clone(),
                    reason: r.reason().into(),
                });
            }
            None
        };
        let Some(dir) = self
            .cache
            .inputs()
            .dir(&p.input)
            .map(|d| d.path().to_path_buf())
        else {
            return refused(self, Refusal::Missing);
        };
        match self.cache.get_proxy(asset, p, &dir, self.caps) {
            Ok(Got::Opened) => self.opened += 1,
            Ok(Got::Reused) => self.reused += 1,
            Err(r) => return refused(self, r),
        }
        let (reader, side) = self.cache.last_proxy()?;
        let pick = Pick::at(&side.table, s, blend);
        // A proxy frame that does not decode is not worth a layer: the original is read.
        let mut decodes = |i: usize| reader.frame(i).is_ok();
        if decodes(pick.a) && (pick.b == pick.a || decodes(pick.b)) {
            Some(pick)
        } else {
            refused(self, Refusal::Decode)
        }
    }

    /// The proxy frames `pick` of the entry [`pick_proxy`](Self::pick_proxy) just opened.
    fn proxy_frames(&mut self, item: &str, pick: Pick) -> Result<FramePair<'_>, LayerIssue> {
        self.proxied += 1;
        let (reader, side) = self
            .cache
            .last_proxy()
            .ok_or_else(|| missing(item, "proxy", None))?;
        let video = reader
            .info()
            .video
            .clone()
            .ok_or_else(|| missing(item, "noVideo", None))?;
        let backend = reader.backend().0;
        let mut micros = 0;
        // `pick_proxy` decoded these frames: they come from the reader's cache (which keeps
        // `FRAME_BUDGET / 4`, several frames at any size the decoder accepts), not decoded
        // again (measured at 1080p, debug build: about 1 µs a lookup against 14 ms for the
        // check's decode; the copy of `a` about 1 ms).
        let got = decode(reader, &mut self.held, pick, &mut micros);
        self.decodes.push((backend, micros));
        let drawn = got.as_ref().map_or(pick.a, |g| g.2.a);
        self.chosen.push((item.to_owned(), drawn));
        let (a, b, pick) = got.map_err(|e| decode_issue(item, e))?;
        if self.first_decode.is_none() {
            (self.first_decode, self.first_decode_hw) = (Some((video.codec, backend)), Some(a.hw));
        }
        // The proxy is tagged BT.709 SDR (tone mapped when it was made); the original's
        // rotation and pixel aspect are applied from the entry (not baked into the pixels),
        // and its display size is the base box (a smaller proxy lands where the original
        // does, `fit: none` included).
        let [a, b] = [a, b].map(|f| {
            let colour = merge(video.colour, f.colour).resolve_defaults(f.size.height);
            Picture::Yuv(SourceFrame {
                hdr: None,
                rotation: side.rotation,
                pixel_aspect: side.pixel_aspect,
                display: Some(side.display),
                ..planes(f, colour)
            })
        });
        Ok(FramePair { a, b, w: pick.w })
    }

    /// The frames of clip layer `l`: its nearest frame, or (`blend`) the pair around its source
    /// time (module docs), from the proxy a look may read or from the original.
    fn frames(&mut self, l: &Layer, blend: bool) -> Result<FramePair<'_>, LayerIssue> {
        let s = l
            .source
            .as_ref()
            .ok_or_else(|| missing(&l.item, "noSource", None))?;
        let asset = self
            .manifest
            .asset(&s.asset)
            .ok_or_else(|| missing(&s.asset, "notInManifest", None))?;
        if let Some(p) = asset.proxy_for(self.mode.reads(self.reads), LOOK_TIER) {
            let original = self.original(asset);
            if original != Original::Changed
                && let Some(pick) = self.pick_proxy(asset, p, s, blend)
            {
                if original == Original::Gone
                    && !self.notices.iter().any(|n| n.asset == asset.asset)
                {
                    self.notices
                        .push(LookNotice::original_offline(&asset.asset));
                }
                return self.proxy_frames(&l.item, pick);
            }
        }
        let original = match self.cache.inputs().file(&asset.input) {
            Ok(o) => o.clone(),
            Err(Some(why)) => {
                let (message, mut details) = absent(&asset.asset, Some(why));
                details["message"] = json!(message);
                return Err(LayerIssue {
                    code: "ORIGINALS_MISSING".into(),
                    details,
                });
            }
            Err(None) => return Err(missing(&s.asset, "missing", None)),
        };
        let (entry, got) = self.cache.get(asset, &original, self.caps);
        match got {
            Got::Opened => self.opened += 1,
            Got::Reused => self.reused += 1,
        }
        let reader = match entry {
            Entry::Failed(issue) => return Err(issue.clone()),
            Entry::Open(o) => &mut o.reader,
        };
        let video = reader
            .info()
            .video
            .clone()
            .ok_or_else(|| missing(&s.asset, "noVideo", None))?;
        let pick = Pick::at(reader.table(), s, blend);
        if pick.out_of_range {
            self.out_of_range.push((l.item.clone(), s.time));
        }
        let backend = reader.backend().0;
        let mut micros = 0;
        let got = decode(reader, &mut self.held, pick, &mut micros);
        self.decodes.push((backend, micros));
        let drawn = got.as_ref().map_or(pick.a, |g| g.2.a);
        self.chosen.push((l.item.clone(), drawn));
        let (a, b, pick) = got.map_err(|e| decode_issue(&s.asset, e))?;
        if self.first_decode.is_none() {
            (self.first_decode, self.first_decode_hw) = (Some((video.codec, backend)), Some(a.hw));
        }
        // An OS-tone-mapped frame keeps its BT.709 SDR tags and drops the HDR metadata.
        let [a, b] = [a, b].map(|f| {
            Picture::Yuv(SourceFrame {
                hdr: super::scale::hdr_of(f, &video),
                rotation: video.rotation,
                pixel_aspect: video.pixel_aspect,
                display: None,
                ..planes(f, super::scale::colour_of(f, &video))
            })
        });
        Ok(FramePair { a, b, w: pick.w })
    }

    /// A blended clip's two frames around its source time (6D Decision 26, module docs).
    pub fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        self.frames(l, true)
    }
}

/// `f`'s planes with colour `colour`, unrotated, square pixels, no HDR metadata.
fn planes(f: &DecodedFrame, colour: ColourTags) -> SourceFrame<'_> {
    SourceFrame {
        format: f.format,
        size: f.size,
        planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
        strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
        colour,
        hdr: None,
        rotation: fin_media::Rotation::R0,
        pixel_aspect: Rational::from_int(1),
        display: None,
    }
}

/// Container tags over bitstream tags, field by field; the range is the container's when it
/// tags anything.
pub(super) fn merge(container: ColourTags, stream: ColourTags) -> ColourTags {
    let tagged = container.primaries != Primaries::Unknown
        || container.transfer != Transfer::Unknown
        || container.matrix != Matrix::Unknown;
    ColourTags {
        primaries: if container.primaries != Primaries::Unknown {
            container.primaries
        } else {
            stream.primaries
        },
        transfer: if container.transfer != Transfer::Unknown {
            container.transfer
        } else {
            stream.transfer
        },
        matrix: if container.matrix != Matrix::Unknown {
            container.matrix
        } else {
            stream.matrix
        },
        range: if tagged {
            container.range
        } else {
            stream.range
        },
        siting: if container.siting != ChromaSiting::Unknown {
            container.siting
        } else {
            stream.siting
        },
    }
}

/// Microseconds since `started`, saturating.
pub(super) fn micros_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn decode_issue(asset: &str, e: fin_core::CoreError) -> LayerIssue {
    let mut details = match e.details {
        serde_json::Value::Object(m) => serde_json::Value::Object(m),
        _ => json!({}),
    };
    details["asset"] = json!(asset);
    details["message"] = json!(e.message);
    LayerIssue {
        code: e.code,
        details,
    }
}

impl SourceProvider for Sources<'_> {
    fn frame(&mut self, l: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
        match self.frames(l, false)?.a {
            Picture::Yuv(f) => Ok(f),
            Picture::Rgba(_) | Picture::Part(_) => unreachable!("clip frames are decoded video"),
        }
    }
}

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;
