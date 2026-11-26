//! Image layers' pictures for `media.look` (6D Decision 12, Task 13): the `image` asset's
//! `original` from the manifest, opened through the no-follow opener (checked against the
//! manifest's size, mtime and id, and confined under `--replay`) every frame, so a file gone or
//! changed is never drawn from the cache; read whole (at most [`ImageLimits::max_bytes`]),
//! decoded by [`fin_graphics::image::decode`] into premultiplied RGBA8, display-oriented, and
//! cached by fingerprint in [`State`] with an LRU bound of [`CACHE_BYTES`] (a warm worker decodes
//! each image once and hands both compositors the same bytes every frame).
//!
//! A layer without a source, an asset the manifest does not have or has no original for, and a
//! file the opener refuses or that cannot be read are the layer's `ORIGINALS_MISSING {asset,
//! reason}`, as for clips; a decode failure is the decoder's code (`MEDIA_LIMIT {limit:
//! imagePixels}`, `MEDIA_CORRUPT`, `UNSUPPORTED_PIXEL_FORMAT`, `UNSUPPORTED_CONTAINER`), cached
//! like a picture since it depends only on the content.
//!
//! A profile drawn as sRGB (`COLOUR_PROFILE_UNSUPPORTED`) is kept with the decoded image and
//! given, once the layer is drawn, as its note ([`notes`], the provider's
//! [`fin_compositor::PictureProvider::notes`]): a `drawn: true` part skip of the layer (#128).

use std::io::Read;

use fin_compositor::{LayerIssue, Picture, RgbaColour, RgbaPicture};
use fin_core::CoreError;
use fin_core::eval::Layer;
use fin_graphics::image::{DecodedImage, ImageColour, ImageLimits, decode};
use fin_media::Size;
use serde_json::{Value, json};

use super::open_cache::missing;
use super::pictures::Ctx;

/// The decoded images a warm worker keeps (Decision 12).
pub const CACHE_BYTES: usize = 512 << 20;

/// What an entry costs at least (a refusal, or a small picture), so the count stays bounded
/// too (at most 8,192 entries, each lookup a short scan).
const ENTRY_FLOOR: usize = 64 << 10;

type Decoded = Result<DecodedImage, LayerIssue>;

/// Decoded images (and decode refusals) by fingerprint, most recently used last.
#[derive(Default)]
pub(crate) struct State {
    cache: Vec<(String, Decoded)>,
    bytes: usize,
    /// The warnings of the picture last given, with its layer, until [`notes`] takes them.
    notes: Option<(String, Vec<LayerIssue>)>,
}

fn cost(d: &Decoded) -> usize {
    d.as_ref()
        .map_or(0, |i| i.rgba8_premultiplied.len())
        .max(ENTRY_FLOOR)
}

impl State {
    /// The entry for `fingerprint`, now the most recently used.
    fn lookup(&mut self, fingerprint: &str) -> Option<usize> {
        let i = self.cache.iter().position(|(f, _)| f == fingerprint)?;
        let hit = self.cache.remove(i);
        self.cache.push(hit);
        Some(self.cache.len() - 1)
    }

    /// Keeps `decoded`, dropping the least recently used entries past [`CACHE_BYTES`].
    fn put(&mut self, fingerprint: &str, decoded: Decoded) -> usize {
        let c = cost(&decoded);
        while self.bytes + c > CACHE_BYTES && !self.cache.is_empty() {
            let (_, old) = self.cache.remove(0);
            self.bytes -= cost(&old);
        }
        self.bytes += c;
        self.cache.push((fingerprint.to_string(), decoded));
        self.cache.len() - 1
    }
}

/// The part skips of the picture [`picture`] last gave `l` (`COLOUR_PROFILE_UNSUPPORTED`; once:
/// they are taken).
pub(super) fn notes(s: &mut State, l: &Layer) -> Vec<LayerIssue> {
    match s.notes.take() {
        Some((item, notes)) if item == l.item => notes,
        other => {
            s.notes = other;
            Vec::new()
        }
    }
}

/// The decoder's error as the layer's issue, its message kept in the details.
fn issue(e: CoreError) -> LayerIssue {
    let mut details = match e.details {
        Value::Object(m) => Value::Object(m),
        _ => json!({}),
    };
    details["message"] = json!(e.message);
    LayerIssue {
        code: e.code,
        details,
    }
}

/// The file read whole and decoded (`Err`: it could not be read, which is not cached).
fn read_and_decode(
    file: impl Read,
    limits: &ImageLimits,
    asset: &str,
) -> Result<Decoded, LayerIssue> {
    let mut bytes = Vec::new();
    file.take(limits.max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| missing(asset, "io", Some(&e.to_string())))?;
    if bytes.len() as u64 > limits.max_bytes {
        return Ok(Err(LayerIssue {
            code: "MEDIA_LIMIT".into(),
            details: json!({
                "limit": "imagePixels",
                "reason": "fileBytes",
                "maxBytes": limits.max_bytes
            }),
        }));
    }
    Ok(decode(&bytes, limits).map_err(issue))
}

pub(super) fn picture<'a>(
    s: &'a mut State,
    ctx: &Ctx<'_>,
    l: &Layer,
) -> Result<Picture<'a>, LayerIssue> {
    let asset = l.source.as_ref().map(|src| src.asset.as_str());
    picture_of(s, ctx, &l.item, asset)
}

/// The picture of the image asset `asset` (`None`: the layer `item` has no source).
fn picture_of<'a>(
    s: &'a mut State,
    ctx: &Ctx<'_>,
    item: &str,
    asset: Option<&str>,
) -> Result<Picture<'a>, LayerIssue> {
    s.notes = None;
    let asset = asset.ok_or_else(|| missing(item, "noSource", None))?;
    let a = ctx
        .manifest
        .asset(asset)
        .ok_or_else(|| missing(asset, "notInManifest", None))?;
    let o = ctx
        .inputs
        .file(&a.input)
        .map_err(|_| missing(asset, "missing", None))?;
    // Opened every time, so a file gone or changed since it was cached is not drawn.
    let file = o
        .open()
        .map_err(|r| missing(asset, r.reason, Some(&r.message)))?;
    let i = match s.lookup(&a.fingerprint) {
        Some(i) => i,
        None => {
            let decoded = read_and_decode(file, &ImageLimits::default(), asset)?;
            s.put(&a.fingerprint, decoded)
        }
    };
    if let Ok(img) = &s.cache[i].1
        && !img.warnings.is_empty()
    {
        let notes = img.warnings.iter().cloned().map(issue).collect();
        s.notes = Some((item.to_owned(), notes));
    }
    let img = s.cache[i].1.as_ref().map_err(Clone::clone)?;
    let size = Size::new(img.width, img.height);
    Ok(Picture::Rgba(RgbaPicture {
        size,
        data: &img.rgba8_premultiplied,
        colour: match img.colour {
            ImageColour::Srgb => RgbaColour::Rec709Encoded,
            ImageColour::DisplayP3 => RgbaColour::DisplayP3Encoded,
        },
        display: size,
    }))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    use fin_core::AssetKind;
    use fin_core::model::Resolution;
    use fin_graphics::image::icc;
    use fin_graphics::image::testing::{self, Meta};
    use fin_media::jobs::{
        BoundFile, InputName, LayerReads, MANIFEST_VERSION, ManifestAsset, RenderManifest,
    };

    use super::*;
    use crate::media::fonts::Fonts;

    fn write(path: &Path, bytes: &[u8]) -> BoundFile {
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(bytes).unwrap();
        f.sync_all().unwrap();
        let m = f.metadata().unwrap();
        let ns = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
        BoundFile {
            path: path.to_str().unwrap().into(),
            size: m.len(),
            mtime_ns: ns.as_nanos().to_string(),
            file_id: None,
        }
    }

    fn asset(
        id: &str,
        fp: &str,
        original: Option<BoundFile>,
    ) -> (ManifestAsset, Option<BoundFile>) {
        let a = ManifestAsset {
            asset: id.into(),
            kind: AssetKind::Image,
            fingerprint: fp.into(),
            input: InputName::asset(id).unwrap(),
            proxies: Vec::new(),
        };
        (a, original)
    }

    fn with_ctx<T>(
        assets: Vec<(ManifestAsset, Option<BoundFile>)>,
        f: impl FnOnce(&Ctx<'_>) -> T,
    ) -> T {
        let inputs = crate::media::bound::inputs_for(&assets);
        let manifest = RenderManifest {
            version: MANIFEST_VERSION,
            assets: assets.into_iter().map(|(a, _)| a).collect(),
            fonts: Default::default(),
            pcm: Default::default(),
        };
        let fonts = Fonts::new();
        let project =
            fin_core::new_project("p1".into(), "p".into(), fin_core::Rational::from_int(30))
                .expect("a project");
        let svg_checks = Default::default();
        let template_checks = Default::default();
        let ctx = Ctx {
            manifest: &manifest,
            inputs: &inputs,
            fonts: &fonts,
            project: &project,
            svg_checks: &svg_checks,
            template_checks: &template_checks,
            template_sizes: None,
            reads: LayerReads::Originals,
            out: Size::new(64, 36),
            frame: Resolution {
                width: 64,
                height: 36,
            },
        };
        f(&ctx)
    }

    fn code(r: Result<Picture<'_>, LayerIssue>) -> (String, Value) {
        let e = r.expect_err("refused");
        (e.code, e.details)
    }

    fn get<'a>(s: &'a mut State, ctx: &Ctx<'_>, asset: &str) -> Result<Picture<'a>, LayerIssue> {
        picture_of(s, ctx, "i1", Some(asset))
    }

    /// Decoded once per fingerprint (the same bytes every frame, P3 tagged as such); a file gone
    /// since is `ORIGINALS_MISSING`, not the cached picture.
    #[test]
    fn decodes_and_caches_by_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        let p3 = testing::icc_rgb(icc::colorants(icc::DISPLAY_P3, icc::D65_XY), icc::D50, 2.2);
        let meta = Meta {
            icc: Some(p3),
            ..Meta::default()
        };
        let px = [255, 0, 0, 255, 0, 0, 255, 51];
        let o = write(&path, &testing::png(2, 1, &px, &meta));
        let assets = vec![asset("a1", "fp1", Some(o))];
        let mut s = State::default();
        let (ptr, colour) = with_ctx(assets.clone(), |ctx| {
            let Ok(Picture::Rgba(p)) = get(&mut s, ctx, "a1") else {
                panic!("a raster")
            };
            assert_eq!((p.size, p.display), (Size::new(2, 1), Size::new(2, 1)));
            assert_eq!(p.data, [255, 0, 0, 255, 0, 0, 51, 51]);
            (p.data.as_ptr(), p.colour)
        });
        assert_eq!(colour, RgbaColour::DisplayP3Encoded);
        let again = with_ctx(assets.clone(), |ctx| match get(&mut s, ctx, "a1") {
            Ok(Picture::Rgba(p)) => p.data.as_ptr(),
            _ => panic!("a raster"),
        });
        assert_eq!(ptr, again, "decoded once");
        assert!(s.notes.is_none(), "no note");
        std::fs::remove_file(&path).unwrap();
        let (c, d) = with_ctx(assets, |ctx| code(get(&mut s, ctx, "a1")));
        assert_eq!(
            (c.as_str(), d["reason"].as_str(), d["asset"].as_str()),
            ("ORIGINALS_MISSING", Some("notFound"), Some("a1"))
        );
    }

    /// No source, unknown assets and assets without an original are `ORIGINALS_MISSING`; the
    /// decoder's refusals are its codes; an unsupported profile is drawn and its warning kept.
    #[test]
    fn refusals_and_warnings() {
        let dir = tempfile::tempdir().unwrap();
        let junk = write(&dir.path().join("j.png"), b"not an image");
        let adobe = [[0.64, 0.33], [0.21, 0.71], [0.15, 0.06]];
        let meta = Meta {
            icc: Some(testing::icc_rgb(
                icc::colorants(adobe, icc::D65_XY),
                icc::D50,
                2.2,
            )),
            ..Meta::default()
        };
        let odd = write(
            &dir.path().join("o.png"),
            &testing::png(1, 1, &[1, 2, 3, 255], &meta),
        );
        let assets = vec![
            asset("none", "fp2", None),
            asset("junk", "fp3", Some(junk)),
            asset("odd", "fp4", Some(odd)),
        ];
        let mut s = State::default();
        with_ctx(assets, |ctx| {
            let (c, d) = code(picture_of(&mut s, ctx, "i1", None));
            assert_eq!(
                (c.as_str(), d["asset"].as_str()),
                ("ORIGINALS_MISSING", Some("i1"))
            );
            for (id, reason) in [("unknown", "notInManifest"), ("none", "missing")] {
                let (c, d) = code(get(&mut s, ctx, id));
                assert_eq!(
                    (c.as_str(), d["reason"].as_str()),
                    ("ORIGINALS_MISSING", Some(reason))
                );
            }
            let (c, d) = code(get(&mut s, ctx, "junk"));
            assert_eq!(c, "UNSUPPORTED_CONTAINER");
            assert!(d["message"].is_string());
            let Ok(Picture::Rgba(p)) = get(&mut s, ctx, "odd") else {
                panic!("drawn as sRGB")
            };
            assert_eq!(p.colour, RgbaColour::Rec709Encoded);
        });
        let w = s.notes.take().expect("the drawn layer's note");
        assert_eq!(w.0, "i1");
        assert_eq!(w.1.len(), 1);
        assert_eq!(
            (w.1[0].code.as_str(), &w.1[0].details["reason"]),
            ("COLOUR_PROFILE_UNSUPPORTED", &json!("primaries"))
        );
    }

    /// The cache keeps at most [`CACHE_BYTES`], dropping the least recently used first.
    #[test]
    fn the_cache_is_bounded_lru() {
        let img = |mib: usize| -> Decoded {
            Ok(DecodedImage {
                width: 1,
                height: 1,
                rgba8_premultiplied: vec![0; mib << 20],
                colour: ImageColour::Srgb,
                orientation_applied: 1,
                warnings: Vec::new(),
            })
        };
        let mut s = State::default();
        s.put("a", img(200));
        s.put("b", img(200));
        assert!(s.lookup("a").is_some(), "a is now the most recent");
        s.put("c", img(200));
        let keys: Vec<&str> = s.cache.iter().map(|(f, _)| f.as_str()).collect();
        assert_eq!(keys, ["a", "c"], "b was the least recently used");
        assert_eq!(s.bytes, 400 << 20);
        for i in 0..7 {
            s.put(&format!("m{i}"), img(100));
        }
        assert_eq!((s.cache.len(), s.bytes), (5, 500 << 20));
        // A refusal costs the floor, so the entry count is bounded too.
        assert_eq!(cost(&Err(missing("x", "io", None))), ENTRY_FLOOR);
        for i in 0..(CACHE_BYTES / ENTRY_FLOOR + 10) {
            s.put(&format!("e{i}"), Err(missing("x", "io", None)));
        }
        assert!(s.bytes <= CACHE_BYTES);
        assert_eq!(s.cache.len(), CACHE_BYTES / ENTRY_FLOOR);
    }
}
