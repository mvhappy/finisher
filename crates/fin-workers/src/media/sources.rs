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

use std::time::Instant;

use fin_codecs::ProbeResult;
use fin_compositor::{LayerIssue, SourceFrame, SourceProvider};
use fin_core::eval::Layer;
use fin_media::jobs::{
    LayerReads, LookNotice, LookProxyFallback, LookSource, ManifestAsset, ManifestProxy,
    RenderManifest,
};
use fin_media::{ChromaSiting, ColourTags, Matrix, Primaries, Transfer, VideoCodec, frame_at};
use serde_json::json;

use super::open_cache::{Entry, Got, OpenCache, absent, missing, open_original_in};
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
    /// What the provider is for: [`SourceMode::Render`] overrides `reads`.
    pub mode: SourceMode,
    /// Layers whose source time fell outside their original's frames (spec §10.2: the first
    /// or last frame is drawn), with that time; an export reports `SOURCE_OUT_OF_RANGE`.
    pub out_of_range: Vec<(String, fin_core::Rational)>,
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
            mode: SourceMode::Look,
            out_of_range: Vec::new(),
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
        match asset.refused.as_deref() {
            Some("cloudOnly") => return Original::Gone,
            Some(_) => return Original::Changed,
            None => {}
        }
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

    /// Opens the `1080` proxy of `asset` and checks that frame `at` of it decodes; the frame
    /// index it reads. `Err`: the reason the layer reads the original (recorded once).
    fn pick_proxy(
        &mut self,
        asset: &ManifestAsset,
        p: &ManifestProxy,
        time: fin_core::Rational,
    ) -> Option<usize> {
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
        let index = frame_at(&side.table, time).index;
        // A proxy frame that does not decode is not worth a layer: the original is read.
        match reader.frame(index) {
            Ok(_) => Some(index),
            Err(_) => refused(self, Refusal::Decode),
        }
    }

    /// The proxy frame `index` of the entry [`pick_proxy`](Self::pick_proxy) just opened.
    fn proxy_frame(&mut self, item: &str, index: usize) -> Result<SourceFrame<'_>, LayerIssue> {
        self.chosen.push((item.to_owned(), index));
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
        let started = Instant::now();
        let f = reader.frame(index);
        self.decodes.push((backend, micros_since(started)));
        let f = f.map_err(|e| decode_issue(item, e))?;
        self.first_decode.get_or_insert((video.codec, backend));
        // The proxy is tagged BT.709 SDR (tone mapped when it was made); the original's
        // rotation and pixel aspect are applied from the entry (not baked into the pixels),
        // and its display size is the base box (a smaller proxy lands where the original
        // does, `fit: none` included).
        let colour = merge(video.colour, f.colour).resolve_defaults(f.size.height);
        Ok(SourceFrame {
            format: f.format,
            size: f.size,
            planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
            strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
            colour,
            hdr: None,
            rotation: side.rotation,
            pixel_aspect: side.pixel_aspect,
            display: Some(side.display),
        })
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
                && let Some(index) = self.pick_proxy(asset, p, s.time)
            {
                if original == Original::Gone
                    && !self.notices.iter().any(|n| n.asset == asset.asset)
                {
                    self.notices
                        .push(LookNotice::original_offline(&asset.asset));
                }
                return self.proxy_frame(&l.item, index);
            }
        }
        let original = asset
            .original
            .as_ref()
            .ok_or_else(|| match &asset.refused {
                Some(_) => {
                    let (message, mut details) = absent(asset);
                    details["message"] = json!(message);
                    LayerIssue {
                        code: "ORIGINALS_MISSING".into(),
                        details,
                    }
                }
                None => missing(&s.asset, "missing", None),
            })?;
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
        let at = frame_at(reader.table(), s.time);
        if at.out_of_range {
            self.out_of_range.push((l.item.clone(), s.time));
        }
        self.chosen.push((l.item.clone(), at.index));
        let backend = reader.backend().0;
        let started = Instant::now();
        let f = reader.frame(at.index);
        self.decodes.push((backend, micros_since(started)));
        let f = f.map_err(|e| decode_issue(&s.asset, e))?;
        self.first_decode.get_or_insert((video.codec, backend));
        // An OS-tone-mapped frame keeps its BT.709 SDR tags and drops the HDR metadata.
        let colour = super::scale::colour_of(f, &video);
        Ok(SourceFrame {
            format: f.format,
            size: f.size,
            planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
            strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
            colour,
            hdr: super::scale::hdr_of(f, &video),
            rotation: video.rotation,
            pixel_aspect: video.pixel_aspect,
            display: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_core::Rational;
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
                refused: None,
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
    fn a_refused_original_says_why_and_no_proxy_stands_in() {
        // The host refused the stored path (it leaves the project folder): the issue carries
        // its reason, and not even a look that prefers proxies draws the asset from one.
        let mut manifest = offline_manifest();
        manifest.assets[0].refused = Some("escapes".into());
        let caps = ProbeResult::software_only();
        let mut cache = OpenCache::default();
        let mut src = Sources::new(&manifest, &mut cache, &caps);
        src.reads = LayerReads::ProxyFirst;
        let Err(e) = src.frame(&layer("a1")) else {
            panic!("a refused original: ORIGINALS_MISSING");
        };
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("ORIGINALS_MISSING", &json!("escapes"))
        );
        assert!(src.fallbacks.is_empty() && src.notices.is_empty());
    }

    #[test]
    fn a_cloud_only_original_is_gone_and_its_proxy_may_stand_in() {
        // The host granted nothing (a placeholder, or a folder whose listing is not local), but
        // nothing about the file is wrong: a look that prefers proxies tries the proxy (owner
        // answer 4); this one is not there, so the layer is missing and the fallback says why.
        let mut manifest = offline_manifest();
        manifest.assets[0].refused = Some("cloudOnly".into());
        let caps = ProbeResult::software_only();
        let mut cache = OpenCache::default();
        let mut src = Sources::new(&manifest, &mut cache, &caps);
        src.reads = LayerReads::ProxyFirst;
        let Err(e) = src.frame(&layer("a1")) else {
            panic!("no proxy there: ORIGINALS_MISSING");
        };
        assert_eq!(e.details["reason"], "cloudOnly");
        assert_eq!(src.fallbacks.len(), 1, "the proxy was tried");
        assert_eq!(src.fallbacks[0].reason, "missing");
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

    #[test]
    fn render_mode_never_reads_a_proxy_whatever_reads_says() {
        let manifest = offline_manifest();
        let caps = ProbeResult::software_only();
        let mut cache = OpenCache::default();
        let mut src = Sources::render(&manifest, &mut cache, &caps);
        // Even with the look's opt-in set, an export's provider reads the original only.
        src.reads = LayerReads::ProxyFirst;
        assert_eq!(src.mode.reads(src.reads), LayerReads::Originals);
        let Err(e) = src.frame(&layer("a1")) else {
            panic!("the original is missing: ORIGINALS_MISSING");
        };
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("ORIGINALS_MISSING", &json!("missing"))
        );
        // The proxy was never tried: a try records a fallback (its directory is not there).
        assert!(src.fallbacks.is_empty() && src.notices.is_empty());
        assert_eq!((src.proxied, src.source()), (0, LookSource::Original));
        assert_eq!(
            SourceMode::Look.reads(LayerReads::ProxyFirst),
            LayerReads::ProxyFirst
        );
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
