//! The real catalog fonts of `corpus/real.json`, read from the warmed cache `FIN_FONT_CACHE`
//! (shared by `corpus_real.rs` and `shape.rs`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use fin_core::layout::FaceRef;
use serde::Deserialize;

use super::{Case, MapBytes, sha256_hex};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealFont {
    /// `null` until the catalog pins the file (Task 5).
    pub sha256: Option<String>,
    pub face: Option<u32>,
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    /// A variable file: `weight` is the instance asked for, not `font_info`'s default.
    #[serde(default)]
    pub variable: bool,
}

#[derive(Deserialize)]
pub struct Real {
    pub fonts: BTreeMap<String, RealFont>,
    pub cases: Vec<Case>,
}

pub fn required() -> bool {
    std::env::var("FIN_REQUIRE_FONTS").is_ok_and(|v| v == "1")
}

/// Fails under `FIN_REQUIRE_FONTS=1`; otherwise prints the notice and returns `false`.
pub fn absent(why: String) -> bool {
    assert!(!required(), "FIN_REQUIRE_FONTS=1: {why}");
    eprintln!("corpus_real: skipped: {why}");
    false
}

pub fn load(real: &Real) -> Option<(MapBytes, BTreeMap<String, FaceRef>)> {
    let Some(dir) = std::env::var_os("FIN_FONT_CACHE").map(PathBuf::from) else {
        absent("FIN_FONT_CACHE is not set (warm it with `cargo run -p fin-fonts --example warm_cache`)".into());
        return None;
    };
    let unpinned: Vec<&str> = real
        .fonts
        .iter()
        .filter(|(_, f)| f.sha256.is_none() || f.face.is_none())
        .map(|(k, _)| k.as_str())
        .collect();
    if !unpinned.is_empty() {
        absent(format!("real.json does not pin {unpinned:?} yet"));
        return None;
    }
    let mut bytes = MapBytes::default();
    let mut refs = BTreeMap::new();
    for (key, font) in &real.fonts {
        let (sha, face) = (font.sha256.clone().unwrap(), font.face.unwrap());
        let path = dir.join(&sha);
        let Ok(data) = std::fs::read(&path) else {
            absent(format!("{key}: {} is not in the cache", path.display()));
            return None;
        };
        assert_eq!(
            sha256_hex(&data),
            sha,
            "{key}: the cache file's SHA-256 differs"
        );
        let info = fin_text::font_info(&data).unwrap().remove(face as usize);
        let weight = if font.variable {
            font.weight
        } else {
            info.weight
        };
        assert_eq!(
            (info.family.as_str(), weight, info.italic),
            (font.family.as_str(), font.weight, font.italic),
            "{key}: font_info differs from real.json"
        );
        refs.insert(
            key.clone(),
            FaceRef {
                sha256: sha.clone(),
                face,
                family: info.family,
                weight: font.weight,
                italic: info.italic,
            },
        );
        bytes.0.insert(sha, data.into());
    }
    Some((bytes, refs))
}

/// `corpus/real.json`.
pub fn real() -> Real {
    serde_json::from_str(include_str!("../corpus/real.json")).unwrap()
}
