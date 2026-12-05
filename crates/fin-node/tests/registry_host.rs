//! `StoreChecks` and `validate_dir_read` (`src/registry/host.rs`, 8K Task 4): theme font validation in
//! both `plan()` and `validateManifest` sees built-in plus installed content packs' font catalogs.
//! The crate is a napi `cdylib` with nothing to link natively, so this includes the napi-free
//! `src/registry/host.rs`.

#![allow(dead_code)]
// Builds temporary plugin store trees to test StoreChecks; never reads a library path.
#![allow(clippy::disallowed_methods)]

#[path = "../src/registry/host.rs"]
mod host;
#[path = "../src/registry/manifest_read.rs"]
mod manifest_read;

use std::fs;
use std::path::Path;

use fin_fonts::FontCatalog;
use fin_plugin_api::features::Feature;
use fin_plugin_api::manifest::ui::tokens::BUILTIN_FONT_FAMILIES;
use fin_plugin_api::{ContentChecks, ContributionKind, SourceClass};
use fin_registry::Store;
use serde_json::{Value, json};

const BUILTIN: &str = include_str!("../../fin-fonts/catalog/catalog.json");

fn write_json(dir: &Path, rel: &str, v: &Value) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}

/// One-entry valid font catalog cloned from built-in `noto-sans` with a fresh id, family, and hash.
fn custom_catalog(id: &str, family: &str, seed: u8) -> Value {
    let builtin: Value = serde_json::from_str(BUILTIN).unwrap();
    let mut entry = builtin["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "noto-sans")
        .unwrap()
        .clone();
    entry["id"] = json!(id);
    entry["family"] = json!(family);
    for (k, style) in entry["styles"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        let file = &mut style["file"];
        file["sha256"] = json!(format!("{seed:02x}{k:02x}").repeat(16));
        file["faces"][0]["family"] = json!(family);
    }
    json!({
        "catalogVersion": builtin["catalogVersion"],
        "fallback": [],
        "entries": [entry]
    })
}

fn install_font_pack(plugins_dir: &Path, id: &str, catalog_id: &str, family: &str, seed: u8) {
    let (pub_part, name_part) = id.split_once('/').unwrap();
    let pkg_dir = plugins_dir
        .join("store")
        .join(pub_part)
        .join(name_part)
        .join("1.0.0-000000000000");
    let manifest = json!({
        "manifestVersion": 1,
        "id": id,
        "version": "1.0.0",
        "kind": "content",
        "license": "MIT",
        "publisher": { "name": "Acme" },
        "hostApi": "^1.6.0",
        "messages": "i18n",
        "locales": ["en"],
        "requires": ["kind:fontCatalogs"],
        "contributes": {
            "fontCatalogs": [{ "file": "fonts/catalog.json" }]
        }
    });
    write_json(&pkg_dir, "finisher-plugin.json", &manifest);
    write_json(&pkg_dir, "i18n/en.json", &json!({}));
    write_json(
        &pkg_dir,
        "fonts/catalog.json",
        &custom_catalog(catalog_id, family, seed),
    );
}

fn write_theme_pack(dir: &Path, id: &str, font_family: &str) {
    let manifest = json!({
        "manifestVersion": 1,
        "id": id,
        "version": "1.0.0",
        "kind": "content",
        "license": "MIT",
        "publisher": { "name": "Acme" },
        "hostApi": "^1.6.0",
        "messages": "i18n",
        "locales": ["en"],
        "preview": ["ui.themes"],
        "requires": ["kind:ui.themes", "field:preview"],
        "contributes": {
            "ui": {
                "themes": [{
                    "name": "brand",
                    "base": "dark",
                    "tokens": { "font-ui": font_family }
                }]
            }
        }
    });
    write_json(dir, "finisher-plugin.json", &manifest);
    write_json(dir, "i18n/en.json", &json!({}));
}

#[test]
fn store_checks_sees_builtin_and_installed_pack_fonts() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins_dir = tmp.path().join("plugins");
    let store = Store::open(&plugins_dir).unwrap();

    // Empty store matches built-in families and `BUILTIN_FONT_FAMILIES`.
    let empty_checks = host::StoreChecks::from_store(&store);
    assert_eq!(
        empty_checks.font_families(),
        FontCatalog::builtin().families()
    );
    assert_eq!(
        empty_checks.font_families(),
        BUILTIN_FONT_FAMILIES
            .iter()
            .map(|s| (*s).to_string())
            .collect::<Vec<_>>()
    );

    // After installing a content pack with a font catalog, `StoreChecks` includes its family.
    install_font_pack(
        &plugins_dir,
        "@acme/fonts",
        "acme-display",
        "Acme Display",
        7,
    );
    let checks = host::StoreChecks::from_store(&store);
    let families = checks.font_families();
    assert!(families.contains(&"Inter".to_string()), "{families:?}");
    assert!(
        families.contains(&"Acme Display".to_string()),
        "{families:?}"
    );

    // Validating a theme using `"Acme Display"` passes with `StoreChecks`, fails with built-in
    // `Checks` (`fontFamilyUnknown`).
    let theme_dir = tmp.path().join("theme-pack");
    write_theme_pack(&theme_dir, "@acme/theme", "Acme Display");

    let mut store_ctx = host::ctx_with(SourceClass::Registry, None, &checks);
    store_ctx
        .features
        .insert(Feature::Kind(ContributionKind::UiThemes).id());
    let ok = host::validate_read(&theme_dir, &store_ctx).unwrap();
    assert!(
        ok.ok,
        "expected StoreChecks to accept installed font: {:?}",
        ok.errors
    );

    let mut builtin_ctx = host::ctx_with(SourceClass::Registry, None, &host::Checks);
    builtin_ctx
        .features
        .insert(Feature::Kind(ContributionKind::UiThemes).id());
    let err = host::validate_read(&theme_dir, &builtin_ctx).unwrap();
    assert!(!err.ok);
    assert!(
        err.errors
            .iter()
            .any(|e| e.reason() == Some("fontFamilyUnknown")),
        "{:?}",
        err.errors
    );
}

#[test]
fn validate_dir_uses_installed_pack_fonts_with_server_data_or_store_path() {
    let tmp = tempfile::tempdir().unwrap();
    let server_data = tmp.path().join("server");
    let plugins_dir = server_data.join("plugins");
    install_font_pack(
        &plugins_dir,
        "@acme/fonts",
        "acme-display",
        "Acme Display",
        9,
    );

    let has_font_unknown = |report: &fin_registry::plan::ValidationReport| {
        report
            .errors
            .iter()
            .any(|e| e.reason() == Some("fontFamilyUnknown"))
    };

    // Standalone folder outside the store: without `server_data`, `fontFamilyUnknown` is reported.
    let outside = tmp.path().join("outside-theme");
    write_theme_pack(&outside, "@acme/theme", "Acme Display");
    let report = host::validate_dir_read(&outside, SourceClass::Registry, None, None).unwrap();
    assert!(has_font_unknown(&report), "{:?}", report.errors);

    // Passing `server_data` uses `StoreChecks`, so `"Acme Display"` is known.
    let report = host::validate_dir_read(
        &outside,
        SourceClass::Registry,
        None,
        Some(server_data.to_str().unwrap()),
    )
    .unwrap();
    assert!(!has_font_unknown(&report), "{:?}", report.errors);

    // A folder stored under `<plugins>/store/@acme/theme/1.0.0-...` infers `<plugins>` even when
    // `server_data` is omitted.
    let stored = plugins_dir.join("store/@acme/theme/1.0.0-111111111111");
    write_theme_pack(&stored, "@acme/theme", "Acme Display");
    let report = host::validate_dir_read(&stored, SourceClass::Registry, None, None).unwrap();
    assert!(!has_font_unknown(&report), "{:?}", report.errors);
}

/// A content pack with two themes and a layout in the store folder `rel` under `plugins_dir`.
fn install_look_pack(plugins_dir: &Path, rel: &str, id: &str) {
    let manifest = json!({
        "manifestVersion": 1,
        "id": id,
        "version": "1.0.0",
        "kind": "content",
        "license": "MIT",
        "publisher": { "name": "Acme" },
        "hostApi": "^1.6.0",
        "preview": ["ui.themes", "ui.layouts"],
        "requires": ["kind:ui.themes", "kind:ui.layouts", "field:preview"],
        "contributes": {
            "ui": {
                "themes": [
                    { "name": "midnight", "base": "dark", "tokens": { "bg-canvas": "#050608" } },
                    { "name": "daylight", "base": "light", "tokens": {} }
                ],
                "layouts": [{
                    "name": "edit",
                    "docks": [{ "zone": "left", "surfaces": ["looks", "ghost"] }]
                }]
            }
        }
    });
    write_json(&plugins_dir.join(rel), "finisher-plugin.json", &manifest);
}

#[test]
fn ui_selection_reads_offered_packs_from_the_store() {
    use fin_plugin_api::manifest::ui::selection::UiSelectionRequest;
    use fin_plugin_api::manifest::ui::themes::{ThemeBase, ThemeFallbackReason};
    use fin_plugin_api::manifest::ui::zones::LayoutFallbackReason;

    let tmp = tempfile::tempdir().unwrap();
    let plugins_dir = tmp.path().join("plugins");
    let brand = "store/@acme/brand/1.0.0-000000000000";
    let other = "store/@other/look/1.0.0-000000000000";
    install_look_pack(&plugins_dir, brand, "@acme/brand");
    install_look_pack(&plugins_dir, other, "@other/look");

    let req = |theme: &str, layout: &str, packs: &[&str]| UiSelectionRequest {
        theme: Some(json!(theme)),
        layout: Some(json!(layout)),
        base: ThemeBase::Light,
        packs: packs.iter().map(|p| (*p).to_string()).collect(),
        surfaces: Some(vec!["looks".into()]),
    };

    // The resolver's refs name an offered pack's theme and layout: selected, read from its folder.
    let picked = host::ui_selection(
        &plugins_dir,
        &req("@acme/brand:midnight", "@acme/brand:edit", &[brand]),
    );
    assert_eq!(
        picked.theme.selected.as_deref(),
        Some("@acme/brand:midnight")
    );
    assert_eq!(picked.theme.base, ThemeBase::Dark);
    assert_eq!(picked.layout.selected.as_deref(), Some("@acme/brand:edit"));
    assert_eq!(picked.layout.docks[0].surfaces, vec!["looks"]);
    assert_eq!(picked.layout.skipped_surfaces, vec!["ghost"]);

    // An installed pack that is not offered, an unknown name and a folder outside the store
    // select nothing: each falls back and keeps the ref it could not use.
    for (theme, packs) in [
        ("@other/look:midnight", vec![brand]),
        ("@acme/brand:gone", vec![brand, other]),
        (
            "@acme/brand:midnight",
            vec!["../outside", "store/../../etc"],
        ),
    ] {
        let gone = host::ui_selection(&plugins_dir, &req(theme, "@acme/brand:edit", &packs));
        assert_eq!(gone.theme.selected, None, "{theme} over {packs:?}");
        assert_eq!(gone.theme.requested.as_deref(), Some(theme));
        assert_eq!(gone.theme.fallback, Some(ThemeFallbackReason::UnknownRef));
        assert_eq!(gone.theme.base, ThemeBase::Light);
    }
    // A layout of a pack that is not offered is unknown; a ref of the wrong shape is invalid.
    let no_layout = host::ui_selection(
        &plugins_dir,
        &req("@acme/brand:midnight", "@other/look:edit", &[brand]),
    );
    assert_eq!(
        no_layout.layout.fallback,
        Some(LayoutFallbackReason::UnknownRef)
    );
    assert_eq!(
        no_layout.layout.requested.as_deref(),
        Some("@other/look:edit")
    );
    let bad = host::ui_selection(
        &plugins_dir,
        &req("@acme/brand:midnight", "@x/y:z", &[brand]),
    );
    assert_eq!(bad.layout.fallback, Some(LayoutFallbackReason::InvalidRef));
}

#[test]
fn lut_cube_uses_the_real_parser() {
    // `LUT_3D_SIZE 2` with no table passes a keyword check, not the `.cube` parser.
    let short = b"LUT_3D_SIZE 2\n";
    let cube = b"LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    let tmp = tempfile::tempdir().unwrap();
    let store = host::StoreChecks::from_plugins_dir(tmp.path());
    for checks in [&host::Checks as &dyn ContentChecks, &store] {
        assert_eq!(checks.lut_cube(cube), Ok(()));
        let why = checks.lut_cube(short).unwrap_err();
        assert!(why.contains("LUT_INVALID rowCount"), "{why}");
    }
}

/// `validate_dir_read` reads the package through no link below its root (the nightly audit, 8K Task
/// 7): a linked folder on a file's path or a linked manifest is refused, while a link the
/// package never reads (a developer's `node_modules`) is left alone.
#[cfg(unix)]
#[test]
fn validate_dir_reads_no_link_below_the_package() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let plugins_dir = tmp.path().join("plugins");
    install_font_pack(&plugins_dir, "@acme/fonts", "acme-sans", "Acme Sans", 7);
    // Outside a store, so no installed pack (itself) is read for the font context.
    let pkg = tmp.path().join("pkg");
    fs::rename(
        plugins_dir.join("store/@acme/fonts/1.0.0-000000000000"),
        &pkg,
    )
    .unwrap();
    let ok = |pkg: &Path| host::validate_dir_read(pkg, SourceClass::Registry, None, None).unwrap();
    assert!(ok(&pkg).ok, "{:?}", ok(&pkg).errors);

    // A link nothing reads.
    fs::create_dir(tmp.path().join("elsewhere")).unwrap();
    symlink(tmp.path().join("elsewhere"), pkg.join("node_modules")).unwrap();
    assert!(ok(&pkg).ok, "{:?}", ok(&pkg).errors);

    // The catalog's folder swapped for a link to the same content outside the package.
    let outside = tmp.path().join("fonts-outside");
    fs::rename(pkg.join("fonts"), &outside).unwrap();
    symlink(&outside, pkg.join("fonts")).unwrap();
    let report = ok(&pkg);
    assert!(!report.ok);
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.reason() == Some("fileMissing")
                && e.details.get("link") == Some(&json!("fonts"))
                && e.message.contains("through a link")),
        "{:?}",
        report.errors
    );
    fs::remove_file(pkg.join("fonts")).unwrap();
    fs::rename(&outside, pkg.join("fonts")).unwrap();
    assert!(ok(&pkg).ok, "{:?}", ok(&pkg).errors);

    // A linked manifest.
    let manifest = pkg.join("finisher-plugin.json");
    fs::rename(&manifest, tmp.path().join("manifest.json")).unwrap();
    symlink(tmp.path().join("manifest.json"), &manifest).unwrap();
    let report = ok(&pkg);
    assert!(!report.ok);
    assert!(
        report.errors.iter().any(|e| e.reason() == Some("link")),
        "{:?}",
        report.errors
    );
}

/// An installed pack whose manifest is a link lends no fonts to another pack's validation: the
/// store scan never reads a linked manifest (8K Task 7).
#[cfg(unix)]
#[test]
fn a_pack_with_a_linked_manifest_lends_no_fonts() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins_dir = tmp.path().join("plugins");
    install_font_pack(&plugins_dir, "@acme/fonts", "acme-sans", "Acme Sans", 7);
    let families = || host::StoreChecks::from_plugins_dir(&plugins_dir).font_families();
    assert!(families().iter().any(|f| f == "Acme Sans"));
    let manifest = plugins_dir.join("store/@acme/fonts/1.0.0-000000000000/finisher-plugin.json");
    let outside = tmp.path().join("manifest.json");
    fs::rename(&manifest, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &manifest).unwrap();
    assert!(!families().iter().any(|f| f == "Acme Sans"));
}

/// An installed pack's manifest is read as validation reads it (`read_manifest`): a linked one
/// counts nowhere, so its catalogs never clash at commit with a plan that did not see them.
#[cfg(unix)]
#[test]
fn read_manifest_reads_no_linked_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let plugins_dir = tmp.path().join("plugins");
    install_font_pack(&plugins_dir, "@acme/fonts", "acme-sans", "Acme Sans", 7);
    let dir = plugins_dir.join("store/@acme/fonts/1.0.0-000000000000");
    assert!(host::read_manifest(&dir).is_some());
    let manifest = dir.join("finisher-plugin.json");
    let outside = tmp.path().join("manifest.json");
    fs::rename(&manifest, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &manifest).unwrap();
    assert!(host::read_manifest(&dir).is_none());
}
