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
//! **Frame blending** (6D Decision 26): a clip with `frameBlend: blend` gets the two frames
//! around its source time ([`Sources::frame_pair`], `frame_pair_at` on the same table the
//! nearest frame comes from), both decoded through the same open reader (the earlier first, so
//! a run decodes forward); the earlier is copied out of the reader's cache for the frame, since
//! the compositor holds both at once. A proxy keeps one frame per original frame (spec §7.1), so
//! it blends the same pair with the same weight; a proxy is used only when both its frames
//! decode.

use std::time::Instant;

use std::fs::File;

use fin_codecs::{DecodedFrame, FrameReader, ProbeResult};
use fin_compositor::{FramePair, LayerIssue, Picture, SourceFrame, SourceProvider};
use fin_core::Rational;
use fin_core::eval::Layer;
use fin_media::jobs::{
    LayerReads, LookNotice, LookProxyFallback, LookSource, ManifestAsset, ManifestProxy,
    RenderManifest,
};
use fin_media::{
    ChromaSiting, ColourTags, Matrix, Primaries, SampleTable, Transfer, VideoCodec, frame_at,
    frame_pair_at,
};
use serde_json::json;

use super::open_cache::{Entry, Got, OpenCache, missing, open_original_in};
use super::proxy_source::{LOOK_TIER, Refusal};

/// One frame's view of the worker's sources.
pub struct Sources<'a> {
    pub manifest: &'a RenderManifest,
    pub cache: &'a mut OpenCache,
    pub caps: &'a ProbeResult,
    /// Sources opened and reused while rendering (each layer that asked counts once per frame).
    pub opened: u32,
    pub reused: u32,
    /// The presented frame index each drawn layer got, by item id.
    pub chosen: Vec<(String, usize)>,
    /// Microseconds spent getting each source picture (decoding, or the reader's cache), with
    /// the decoder's backend: one entry per drawn layer.
    pub decodes: Vec<(&'static str, u64)>,
    /// The first source this frame decoded from: its codec and the decoder's backend.
    pub first_decode: Option<(VideoCodec, &'static str)>,
    /// What a layer may read: [`LayerReads::Originals`] unless the job opts in (module docs).
    pub reads: LayerReads,
    /// Layers this frame drew from a proxy.
    pub proxied: u32,
    /// Assets whose listed proxy could not be used, once each, in the order met.
    pub fallbacks: Vec<LookProxyFallback>,
    /// Assets whose proxy stood in for an original that is gone, once each, in the order met.
    pub notices: Vec<LookNotice>,
    /// The earlier frame of the last blended pair, copied out of its reader (module docs).
    held: Option<DecodedFrame>,
}

/// The frames a layer draws: `a` and `b` (the same index unless blended) and `b`'s weight.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pick {
    a: usize,
    b: usize,
    w: f32,
}

impl Pick {
    /// The nearest frame at `time` on `table`, or (`blend`) the pair around it.
    fn at(table: &SampleTable, time: Rational, blend: bool) -> Pick {
        if blend {
            let p = frame_pair_at(table, time);
            Pick {
                a: p.a,
                b: p.b,
                w: p.weight(),
            }
        } else {
            let a = frame_at(table, time).index;
            Pick { a, b: a, w: 0.0 }
        }
    }
}

/// Decodes `pick`'s frames from `reader` (`a` first), `a` copied into `held` when there are
/// two; the decode time is added to `micros`.
fn decode<'r>(
    reader: &'r mut FrameReader<File>,
    held: &'r mut Option<DecodedFrame>,
    pick: Pick,
    micros: &mut u64,
) -> Result<(&'r DecodedFrame, &'r DecodedFrame), fin_core::CoreError> {
    let started = Instant::now();
    if pick.a == pick.b {
        let f = reader.frame(pick.a);
        *micros += micros_since(started);
        let f = f?;
        return Ok((f, f));
    }
    let a = reader.frame(pick.a).map(Clone::clone);
    let a = match a {
        Ok(a) => held.insert(a),
        Err(e) => {
            *micros += micros_since(started);
            return Err(e);
        }
    };
    let b = reader.frame(pick.b);
    *micros += micros_since(started);
    Ok((a, b?))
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
            reads: LayerReads::default(),
            proxied: 0,
            fallbacks: Vec::new(),
            notices: Vec::new(),
            held: None,
        }
    }

    /// Whether `asset`'s original is there, gone or changed (module docs). A manifest with no
    /// original is gone; otherwise the opener decides: only not found and cloud-only are gone,
    /// anything else (changed facts, a link, a path outside `--replay`, an I/O error) is changed.
    fn original(&self, asset: &ManifestAsset) -> Original {
        let Some(o) = &asset.original else {
            return Original::Gone;
        };
        match open_original_in(o, self.cache.confined()) {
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
        time: Rational,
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
        match self.cache.get_proxy(asset, p, self.caps) {
            Ok(Got::Opened) => self.opened += 1,
            Ok(Got::Reused) => self.reused += 1,
            Err(r) => return refused(self, r),
        }
        let (reader, side) = self.cache.last_proxy()?;
        let pick = Pick::at(&side.table, time, blend);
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
        self.chosen.push((item.to_owned(), pick.a));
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
        let got = decode(reader, &mut self.held, pick, &mut micros);
        self.decodes.push((backend, micros));
        let (a, b) = got.map_err(|e| decode_issue(item, e))?;
        self.first_decode.get_or_insert((video.codec, backend));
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
        if let Some(p) = asset.proxy_for(self.reads, LOOK_TIER) {
            let original = self.original(asset);
            if original != Original::Changed
                && let Some(pick) = self.pick_proxy(asset, p, s.time, blend)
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
        let original = asset
            .original
            .as_ref()
            .ok_or_else(|| missing(&s.asset, "missing", None))?;
        let (entry, got) = self.cache.get(asset, original, self.caps);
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
        let pick = Pick::at(reader.table(), s.time, blend);
        self.chosen.push((l.item.clone(), pick.a));
        let backend = reader.backend().0;
        let mut micros = 0;
        let got = decode(reader, &mut self.held, pick, &mut micros);
        self.decodes.push((backend, micros));
        let (a, b) = got.map_err(|e| decode_issue(&s.asset, e))?;
        self.first_decode.get_or_insert((video.codec, backend));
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
            Picture::Rgba(_) => unreachable!("clip frames are decoded video"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_core::eval::{ItemKind, SourceRef};
    use fin_media::Range;
    use fin_media::jobs::{MANIFEST_VERSION, ProxyCodec, ProxyTier};

    /// A clip layer of `asset` at its start.
    fn layer(asset: &str) -> Layer {
        Layer {
            item: "c1".into(),
            kind: ItemKind::Clip,
            track: "t1".into(),
            local: Rational::zero(),
            source: Some(SourceRef {
                asset: asset.into(),
                time: Rational::zero(),
            }),
            transform: Default::default(),
            crop: Default::default(),
            opacity: 1.0,
            blend: Default::default(),
            fit: Default::default(),
            frame_blend: Default::default(),
            effects: Vec::new(),
            mask: None,
            transition: None,
            caption: None,
            graphic: None,
            nested: None,
            children: None,
        }
    }

    /// Asset `a1`, its original gone, a `1080` proxy listed (whose directory is not there).
    fn offline_manifest() -> RenderManifest {
        let key = "a".repeat(64);
        RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![ManifestAsset {
                asset: "a1".into(),
                kind: fin_core::AssetKind::Media,
                fingerprint: "fp".into(),
                original: None,
                proxies: vec![ManifestProxy {
                    tier: ProxyTier::Preview,
                    dir: format!("/nowhere/{}/{key}", &key[..2]),
                    key,
                    codec: ProxyCodec::Av1,
                }],
            }],
            fonts: Default::default(),
            pcm: Default::default(),
        }
    }

    #[test]
    fn by_default_no_proxy_stands_in_for_a_missing_original() {
        let manifest = offline_manifest();
        let caps = ProbeResult::software_only();
        let mut cache = OpenCache::default();
        // The default, which an export (6E) builds: the proxy is not even opened.
        let mut src = Sources::new(&manifest, &mut cache, &caps);
        assert_eq!(src.reads, LayerReads::Originals);
        let Err(e) = src.frame(&layer("a1")) else {
            panic!("the original is missing: ORIGINALS_MISSING");
        };
        assert_eq!(e.code, "ORIGINALS_MISSING");
        assert_eq!(e.details["reason"], "missing");
        assert!(src.fallbacks.is_empty() && src.notices.is_empty());
        assert_eq!(src.source(), LookSource::Original);
        // A look opts in: the proxy is tried (this one is not there, so the layer is still
        // missing, and the fallback says why).
        let mut src = Sources::new(&manifest, &mut cache, &caps);
        src.reads = LayerReads::look(false);
        let Err(e) = src.frame(&layer("a1")) else {
            panic!("the original is missing: ORIGINALS_MISSING");
        };
        assert_eq!(e.code, "ORIGINALS_MISSING");
        assert_eq!(src.fallbacks[0].reason, "missing");
        assert!(src.notices.is_empty(), "no proxy stood in");
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_original_is_not_served_from_its_proxy() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"not read").unwrap();
        let m = file.metadata().unwrap();
        let ns = m.modified().unwrap().duration_since(std::time::UNIX_EPOCH);
        let mut manifest = offline_manifest();
        manifest.assets[0].original = Some(fin_media::jobs::OriginalFile {
            path: path.to_str().unwrap().into(),
            size: m.len(),
            mtime_ns: ns.unwrap().as_nanos().to_string(),
            file_id: None,
        });
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        // SAFETY: `geteuid` has no preconditions.
        if unsafe { libc::geteuid() } == 0 {
            eprintln!("skipped: root reads a mode-000 file, so no EACCES");
            return;
        }
        let caps = ProbeResult::software_only();
        let mut cache = OpenCache::default();
        let mut src = Sources::new(&manifest, &mut cache, &caps);
        src.reads = LayerReads::look(false);
        let Err(e) = src.frame(&layer("a1")) else {
            panic!("the original is unreadable: ORIGINALS_MISSING");
        };
        assert_eq!(e.code, "ORIGINALS_MISSING");
        assert_eq!(e.details["reason"], "io");
        // The proxy was never tried (a try would record its `missing` fallback), nor noticed.
        assert!(src.fallbacks.is_empty(), "{:?}", src.fallbacks);
        assert!(src.notices.is_empty(), "{:?}", src.notices);
    }

    #[test]
    fn container_tags_win_field_by_field() {
        let stream = ColourTags {
            range: Range::Full,
            ..ColourTags::BT709
        };
        let untagged = ColourTags::default();
        assert_eq!(merge(untagged, stream), stream);
        let container = ColourTags {
            primaries: Primaries::Bt2020,
            ..ColourTags::default()
        };
        let m = merge(container, stream);
        assert_eq!(m.primaries, Primaries::Bt2020);
        assert_eq!(m.matrix, Matrix::Bt709);
        assert_eq!(m.range, Range::Limited, "the container tags, so its range");
    }
}
