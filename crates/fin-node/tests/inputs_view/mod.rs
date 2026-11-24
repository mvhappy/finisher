//! The manifest as the inputs tests assert on it (#327): what `inputs.rs` builds, bound by
//! `materialise.rs` under some roots. Each asset's original is its binding's file (or the
//! reason it is absent), and the font files are those bound present, as the manifest listed
//! them before inputs were named.

#![allow(dead_code)]

use std::path::Path;

use fin_core::AssetKind;
use fin_media::jobs::{Bound, BoundFile, ManifestProxy};

use crate::inputs::Built;
use crate::materialise::{LocalRequest, materialise_local};
use crate::roots::Roots;

pub struct Asset {
    pub asset: String,
    pub kind: AssetKind,
    pub fingerprint: String,
    pub original: Option<BoundFile>,
    pub refused: Option<String>,
    pub proxies: Vec<ManifestProxy>,
}

pub struct Font {
    pub sha256: String,
    pub original: BoundFile,
}

pub struct Fonts {
    pub cache: Option<String>,
    pub files: Vec<Font>,
}

pub struct Manifest {
    pub version: u32,
    pub assets: Vec<Asset>,
    pub fonts: Fonts,
}

/// `built` bound under `roots` (the legacy strings its prepare kept), the font cache at
/// `font_cache`.
pub fn view(built: &Built, roots: &Roots, font_cache: Option<&Path>) -> Manifest {
    let req = LocalRequest {
        roots: Some(roots.clone()),
        legacy: built.legacy.clone(),
        font_cache: font_cache.map(Path::to_path_buf),
        ..LocalRequest::default()
    };
    let m = materialise_local(&built.inputs, &req);
    let bound = |n| m.binding.inputs.get(n).cloned();
    let assets = built
        .manifest
        .assets
        .iter()
        .map(|a| {
            let (original, refused) = match bound(&a.input) {
                Some(Bound::Present(f)) => (Some(f), None),
                Some(Bound::Absent { reason }) => (None, reason),
                other => panic!("{}: {other:?}", a.input),
            };
            Asset {
                asset: a.asset.clone(),
                kind: a.kind,
                fingerprint: a.fingerprint.clone(),
                original,
                refused,
                proxies: a.proxies.clone(),
            }
        })
        .collect();
    let files = built
        .manifest
        .fonts
        .files
        .iter()
        .filter_map(|f| match bound(&f.input) {
            Some(Bound::Present(o)) => Some(Font {
                sha256: f.sha256.clone(),
                original: o,
            }),
            _ => None,
        })
        .collect();
    let cache = built
        .manifest
        .fonts
        .cache_input
        .as_ref()
        .and_then(|n| match bound(n) {
            Some(Bound::PresentDir { dir }) => Some(dir),
            _ => None,
        });
    Manifest {
        version: built.manifest.version,
        assets,
        fonts: Fonts { cache, files },
    }
}

/// The files a worker opens from `m` (originals and font files), sorted, once each: the grants
/// the materialiser answered for them.
pub fn source_files(m: &Manifest) -> Vec<String> {
    let mut out: Vec<String> = m
        .assets
        .iter()
        .filter_map(|a| a.original.as_ref().map(|o| o.path.clone()))
        .chain(m.fonts.files.iter().map(|f| f.original.path.clone()))
        .collect();
    out.sort();
    out.dedup();
    out
}
