//! What plans and validation need from this binary: content checks over `fin-fonts`, whether a
//! pack's font catalogs merge with the built-in catalog and the installed packs' (as content
//! sync merges them), the running host's API, platform and Node version, and the theme and
//! layout the installed packs offer for 8I's `ui.theme` and `ui.layout` values (8K Task 4).

// Reads an installed plugin's manifest from the plugin store; never a library path.
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

use fin_fonts::FontCatalog;
use fin_plugin_api::manifest::ui::selection::{UiSelection, UiSelectionRequest, select_ui};
use fin_plugin_api::{
    ContentChecks, MANIFEST_FILE, Manifest, Platform, PluginId, PluginKind, SourceClass,
    ValidateCtx, host_api, validate,
};
use fin_registry::Store;
use fin_registry::package::{Limits, LinkFreeDirFiles, check_path};

use super::manifest_read::{ManifestFile, manifest_file};
use fin_registry::plan::{CatalogClash, DirFiles, PlanHost, ValidationReport};
use serde_json::json;

/// Font catalogs are parsed and validated as `fin-fonts` reads them (the built-in catalog's
/// rules: licences, https and immutable source URLs, source hosts, SHA-256 pins); a caption
/// style is a `CaptionStyle` without its `id`, checked by `fin-core` as `style.add` checks
/// the same values; a format template passes `fin_media::export::template::parse`.
pub(crate) struct Checks;

impl ContentChecks for Checks {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String> {
        let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
        FontCatalog::from_json(text)
            .map(|_| ())
            .map_err(|e| e.message)
    }

    fn caption_style(&self, bytes: &[u8]) -> Result<(), String> {
        fin_core::captions::parse_style_file(bytes)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    /// 6E Task 2b: the one template parser (`fin_media::export::template`), its code and the
    /// field's JSON pointer in the reason.
    fn format_template(&self, bytes: &[u8]) -> Result<(), String> {
        fin_media::export::template::parse_bytes(bytes)
            .map(|_| ())
            .map_err(|e| format!("{}: {}", e.code, e.message))
    }

    fn font_families(&self) -> Vec<String> {
        FontCatalog::builtin().families()
    }
}

/// Content checks backed by the server's store so theme font checks also see installed packs'
/// font catalogs (fc §5.6; plan 8K Task 4).
pub(crate) struct StoreChecks {
    families: Vec<String>,
}

impl StoreChecks {
    pub(crate) fn from_store(store: &Store) -> Self {
        Self::from_plugins_dir(store.base())
    }

    pub(crate) fn from_plugins_dir(plugins_dir: &Path) -> Self {
        // A pack whose manifest is a link lends no fonts (`installed_manifests_in` skips it).
        let others = Store::installed_manifests_in(plugins_dir)
            .into_iter()
            .filter(|(_, m)| m.kind == PluginKind::Content)
            .map(|(dir, m)| (m.id.clone(), pack_catalogs(&dir, &m)))
            .collect();
        Self {
            families: installed_catalog(others).families(),
        }
    }
}

impl ContentChecks for StoreChecks {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String> {
        Checks.font_catalog(bytes)
    }

    fn caption_style(&self, bytes: &[u8]) -> Result<(), String> {
        Checks.caption_style(bytes)
    }

    fn format_template(&self, bytes: &[u8]) -> Result<(), String> {
        Checks.format_template(bytes)
    }

    fn font_families(&self) -> Vec<String> {
        self.families.clone()
    }
}

fn parse_catalog(bytes: &[u8]) -> Option<FontCatalog> {
    let text = std::str::from_utf8(bytes).ok()?;
    FontCatalog::from_json(text).ok()
}

/// The font catalogs of the installed pack `m` in `dir`, in manifest order.
fn pack_catalogs(dir: &Path, m: &Manifest) -> Vec<FontCatalog> {
    use fin_plugin_api::PackageFiles;
    let files = LinkFreeDirFiles(dir);
    m.contributes
        .font_catalogs
        .iter()
        .filter_map(|c| files.read(&c.file))
        .filter_map(|b| parse_catalog(&b))
        .collect()
}

/// The built-in catalog with `packs` merged in id order, a pack that does not merge left out
/// whole, as `plugins/content.ts` hands them to the font manager.
fn installed_catalog(mut packs: Vec<(PluginId, Vec<FontCatalog>)>) -> FontCatalog {
    packs.sort_by_key(|p| p.0.to_string());
    let ordered: Vec<Vec<FontCatalog>> = packs.into_iter().map(|(_, c)| c).collect();
    FontCatalog::builtin().merged_packs(&ordered)
}

/// Finds the `<server-data>/plugins` directory for `validateManifest`: `<server_data>/plugins`
/// when given, otherwise inferred when `root` sits at `<plugins>/store/@<publisher>/<name>/<ver>`.
pub(crate) fn plugins_dir_for_validate(root: &Path, server_data: Option<&str>) -> Option<PathBuf> {
    if let Some(sd) = server_data {
        return Some(Path::new(sd).join("plugins"));
    }
    let name = root.parent()?;
    let publisher = name.parent()?;
    if !publisher
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.starts_with('@'))
    {
        return None;
    }
    let store = publisher.parent()?;
    if store.file_name().and_then(|s| s.to_str()) != Some("store") {
        return None;
    }
    store.parent().map(Path::to_path_buf)
}

/// Validates an unpacked plugin directory using installed packs' font catalogs when a store is
/// available (`server_data` or a store path), matching `plan()`'s [`StoreChecks`] rule; a
/// manifest that is there but cannot be read is an error (`validateManifest` rejects it with
/// `IO_ERROR`, 8I Task 7).
pub(crate) fn validate_dir_read(
    root: &Path,
    source: SourceClass,
    node: Option<semver::Version>,
    server_data: Option<&str>,
) -> std::io::Result<ValidationReport> {
    let store_checks = plugins_dir_for_validate(root, server_data)
        .map(|plugins| StoreChecks::from_plugins_dir(&plugins));
    let checks: &dyn ContentChecks = match &store_checks {
        Some(sc) => sc,
        None => &Checks,
    };
    validate_read(root, &ctx_with(source, node, checks))
}

fn refused(root: &Path, reason: &str, message: String) -> ValidationReport {
    ValidationReport {
        ok: false,
        manifest: None,
        errors: vec![fin_plugin_api::Invalid {
            code: "PLUGIN_MANIFEST_INVALID".into(),
            message: format!("{}: {message}", root.display()),
            details: json!({ "path": "", "reason": reason })
                .as_object()
                .cloned()
                .unwrap_or_default(),
        }],
    }
}

/// `root`'s package validated through no link below it: its manifest read once and never
/// through a link ([`manifest_file`]), its files through [`LinkFreeDirFiles`]. Every caller
/// validates an installed, a developer's or a person's package in place, where a file or a
/// folder on its path swapped for a link would bring content from outside the package under
/// its identity (the nightly audit, 8K Task 7). A link the package never names is left alone
/// (a developer's `node_modules`); a named file reached through one is `fileMissing` with the
/// linked part in `details.link` and a message saying to build or copy it into the package.
pub(crate) fn validate_read(root: &Path, ctx: &ValidateCtx) -> std::io::Result<ValidationReport> {
    let bytes = match manifest_file(root)? {
        ManifestFile::Missing => {
            return Ok(refused(root, "missing", format!("no {MANIFEST_FILE}")));
        }
        ManifestFile::Link => {
            return Ok(refused(root, "link", format!("{MANIFEST_FILE} is a link")));
        }
        ManifestFile::Bytes(b) => b,
    };
    Ok(match validate(&bytes, &LinkFreeDirFiles(root), ctx) {
        Ok(m) => ValidationReport {
            ok: true,
            manifest: Some(m),
            errors: Vec::new(),
        },
        Err(errors) => ValidationReport {
            ok: false,
            manifest: None,
            errors: errors.into_iter().map(|e| through_link(root, e)).collect(),
        },
    })
}

/// A `fileMissing` (or a `panelEntry`) whose file is there through a link: the linked part
/// named (above), the error otherwise as it was.
fn through_link(root: &Path, mut e: fin_plugin_api::Invalid) -> fin_plugin_api::Invalid {
    // Only a path the package reader would look up (its name rules, so nothing outside the
    // package is probed), and a panel entry only when its lookup alone failed (an `.html` file
    // outside the host's reserved prefix): another failure keeps its own message.
    let file = match e.reason() {
        Some("fileMissing") => e.details.get("file"),
        Some("panelEntry") => e.details.get("entry"),
        _ => None,
    }
    .and_then(|f| f.as_str())
    .filter(|f| check_path(f, &Limits::default()).is_ok())
    .filter(|f| {
        e.reason() != Some("panelEntry")
            || (f.ends_with(".html")
                && !format!("/{f}")
                    .to_ascii_lowercase()
                    .starts_with(fin_plugin_api::panel::HOST_RESERVED_PREFIX))
    })
    .map(str::to_owned);
    let Some(file) = file else {
        return e;
    };
    let mut at = root.to_path_buf();
    let mut parts = Vec::new();
    for c in file.split('/') {
        at.push(c);
        parts.push(c);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => {
                let link = parts.join("/");
                e.message = format!(
                    "{file} is reached through a link ({link}); a package is read through no \
                     link, so build or copy it into the package"
                );
                e.details.insert("link".into(), json!(link));
                return e;
            }
            Ok(_) => {}
            Err(_) => return e,
        }
    }
    e
}

/// The first of `mine` that does not merge into `base` after the ones before it.
pub(crate) fn clash(base: &FontCatalog, mine: &[Vec<u8>]) -> Option<CatalogClash> {
    // Validated one by one already (`Checks::font_catalog`); a file that is not is the
    // manifest check's to report, so it is skipped here (and indexes follow the manifest).
    let parsed: Vec<(usize, FontCatalog)> = mine
        .iter()
        .enumerate()
        .filter_map(|(i, b)| parse_catalog(b).map(|c| (i, c)))
        .collect();
    let catalogs: Vec<FontCatalog> = parsed.iter().map(|(_, c)| c.clone()).collect();
    let (k, e) = base.first_unmergeable(&catalogs)?;
    let detail = |key: &str| {
        e.details
            .get(key)
            .and_then(|v| v.as_str())
            .map(String::from)
    };
    Some(CatalogClash {
        index: parsed[k].0,
        rule: detail("rule").unwrap_or_else(|| "invalid".into()),
        entry: detail("id"),
        message: e.message,
    })
}

/// The [`PlanHost`] of a server's store.
pub(crate) struct Host<'a> {
    pub(crate) store: &'a Store,
}

impl PlanHost for Host<'_> {
    fn catalog_clash(&self, catalogs: &[Vec<u8>], except: &PluginId) -> Option<CatalogClash> {
        let others = self
            .store
            .installed_manifests()
            .into_iter()
            .filter(|(_, m)| m.id != *except && m.kind == PluginKind::Content)
            .map(|(dir, m)| (m.id.clone(), pack_catalogs(&dir, &m)))
            .collect();
        clash(&installed_catalog(others), catalogs)
    }
}

/// The platform this binary runs on, if it is one plugins can target.
pub(crate) fn platform() -> Option<Platform> {
    let s = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", "x86_64") => "darwin-x64",
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("windows", "x86_64") => "win32-x64",
        ("windows", "aarch64") => "win32-arm64",
        _ => return None,
    };
    serde_json::from_value(serde_json::Value::String(s.into())).ok()
}

pub(crate) fn ctx_with<'a>(
    source: SourceClass,
    node: Option<semver::Version>,
    checks: &'a dyn ContentChecks,
) -> ValidateCtx<'a> {
    ValidateCtx {
        host_api: host_api(),
        features: fin_plugin_api::host_features(),
        platform: platform(),
        source,
        node,
        content_checks: checks,
    }
}

/// The first of the staged plan `plan_id`'s font catalogs that no longer merges with the
/// built-in catalog and the packs in `installed` (package directories relative to `base`, as
/// `control.db` records them), other versions of the plan's own plugin aside: the commit's
/// re-check of the plan-time rule (8A Task 9b, review M2; Task 12c).
pub(crate) fn staged_catalog_clash(
    store: &Store,
    plan_id: &str,
    installed: &[String],
) -> Option<CatalogClash> {
    use fin_plugin_api::PackageFiles;
    let pkg = store.staging_dir().join(plan_id).join("pkg");
    let m = read_manifest(&pkg)?;
    let files = DirFiles(&pkg);
    let mine: Vec<Vec<u8>> = m
        .contributes
        .font_catalogs
        .iter()
        .filter_map(|c| files.read(&c.file))
        .collect();
    if mine.is_empty() {
        return None;
    }
    let others = installed
        .iter()
        .filter_map(|rel| package_dir(store.base(), rel))
        .filter_map(|dir| read_manifest(&dir).map(|other| (dir, other)))
        .filter(|(_, other)| other.id != m.id && other.kind == PluginKind::Content)
        .map(|(dir, other)| (other.id.clone(), pack_catalogs(&dir, &other)))
        .collect();
    clash(&installed_catalog(others), &mine)
}

/// `dir`'s manifest, read as validation reads it ([`manifest_file`]: no link, the exact name), so
/// a pack validation calls missing never counts elsewhere (its catalogs at commit, its content).
pub(super) fn read_manifest(dir: &Path) -> Option<Manifest> {
    match manifest_file(dir) {
        Ok(ManifestFile::Bytes(bytes)) => serde_json::from_slice(&bytes).ok(),
        _ => None,
    }
}

/// `base/<rel>` for a `store/…` package directory, `/`-separated with no `.` or `..` part.
pub(super) fn package_dir(base: &Path, rel: &str) -> Option<std::path::PathBuf> {
    let mut parts = rel.split('/');
    if parts.next() != Some("store") {
        return None;
    }
    let mut p = base.join("store");
    for part in parts {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return None;
        }
        p.push(part);
    }
    Some(p)
}

/// The theme and layout a client shows (8K Task 4; first-class spec §4.3, §5.6, §5.7):
/// `req`'s `ui.theme` and `ui.layout` values, as 8I's value resolver answered them, resolved
/// against the `ui.themes` and `ui.layouts` of the content packs in `req.packs` (package
/// directories relative to `base`, as `control.db` records them). A folder that is not a store
/// folder, or whose manifest does not read, offers nothing: a ref into it falls back and says so.
pub(crate) fn ui_selection(base: &Path, req: &UiSelectionRequest) -> UiSelection {
    let packs: Vec<Manifest> = req
        .packs
        .iter()
        .filter_map(|rel| package_dir(base, rel))
        .filter_map(|dir| read_manifest(&dir))
        .filter(|m| m.kind == PluginKind::Content)
        .collect();
    select_ui(req, &packs.iter().collect::<Vec<_>>())
}
