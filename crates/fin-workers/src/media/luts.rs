//! `lut` effects' tables for `media.look` (6D Decision 7, Task 10): the `lut` asset's
//! `original` from the manifest, opened through the no-follow opener (checked against the
//! manifest's size, mtime and id, and confined under `--replay`), parsed by
//! [`fin_compositor::lut_cube::parse_cube`] and cached by fingerprint in [`State`], so a warm
//! worker parses each LUT once and hands the compositor the same `Arc` every frame (the GPU
//! uploads it once).
//!
//! An asset the manifest does not have, that has no original, or whose file
//! cannot be opened or read is `LUT_INVALID {reason: missing}` (with `open`, the opener's
//! reason, and `message` when there is one); an asset that is not a `lut` is `{reason: notALut}`; a file over [`MAX_LUT_BYTES`] (by the manifest's size, then by the bytes read) is `LUT_INVALID
//! {reason: tooLarge}`; a parse failure is the parser's `LUT_INVALID {line, reason}`. The
//! compositor draws the layer without the effect and reports it (`drawn: true`).

use std::io::Read;
use std::sync::Arc;

use fin_compositor::lut_cube::parse_cube;
use fin_compositor::{LayerIssue, Lut3d};
use fin_core::AssetKind;
use serde_json::{Value, json};

use super::pictures::Ctx;

/// The largest `.cube` read: a 65³ table at 3 × 20 characters a row is about 16 MiB.
pub const MAX_LUT_BYTES: u64 = 32 << 20;

/// Parsed tables kept (a 65³ table is 3.3 MB).
pub const MAX_CACHED: usize = 16;

type Parsed = Result<Arc<Lut3d>, LayerIssue>;

/// The parsed tables (and parse failures) by fingerprint, most recently used last.
#[derive(Default)]
pub(crate) struct State {
    cache: Vec<(String, Parsed)>,
}

impl State {
    fn get(&mut self, fingerprint: &str) -> Option<Parsed> {
        let i = self.cache.iter().position(|(f, _)| f == fingerprint)?;
        let hit = self.cache.remove(i);
        let got = hit.1.clone();
        self.cache.push(hit);
        Some(got)
    }

    fn put(&mut self, fingerprint: &str, parsed: Parsed) {
        if self.cache.len() >= MAX_CACHED {
            drop(self.cache.remove(0));
        }
        self.cache.push((fingerprint.to_string(), parsed));
    }
}

fn invalid(details: Value) -> LayerIssue {
    LayerIssue {
        code: "LUT_INVALID".into(),
        details,
    }
}

fn missing() -> LayerIssue {
    invalid(json!({ "reason": "missing" }))
}

pub(super) fn lut(s: &mut State, ctx: &Ctx<'_>, asset: &str) -> Parsed {
    let a = ctx.manifest.asset(asset).ok_or_else(missing)?;
    if a.kind != AssetKind::Lut {
        return Err(invalid(json!({ "reason": "notALut" })));
    }
    let o = ctx.inputs.file(&a.input).map_err(|_| missing())?;
    if o.facts.size > MAX_LUT_BYTES {
        return Err(invalid(
            json!({ "reason": "tooLarge", "maxBytes": MAX_LUT_BYTES }),
        ));
    }
    // Opened every time, so a file gone or changed since it was cached is not used.
    let file = o.open().map_err(|r| {
        invalid(json!({ "reason": "missing", "open": r.reason, "message": r.message }))
    })?;
    if let Some(hit) = s.get(&a.fingerprint) {
        return hit;
    }
    let mut bytes = Vec::new();
    file.take(MAX_LUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            invalid(json!({ "reason": "missing", "open": "io", "message": e.to_string() }))
        })?;
    if bytes.len() as u64 > MAX_LUT_BYTES {
        return Err(invalid(
            json!({ "reason": "tooLarge", "maxBytes": MAX_LUT_BYTES }),
        ));
    }
    // Bytes that are not UTF-8 become U+FFFD, a syntax error on their line.
    let parsed = parse_cube(&String::from_utf8_lossy(&bytes))
        .map(Arc::new)
        .map_err(|e| invalid(e.details));
    s.put(&a.fingerprint, parsed.clone());
    parsed
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    use fin_core::model::Resolution;
    use fin_media::Size;
    use fin_media::jobs::{
        BoundFile, InputName, LayerReads, MANIFEST_VERSION, ManifestAsset, RenderManifest,
    };

    use super::*;
    use crate::media::fonts::Fonts;

    /// Writes `bytes` to `path` and returns the file's facts, from the handle written.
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
        kind: AssetKind,
        fp: &str,
        original: Option<BoundFile>,
    ) -> (ManifestAsset, Option<BoundFile>) {
        let a = ManifestAsset {
            asset: id.into(),
            kind,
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
            reads: LayerReads::ProxyFirst,
            svg_checks: &svg_checks,
            template_checks: &template_checks,
            template_sizes: None,
            out: Size::new(64, 36),
            frame: Resolution {
                width: 64,
                height: 36,
            },
        };
        f(&ctx)
    }

    fn identity2() -> String {
        let mut s = "TITLE \"id\"\nLUT_3D_SIZE 2\n".to_string();
        for n in 0..8 {
            s += &format!("{} {} {}\n", n & 1, (n >> 1) & 1, n >> 2);
        }
        s
    }

    fn reason(got: Parsed) -> Value {
        let e = got.expect_err("refused");
        assert_eq!(e.code, "LUT_INVALID");
        e.details
    }

    /// Parsed once per fingerprint: the same `Arc` every frame, and a file gone since is
    /// `missing` rather than the cached table.
    #[test]
    fn parses_and_caches_by_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("look.cube");
        let o = write(&path, identity2().as_bytes());
        let mut s = State::default();
        let assets = vec![asset("l1", AssetKind::Lut, "fp1", Some(o.clone()))];
        let (a, b) = with_ctx(assets.clone(), |ctx| {
            (
                lut(&mut s, ctx, "l1").unwrap(),
                lut(&mut s, ctx, "l1").unwrap(),
            )
        });
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!((a.size, a.table[7]), (2, [1.0; 3]));
        std::fs::remove_file(&path).unwrap();
        let got = with_ctx(assets, |ctx| lut(&mut s, ctx, "l1"));
        let d = reason(got);
        assert_eq!(
            (d["reason"].as_str(), d["open"].as_str()),
            (Some("missing"), Some("notFound"))
        );
    }

    /// Unknown assets, other kinds and assets without an original are `missing`; a parse
    /// failure is the parser's `{line, reason}`; a file too large is `tooLarge`.
    #[test]
    fn refusals() {
        let dir = tempfile::tempdir().unwrap();
        let bad = write(&dir.path().join("bad.cube"), b"LUT_1D_SIZE 4\n");
        let big = write(
            &dir.path().join("big.cube"),
            &vec![b'#'; MAX_LUT_BYTES as usize + 1],
        );
        let huge = BoundFile {
            size: MAX_LUT_BYTES + 1,
            ..bad.clone()
        };
        let assets = vec![
            asset("huge", AssetKind::Lut, "fp6", Some(huge)),
            asset("img", AssetKind::Image, "fp2", Some(bad.clone())),
            asset("none", AssetKind::Lut, "fp3", None),
            asset("bad", AssetKind::Lut, "fp4", Some(bad)),
            asset("big", AssetKind::Lut, "fp5", Some(big)),
        ];
        let mut s = State::default();
        with_ctx(assets, |ctx| {
            assert_eq!(
                reason(lut(&mut s, ctx, "img")),
                json!({ "reason": "notALut" })
            );
            for id in ["unknown", "none"] {
                assert_eq!(
                    reason(lut(&mut s, ctx, id)),
                    json!({ "reason": "missing" }),
                    "{id}"
                );
            }
            assert_eq!(
                reason(lut(&mut s, ctx, "bad")),
                json!({ "line": 1, "reason": "oneDimensional" })
            );
            assert_eq!(reason(lut(&mut s, ctx, "big"))["reason"], "tooLarge");
            // The manifest's size is checked before the file is opened.
            assert_eq!(reason(lut(&mut s, ctx, "huge"))["reason"], "tooLarge");
        });
    }

    #[test]
    fn the_cache_is_bounded() {
        let mut s = State::default();
        for i in 0..MAX_CACHED + 3 {
            s.put(&format!("fp{i}"), Err(missing()));
        }
        assert_eq!(s.cache.len(), MAX_CACHED);
        assert!(s.get("fp0").is_none() && s.get(&format!("fp{}", MAX_CACHED + 2)).is_some());
    }
}
