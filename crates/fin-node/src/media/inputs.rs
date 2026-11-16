//! The pure parts of a media job's inputs (plan 6A Task 12): the plan hashes, the assets the
//! plans reference, the manifest and the atomic writes. Nothing here touches the store or
//! napi, so the unit tests below run natively.
//!
//! - **Plan samples** (Decision 4): [`plan_hash`] is the worker's `plan_hash` (BLAKE3 of the
//!   plan's compact JSON); `evalFrame` answers the same bytes.
//! - **The manifest** lists the assets the plans reference and no others. `original` is the
//!   file the model's stored path names with the facts the worker's opener checks (size, mtime,
//!   file id), or `null` when no regular file is there (Decision 5) or when the host refuses it
//!   (`refused`, never granted): the path is walked one component at a time from the project
//!   folder (a relative path) or the filesystem root (an absolute one) without following a link
//!   ([`walk`]), so a link anywhere below that root, the file itself included, is `link`; a
//!   relative path climbing out of the project folder, or an absolute one holding `..`, is
//!   `escapes`; an absolute media original is granted only when its fast fingerprint, read
//!   through that walk's no-follow open, is the model's (`changed` otherwise: a crafted project
//!   cannot forge the fingerprint of a file it has not read). Those facts come from the stat of
//!   the file's entry in the walked directory's handle, serialised as [`fin_library::Expect`] so
//!   the encodings are the opener's and the worker's open finds that inode.
//! - **Font files** are a face the job may use (a pinned face for a look, the range's faces for
//!   a render) reached by the same walk (relative or absolute) whose bytes hash to the face's
//!   SHA-256 (`font_file`): the worker is granted nothing else from a font asset.
//! - **Writes** go to a temporary name created exclusively and are renamed over the target, so
//!   a half-written file is never read and a link planted at the final name is replaced, not
//!   followed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use fin_core::eval::{EffectPlan, FramePlan, GraphicPlan, Layer, PlanValue};
use fin_core::{AssetKind, CoreError, Project};
use fin_library::RawRel;
use fin_library::source::{NativeSource, Source};
use fin_library::types::{EntryType, Expect, OpenError};
use fin_media::jobs::{
    FontFileRef, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ManifestPcm, ManifestProxy,
    OriginalFile, RenderManifest,
};
use fin_probe::FileMeta;
use serde::Serialize;
use serde_json::json;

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
    l.children
        .iter()
        .flatten()
        .for_each(|c| layer_assets(c, out));
}

/// The ids of every asset `plans` reference: sources, graphic templates, asset-valued effect
/// parameters and slots, through nested layers.
pub fn referenced_assets(plans: &[FramePlan]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    plans
        .iter()
        .flat_map(|p| &p.layers)
        .for_each(|l| layer_assets(l, &mut out));
    out
}

/// `stored` as an absolute path: itself, else below `project_dir`, component by component, so
/// a stored `assets/x.mp4` takes the platform's separator (`…\assets\x.mp4` on Windows, not
/// `…\assets/x.mp4`).
pub(super) fn resolve(project_dir: &Path, stored: &str) -> PathBuf {
    let p = Path::new(stored);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        let mut out = project_dir.to_path_buf();
        out.extend(p.components());
        out
    }
}

/// A stored relative path that climbs out of the project folder, or an absolute one holding
/// `..` (a stored absolute path is canonical).
const ESCAPES: &str = "escapes";
/// A component of the path, the file itself included, is a link (on Windows any name
/// surrogate: a symlink or a junction). It is never followed.
const LINK: &str = "link";
/// An absolute media original whose fast fingerprint is not the model's, or that the opener
/// found changed since its stat.
const CHANGED: &str = "changed";

/// The regular file a stored path names, reached by [`walk`].
struct Found {
    /// The folder walked from (the project folder, or an absolute path's filesystem root) and
    /// the raw chain below it, for `fin_library::open_for_read`.
    root: PathBuf,
    rel: RawRel,
    /// The stat of the file's entry in the walked directory's handle, with its device so the
    /// host's own open crosses a nested mount and checks it.
    expect: Expect,
    /// The manifest's form: the path walked, with those facts (without the device: the worker
    /// opens the file from its own folder).
    file: OriginalFile,
}

/// Walks `stored` without following a link: from `project_dir` (opened as given, as a library
/// root is) when it is relative, from its filesystem root (`/`, `C:\`) when it is absolute; one
/// directory at a time, each component stat'd in its parent's handle (a link is `LINK`) and
/// opened by name from it without following one, so a link swapped in since the stat fails
/// the open. `..` in a relative path is taken lexically, never through the folder it names.
/// `Err(Some(reason))`: refused; `Err(None)`: no regular file there (nothing, a directory, a
/// name that is not UTF-8, which the manifest cannot carry).
fn walk(project_dir: &Path, stored: &str) -> Result<Found, Option<&'static str>> {
    let p = Path::new(stored);
    let absolute = p.is_absolute();
    let mut root = if absolute {
        PathBuf::new()
    } else {
        project_dir.to_path_buf()
    };
    let mut names: Vec<&str> = Vec::new();
    for c in p.components() {
        match c {
            Component::Prefix(_) | Component::RootDir if absolute => root.push(c),
            Component::CurDir => {}
            Component::Normal(n) => names.push(n.to_str().ok_or(None)?),
            Component::ParentDir if !absolute && names.pop().is_some() => {}
            // `..` above the project folder or in an absolute path, or a root or drive prefix
            // on a path that is not absolute (`\x` or `C:x` on Windows).
            _ => return Err(Some(ESCAPES)),
        }
    }
    let (leaf, parents) = names.split_last().ok_or(None)?;
    let source = NativeSource::new(&root);
    let mut dir = source.open_dir(&RawRel::root()).map_err(|_| None)?;
    for name in parents {
        match source.stat_child(&dir, name.as_bytes()) {
            Ok(Some(e)) if e.entry_type == EntryType::Symlink => return Err(Some(LINK)),
            Ok(Some(e)) if e.entry_type == EntryType::Dir => {}
            _ => return Err(None),
        }
        dir = source.open_child(&dir, name.as_bytes()).map_err(|_| None)?;
    }
    let entry = match source.stat_child(&dir, leaf.as_bytes()) {
        Ok(Some(e)) if e.entry_type == EntryType::Symlink => return Err(Some(LINK)),
        Ok(Some(e)) if e.entry_type == EntryType::File => e,
        _ => return Err(None),
    };
    let expect = Expect {
        size: entry.size,
        mtime_ns: entry.mtime_ns,
        file_id: entry.file_id,
        dev: entry.dev,
    };
    let rel =
        RawRel::new(names.iter().map(|n| n.as_bytes().to_vec()).collect()).map_err(|_| None)?;
    let mut path = root.clone();
    path.extend(&names);
    // `Expect`'s own serde form carries the encodings (`mtimeNs` decimal, `fileId` base64).
    let mut wire = serde_json::to_value(&expect).map_err(|_| None)?;
    wire["path"] = json!(path.to_str().ok_or(None)?);
    wire.as_object_mut().ok_or(None)?.remove("dev");
    let file = serde_json::from_value(wire).map_err(|_| None)?;
    Ok(Found {
        root,
        rel,
        expect,
        file,
    })
}

impl Found {
    /// The file walked to, through the library's opener: no link at any component from the
    /// root, the handle's identity checked against the stat, a placeholder never hydrated, and
    /// (once per process) the dataless materialisation turned off (5D Decision 6) as the render
    /// facts do before their first open.
    fn open(&self) -> Result<File, Option<&'static str>> {
        static DENIED: OnceLock<bool> = OnceLock::new();
        if !*DENIED.get_or_init(|| fin_library::process::deny_dataless_materialisation().is_ok()) {
            return Err(Some("io"));
        }
        fin_library::open_for_read(&self.root, &self.rel, &self.expect, false).map_err(
            |e| match e {
                OpenError::NotFound => None,
                OpenError::NameSurrogate => Some(LINK),
                OpenError::CloudOnly => Some("cloudOnly"),
                OpenError::Escapes => Some(ESCAPES),
                OpenError::Changed | OpenError::Io(_) => Some(CHANGED),
            },
        )
    }
}

/// The original of an asset stored at `stored` with the model's `fingerprint`, as a manifest
/// lists it: `(original, refused)` (module docs; `(None, None)` when no regular file is there).
/// Look, listen, render and every asset job take their originals from here.
pub fn manifest_original(
    project_dir: &Path,
    stored: &str,
    fingerprint: &str,
) -> (Option<OriginalFile>, Option<String>) {
    match granted(project_dir, stored, fingerprint) {
        Ok(file) => (Some(file), None),
        Err(why) => (None, why.map(str::to_owned)),
    }
}

fn granted(
    project_dir: &Path,
    stored: &str,
    fingerprint: &str,
) -> Result<OriginalFile, Option<&'static str>> {
    let found = walk(project_dir, stored)?;
    if Path::new(stored).is_absolute() {
        // The user added it from where it is, but a crafted project could name any file the
        // server can read: only one whose bytes it has read carries its fingerprint (renders
        // already require the match: plan 6E Task 7a).
        let mut file = found.open()?;
        let meta = file.metadata().map_err(|_| Some(CHANGED))?;
        let got = fin_probe::fingerprint_reader(&mut file, FileMeta::of(&meta));
        if got.ok().as_deref() != Some(fingerprint) {
            return Err(Some(CHANGED));
        }
    }
    Ok(found.file)
}

/// Whether a stored relative path climbs above the folder it is relative to (an absolute path
/// does not: the user added the file from where it is). The render facts' rule; a manifest
/// applies [`walk`]'s, which also refuses a link and an absolute path holding `..`.
pub fn escapes(stored: &Path) -> bool {
    if stored.is_absolute() {
        return false;
    }
    let mut depth = 0usize;
    for c in stored.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            // `..` above the folder, or a root or drive prefix on a path that is not absolute
            // (`\x` or `C:x` on Windows).
            _ => return true,
        }
    }
    false
}

/// The file of font asset `a` as the manifest lists it, or `None`: [`walk`] refuses its stored
/// path or finds no regular file (a cloud placeholder is never read), it is over
/// `fin_fonts::MAX_FILE_SIZE`, or its bytes are not the face its asset pins (`sha256`). A font
/// asset's path is the project's to say, so without this check a crafted project could name any
/// file the server can read with a cached face's sha256 and have the cold worker granted it.
/// The bytes are read through the walk's no-follow open with the facts the manifest carries,
/// so the worker's open finds the file that was hashed. A face left out is one the worker
/// cannot use: its captions are unmeasured there, as a look reports a face whose bytes are
/// missing.
fn font_file(project_dir: &Path, stored: &str, sha256: &str) -> Option<OriginalFile> {
    use std::io::Read;
    let found = walk(project_dir, stored).ok()?;
    if found.expect.size > fin_fonts::MAX_FILE_SIZE {
        return None;
    }
    let mut bytes = Vec::new();
    found
        .open()
        .ok()?
        .take(fin_fonts::MAX_FILE_SIZE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let ok = bytes.len() as u64 == found.expect.size && fin_fonts::sha256_hex(&bytes) == sha256;
    ok.then_some(found.file)
}

/// The manifest for `plans` over `project` (spec §4.2): the referenced assets, once each in id
/// order, and the files of the faces the project pins (every face a caption can ask for, its
/// fallbacks included), each checked by `font_file`. `font_cache` is the server's font cache
/// root.
pub fn build_manifest(
    project: &Project,
    project_dir: &Path,
    plans: &[FramePlan],
    font_cache: Option<&Path>,
) -> RenderManifest {
    let pinned: BTreeSet<&str> = project
        .fonts
        .pins
        .values()
        .map(|p| p.sha256.as_str())
        .collect();
    manifest_of(
        project,
        project_dir,
        &referenced_assets(plans),
        |sha| pinned.contains(sha),
        font_cache,
    )
}

/// The manifest of a render over a whole range (plan 6E Decision 8): exactly `assets` (what
/// `eval::range::references` found, not what sampled plans show), once each in id order, an
/// asset whose original is not a regular file listed with `original: null` (never dropped), and
/// the font files of the faces in `fonts` (their SHA-256s). It never lists a proxy: a render
/// reads originals only (owner answer 4).
pub fn build_manifest_for(
    project: &Project,
    project_dir: &Path,
    assets: &BTreeSet<String>,
    fonts: &BTreeSet<String>,
    font_cache: Option<&Path>,
) -> RenderManifest {
    manifest_of(
        project,
        project_dir,
        assets,
        |sha| fonts.contains(sha),
        font_cache,
    )
}

fn manifest_of(
    project: &Project,
    project_dir: &Path,
    ids: &BTreeSet<String>,
    font: impl Fn(&str) -> bool,
    font_cache: Option<&Path>,
) -> RenderManifest {
    let assets = ids
        .iter()
        .filter_map(|id| {
            let a = project.assets.get(id)?;
            let (original, refused) = manifest_original(project_dir, &a.path, &a.fingerprint);
            Some(ManifestAsset {
                asset: id.clone(),
                kind: a.kind,
                fingerprint: a.fingerprint.clone(),
                original,
                proxies: Vec::new(),
                refused,
            })
        })
        .collect();
    let mut files: Vec<FontFileRef> = project
        .assets
        .values()
        .filter(|a| a.kind == AssetKind::Font)
        .filter_map(|a| {
            let sha256 = &a.font.as_ref()?.sha256;
            if !font(sha256) {
                return None;
            }
            Some(FontFileRef {
                sha256: sha256.clone(),
                original: font_file(project_dir, &a.path, sha256)?,
            })
        })
        .collect();
    files.sort_by(|a, b| (&a.sha256, &a.original.path).cmp(&(&b.sha256, &b.original.path)));
    RenderManifest {
        version: MANIFEST_VERSION,
        assets,
        fonts: ManifestFonts {
            cache: font_cache.and_then(|p| p.to_str()).map(str::to_owned),
            files,
        },
        pcm: Default::default(),
    }
}

/// The files a worker opens from `manifest` (the assets' originals and the font files), sorted,
/// once each: the job's `sources`, which the kind grants.
pub fn source_files(manifest: &RenderManifest) -> Vec<String> {
    let mut out: Vec<String> = manifest
        .assets
        .iter()
        .filter_map(|a| a.original.as_ref().map(|o| o.path.clone()))
        .chain(manifest.fonts.files.iter().map(|f| f.original.path.clone()))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `manifest` with each asset's `proxies` set from `found` (by fingerprint; an asset with no
/// entry there keeps none).
pub fn with_proxies(manifest: &mut RenderManifest, found: &BTreeMap<String, Vec<ManifestProxy>>) {
    for a in &mut manifest.assets {
        a.proxies = found.get(&a.fingerprint).cloned().unwrap_or_default();
    }
}

/// `manifest`'s `pcm` set from `found` (by fingerprint: each asset whose fingerprint has an
/// entry), and the files a worker reads from those entries (absolute, sorted, once each).
pub fn with_pcm(
    manifest: &mut RenderManifest,
    found: &BTreeMap<String, (ManifestPcm, Vec<String>)>,
) -> Vec<String> {
    manifest.pcm.clear();
    let mut files = Vec::new();
    for a in &manifest.assets {
        if let Some((entry, f)) = found.get(&a.fingerprint) {
            manifest.pcm.insert(a.asset.clone(), entry.clone());
            files.extend(f.iter().cloned());
        }
    }
    files.sort();
    files.dedup();
    files
}

/// The files a worker reads from the proxy entries `manifest` lists (absolute, sorted, once
/// each): the job's `reads`.
pub fn proxy_files(manifest: &RenderManifest) -> Vec<String> {
    let mut out: Vec<String> = manifest
        .assets
        .iter()
        .flat_map(|a| &a.proxies)
        .flat_map(|p| {
            ["proxy.mp4", "table.bin", "meta.json"]
                .map(|f| Path::new(&p.dir).join(f).to_string_lossy().into_owned())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The job's `dir/manifest.json`, read as `write_json` writes: through `fin_shm`'s checked
/// open, below the job directory with the host's own links above it resolved.
pub fn read_manifest(dir: &Path) -> Result<RenderManifest, CoreError> {
    use std::io::Read;
    let dir = match (dir.parent(), dir.file_name()) {
        (Some(job), Some(last)) => fin_shm::JobDir::resolve(job)?.root.join(last),
        _ => dir.to_path_buf(),
    };
    let cap = 16 << 20;
    let file = fin_shm::checked_open(&dir.join("manifest.json"), cap)?;
    let mut text = Vec::new();
    file.take(cap)
        .read_to_end(&mut text)
        .map_err(|e| CoreError::new("IO_ERROR", format!("cannot read manifest.json: {e}")))?;
    serde_json::from_slice(&text)
        .map_err(|e| CoreError::new("JOB_INPUT_INVALID", format!("manifest.json: {e}")))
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
mod tests {
    use super::*;
    use fin_media::jobs::{ProxyCodec, ProxyTier};

    fn asset(id: &str, fp: &str) -> ManifestAsset {
        ManifestAsset {
            asset: id.into(),
            kind: AssetKind::Media,
            fingerprint: fp.into(),
            original: None,
            proxies: Vec::new(),
            refused: None,
        }
    }

    fn proxy(dir: &str) -> ManifestProxy {
        ManifestProxy {
            tier: ProxyTier::Preview,
            key: "k".repeat(64),
            dir: dir.into(),
            codec: ProxyCodec::Av1,
        }
    }

    #[test]
    fn proxies_are_set_by_fingerprint_and_their_files_listed_once() {
        let mut m = RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![asset("a1", "fpA"), asset("a2", "fpB"), asset("a3", "fpA")],
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        };
        let found = BTreeMap::from([("fpA".to_string(), vec![proxy("/c/ab/key")])]);
        with_proxies(&mut m, &found);
        assert_eq!(m.assets[0].proxies, [proxy("/c/ab/key")]);
        assert!(m.assets[1].proxies.is_empty());
        assert_eq!(m.assets[2].proxies, [proxy("/c/ab/key")]);
        assert_eq!(
            proxy_files(&m),
            [
                Path::new("/c/ab/key").join("meta.json").to_str().unwrap(),
                Path::new("/c/ab/key").join("proxy.mp4").to_str().unwrap(),
                Path::new("/c/ab/key").join("table.bin").to_str().unwrap(),
            ]
        );
        // Run again with nothing found: the manifest holds no proxies.
        with_proxies(&mut m, &BTreeMap::new());
        assert!(m.assets.iter().all(|a| a.proxies.is_empty()));
    }

    #[test]
    fn a_relative_stored_path_takes_the_platform_separator() {
        let dir = std::env::temp_dir().join("p");
        assert_eq!(
            resolve(&dir, "assets/rel.mp4"),
            dir.join("assets").join("rel.mp4")
        );
        assert_eq!(
            resolve(&dir, "assets/rel.mp4").to_str().unwrap(),
            dir.join("assets").join("rel.mp4").to_str().unwrap()
        );
    }
}
