//! `sources.rs`'s unit tests.
// Canonicalises a temporary directory (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use super::*;
use crate::media::bound::Inputs;
use fin_core::eval::{ItemKind, SourceRef};
use fin_media::Range;
use fin_media::jobs::{Bound, InputBinding, InputName, MANIFEST_VERSION, ProxyCodec, ProxyTier};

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
            r#in: None,
            out: None,
        }),
        transform: Default::default(),
        crop: Default::default(),
        opacity: 1.0,
        blend: Default::default(),
        fit: Default::default(),
        frame_blend: Default::default(),
        effects: Vec::new(),
        mask: None,
        masks: vec![],
        transition: None,
        caption: None,
        graphic: None,
        nested: None,
        children: None,
    }
}

/// Asset `a1`, its original gone, a `1080` proxy listed (whose directory is not there: an
/// absolute path on every OS, since `/nowhere` is not absolute on Windows and reads `invalid`).
fn offline_manifest() -> (RenderManifest, Inputs) {
    let key = "a".repeat(64);
    // Canonical: a link above it (macOS `/var`) would read `invalid` (no link at any segment).
    let nowhere = std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join("fin-sources-nowhere");
    let input = InputName::cache(&key).unwrap();
    let mut b = InputBinding::new();
    b.inputs
        .insert(InputName::asset("a1").unwrap(), Bound::absent(None));
    b.inputs.insert(
        input.clone(),
        Bound::PresentDir {
            dir: nowhere
                .join(&key[..2])
                .join(&key)
                .to_string_lossy()
                .into_owned(),
        },
    );
    let m = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "a1".into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: "fp".into(),
            input: InputName::asset("a1").unwrap(),
            proxies: vec![ManifestProxy {
                tier: ProxyTier::Preview,
                key,
                input,
                codec: ProxyCodec::Av1,
            }],
        }],
        fonts: Default::default(),
        pcm: Default::default(),
    };
    (m, Inputs::of(b))
}

/// An open cache reading `inputs`.
fn cache_of(inputs: Inputs) -> OpenCache {
    let mut c = OpenCache::default();
    c.set_inputs(inputs);
    c
}

#[test]
fn by_default_no_proxy_stands_in_for_a_missing_original() {
    let (manifest, inputs) = offline_manifest();
    let caps = ProbeResult::software_only();
    let mut cache = cache_of(inputs);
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
fn a_refused_original_says_why_and_no_proxy_stands_in() {
    // The host refused the stored path (it leaves the project folder): the issue carries
    // its reason, and not even a look that prefers proxies draws the asset from one.
    let (manifest, inputs) = offline_manifest();
    let a1 = InputName::asset("a1").unwrap();
    let caps = ProbeResult::software_only();
    let mut cache = cache_of(inputs.with_absent(&a1, Some("escapes")));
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
    let (manifest, inputs) = offline_manifest();
    let a1 = InputName::asset("a1").unwrap();
    let caps = ProbeResult::software_only();
    let mut cache = cache_of(inputs.with_absent(&a1, Some("cloudOnly")));
    let mut src = Sources::new(&manifest, &mut cache, &caps);
    src.reads = LayerReads::ProxyFirst;
    let Err(e) = src.frame(&layer("a1")) else {
        panic!("no proxy there: ORIGINALS_MISSING");
    };
    assert_eq!(e.details["reason"], "cloudOnly");
    assert_eq!(src.fallbacks.len(), 1, "the proxy was tried");
    assert_eq!(src.fallbacks[0].reason, "missing");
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
    let (manifest, inputs) = offline_manifest();
    let inputs = inputs.with_file(
        &InputName::asset("a1").unwrap(),
        fin_media::jobs::BoundFile {
            path: path.to_str().unwrap().into(),
            size: m.len(),
            mtime_ns: ns.unwrap().as_nanos().to_string(),
            file_id: None,
        },
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    // SAFETY: `geteuid` has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped: root reads a mode-000 file, so no EACCES");
        return;
    }
    let caps = ProbeResult::software_only();
    let mut cache = cache_of(inputs);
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

#[test]
fn render_mode_never_reads_a_proxy_whatever_reads_says() {
    let (manifest, inputs) = offline_manifest();
    let caps = ProbeResult::software_only();
    let mut cache = cache_of(inputs);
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
