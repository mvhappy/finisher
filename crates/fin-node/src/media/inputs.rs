//! The pure parts of a media job's inputs (plan 6A Task 12; #327): the plan hashes, the assets
//! the plans reference, the manifest and the input list, and the atomic writes. Nothing here
//! touches the store, the file system's originals or napi, so the unit tests below run natively.
//!
//! - **Plan samples** (Decision 4): [`plan_hash`] is the worker's `plan_hash` (BLAKE3 of the
//!   plan's compact JSON); `evalFrame` answers the same bytes.
//! - **The manifest** lists the assets the plans reference and no others, each naming its
//!   original as an input (`asset:<id>`), and the font files of the faces the job may use (a
//!   pinned face for a look, the range's faces for a render), one `font:<assetId>` per asset
//!   that pins the face. **The input list** (`in/inputs.json`) carries each input's source (a
//!   location relative to its root; a `legacy` asset only says so) and identity. Neither names a
//!   place on this machine: `materialise.rs` binds them, from [`Built::legacy`] for a `legacy`
//!   asset's stored string.
//! - **Writes** go to a temporary name created exclusively and are renamed over the target, so
//!   a half-written file is never read and a link planted at the final name is replaced, not
//!   followed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use fin_core::eval::{EffectPlan, FramePlan, GraphicPlan, Layer, MaskSourcePlan, PlanValue};
use fin_core::{Asset, AssetKind, AssetRoot, CoreError, Project};
use fin_media::jobs::{
    CacheEntry, FontFileRef, InputIdentity, InputKind, InputName, InputSource, JobInput, JobInputs,
    MANIFEST_VERSION, ManifestAsset, ManifestFonts, ManifestPcm, ManifestProxy, RenderManifest,
    portable_location,
};
use serde::Serialize;

/// BLAKE3 of the plan's compact JSON (plan 6A Decision 4), lowercase hex; the `media` worker
/// computes the same.
pub fn plan_hash(plan: &FramePlan) -> String {
    let json = serde_json::to_string(plan).expect("a plan serialises");
    blake3::hash(json.as_bytes()).to_hex().to_string()
}

fn value_asset(v: &PlanValue, out: &mut BTreeSet<String>) {
    if let PlanValue::Asset { asset } = v {
        out.insert(asset.clone());
    }
}

fn effect_assets(e: &EffectPlan, out: &mut BTreeSet<String>) {
    e.params.values().for_each(|v| value_asset(v, out));
}

fn graphic_assets(g: &GraphicPlan, out: &mut BTreeSet<String>) {
    out.insert(g.asset.clone());
    g.slots.values().for_each(|v| value_asset(v, out));
}

fn layer_assets(l: &Layer, out: &mut BTreeSet<String>) {
    if let Some(s) = &l.source {
        out.insert(s.asset.clone());
    }
    l.effects.iter().for_each(|e| effect_assets(e, out));
    if let Some(g) = &l.graphic {
        graphic_assets(g, out);
    }
    // The matte's file reaches the worker only through the manifest (plan 6D Decision 23); a
    // free string naming no asset is dropped by `build_manifest` and renders `MATTE_MISSING`.
    if let Some(m) = &l.mask {
        out.insert(m.matte.clone());
    }
    // A mask list entry's matte, and a nested instance's track mattes (arch D47).
    for m in &l.masks {
        if let MaskSourcePlan::Matte { matte, .. } = &m.source {
            out.insert(matte.clone());
        }
    }
    l.children
        .iter()
        .flatten()
        .chain(l.nested.iter().flat_map(|n| n.mattes.values().flatten()))
        .for_each(|c| layer_assets(c, out));
}

/// The ids of every asset `plans` reference: sources, graphic templates, asset-valued effect
/// parameters and slots, masks' mattes (the mask list's too), and the layers of the track
/// mattes each timeline instance plans (hidden tracks' included), through nested layers.
pub fn referenced_assets(plans: &[FramePlan]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    plans
        .iter()
        .flat_map(|p| p.layers.iter().chain(p.mattes.values().flatten()))
        .for_each(|l| layer_assets(l, &mut out));
    out
}

/// A manifest, the input list it names, and the stored strings of its `legacy` assets by
/// asset id (host-only: `materialise.rs` binds them; neither document carries them).
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    pub manifest: RenderManifest,
    pub inputs: JobInputs,
    pub legacy: BTreeMap<String, String>,
}

/// The input of asset `a`'s file (an original, or a font file with its pinned `sha256`), and its
/// stored string when its location is `legacy`.
fn input_of(a: &Asset, font: Option<&str>) -> Result<(JobInput, Option<String>), CoreError> {
    let (location, legacy) = portable_location(&a.location);
    let (name, source) = match font {
        None => (
            InputName::asset(&a.id)?,
            InputSource::Asset {
                asset: a.id.clone(),
                location,
                legacy,
            },
        ),
        Some(sha) => (
            InputName::font(&a.id)?,
            InputSource::Font {
                asset: a.id.clone(),
                location,
                legacy,
                sha256: sha.to_owned(),
            },
        ),
    };
    let input = JobInput {
        name,
        kind: InputKind::File,
        source,
        identity: Some(InputIdentity {
            fingerprint: a.fingerprint.clone(),
            content_hash: a.content_hash.clone(),
            size: None,
        }),
    };
    let stored = (a.location.root == AssetRoot::Legacy).then(|| a.location.path.clone());
    Ok((input, stored))
}

/// `asset`'s original as a manifest names it, its input, and its stored `legacy` string.
pub fn asset_input(a: &Asset) -> Result<(ManifestAsset, JobInput, Option<String>), CoreError> {
    let (input, stored) = input_of(a, None)?;
    let m = ManifestAsset {
        asset: a.id.clone(),
        kind: a.kind,
        fingerprint: a.fingerprint.clone(),
        input: input.name.clone(),
        proxies: Vec::new(),
    };
    Ok((m, input, stored))
}

/// The font cache's input (`fonts`).
pub fn fonts_input() -> JobInput {
    JobInput {
        name: InputName::fonts(),
        kind: InputKind::Dir,
        source: InputSource::Fonts {},
        identity: None,
    }
}

/// A media-cache entry's input (`cache:<key>`).
pub fn cache_input(key: &str, entry: CacheEntry) -> Result<JobInput, CoreError> {
    Ok(JobInput {
        name: InputName::cache(key)?,
        kind: InputKind::Dir,
        source: InputSource::Cache {
            key: key.to_owned(),
            entry,
        },
        identity: None,
    })
}

/// The manifest for `plans` over `project` (spec §4.2): the referenced assets, once each in id
/// order, and the files of the faces the project pins (every face a caption can ask for, its
/// fallbacks included). `font_cache`: the job reads the server's font cache.
pub fn build_manifest(
    project: &Project,
    plans: &[FramePlan],
    font_cache: bool,
) -> Result<Built, CoreError> {
    let pinned: BTreeSet<&str> = project
        .fonts
        .pins
        .values()
        .map(|p| p.sha256.as_str())
        .collect();
    manifest_of(
        project,
        &referenced_assets(plans),
        |sha| pinned.contains(sha),
        font_cache,
    )
}

/// The manifest of a render over a whole range (plan 6E Decision 8): exactly `assets` (what
/// `eval::range::references` found, not what sampled plans show), once each in id order (one
/// whose original is not here is bound absent, never dropped), and the font files of the faces
/// in `fonts` (their SHA-256s). It never lists a proxy: a render reads originals only (owner
/// answer 4).
pub fn build_manifest_for(
    project: &Project,
    assets: &BTreeSet<String>,
    fonts: &BTreeSet<String>,
    font_cache: bool,
) -> Result<Built, CoreError> {
    manifest_of(project, assets, |sha| fonts.contains(sha), font_cache)
}

fn manifest_of(
    project: &Project,
    ids: &BTreeSet<String>,
    font: impl Fn(&str) -> bool,
    font_cache: bool,
) -> Result<Built, CoreError> {
    let mut inputs = Vec::new();
    let mut legacy = BTreeMap::new();
    let mut assets = Vec::new();
    for a in ids.iter().filter_map(|id| project.assets.get(id)) {
        let (m, input, stored) = asset_input(a)?;
        assets.push(m);
        inputs.push(input);
        legacy.extend(stored.map(|s| (a.id.clone(), s)));
    }
    // Every font asset that pins a face the job may use: several may pin one face, and the
    // worker tries each (the binding leaves out one whose bytes are not the face).
    let mut files = Vec::new();
    for a in project
        .assets
        .values()
        .filter(|a| a.kind == AssetKind::Font)
    {
        let Some(sha256) = a.font.as_ref().map(|f| &f.sha256) else {
            continue;
        };
        if !font(sha256) {
            continue;
        }
        let (input, stored) = input_of(a, Some(sha256))?;
        files.push(FontFileRef {
            sha256: sha256.clone(),
            input: input.name.clone(),
        });
        inputs.push(input);
        legacy.extend(stored.map(|s| (a.id.clone(), s)));
    }
    files.sort_by(|a, b| (&a.sha256, &a.input).cmp(&(&b.sha256, &b.input)));
    if font_cache {
        inputs.push(fonts_input());
    }
    Ok(Built {
        manifest: RenderManifest {
            version: MANIFEST_VERSION,
            assets,
            fonts: ManifestFonts {
                cache_input: font_cache.then(InputName::fonts),
                files,
            },
            pcm: Default::default(),
        },
        inputs: JobInputs::new(inputs),
        legacy,
    })
}

/// `manifest` with each asset's `proxies` set from `found` (by fingerprint; an asset with no
/// entry there keeps none), and each listed entry's input added to `inputs`.
pub fn with_proxies(
    manifest: &mut RenderManifest,
    inputs: &mut JobInputs,
    found: &BTreeMap<String, Vec<ManifestProxy>>,
) -> Result<(), CoreError> {
    for a in &mut manifest.assets {
        a.proxies = found.get(&a.fingerprint).cloned().unwrap_or_default();
        for p in &a.proxies {
            inputs.add(cache_input(&p.key, CacheEntry::Proxy)?);
        }
    }
    Ok(())
}

/// `manifest`'s `pcm` set from `found` (by fingerprint: each asset whose fingerprint has an
/// entry), and each entry's input added to `inputs`.
pub fn with_pcm(
    manifest: &mut RenderManifest,
    inputs: &mut JobInputs,
    found: &BTreeMap<String, ManifestPcm>,
) -> Result<(), CoreError> {
    manifest.pcm.clear();
    for a in &manifest.assets {
        if let Some(entry) = found.get(&a.fingerprint) {
            manifest.pcm.insert(a.asset.clone(), entry.clone());
            inputs.add(cache_input(&entry.key, CacheEntry::Pcm48)?);
        }
    }
    Ok(())
}

/// The job's `dir/inputs.json`, read as [`read_manifest`] reads.
pub fn read_inputs(dir: &Path) -> Result<JobInputs, CoreError> {
    read_in(dir, "inputs.json")
}

/// The job's `dir/manifest.json`, read as `write_json` writes: through `fin_shm`'s checked
/// open, below the job directory with the host's own links above it resolved.
pub fn read_manifest(dir: &Path) -> Result<RenderManifest, CoreError> {
    read_in(dir, "manifest.json")
}

fn read_in<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Result<T, CoreError> {
    use std::io::Read;
    let dir = match (dir.parent(), dir.file_name()) {
        (Some(job), Some(last)) => fin_shm::JobDir::resolve(job)?.root.join(last),
        _ => dir.to_path_buf(),
    };
    let cap = 16 << 20;
    let file = fin_shm::checked_open(&dir.join(name), cap)?;
    let mut text = Vec::new();
    file.take(cap)
        .read_to_end(&mut text)
        .map_err(|e| CoreError::new("IO_ERROR", format!("cannot read {name}: {e}")))?;
    serde_json::from_slice(&text)
        .map_err(|e| CoreError::new("JOB_INPUT_INVALID", format!("{name}: {e}")))
}

/// Writes `value` as `dir/name` (compact JSON) through `fin_shm::write_input`: a temporary
/// file made new (0600), synced and renamed over the target, below `dir` with no link at any
/// segment. `dir` is the job's own `in/` directory.
pub fn write_json(dir: &Path, name: &str, value: &impl Serialize) -> Result<(), CoreError> {
    let bytes = serde_json::to_vec(value)
        .map_err(|e| CoreError::new("INTERNAL", format!("cannot encode {name}: {e}")))?;
    // The host's own links above the job directory (macOS `/var`, a symlinked home) are
    // resolved once, as the worker does; the job directory and `in/` themselves may not be links.
    let dir = match (dir.parent(), dir.file_name()) {
        (Some(job), Some(last)) => fin_shm::JobDir::resolve(job)?.root.join(last),
        _ => dir.to_path_buf(),
    };
    fin_shm::write_input(&dir, name, &bytes)
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
