//! Validation rule families (spec §4.1, §4.2; 8A Decision 4).

use crate::support;

use std::cell::RefCell;

use fin_plugin_api::features::host_features;
use fin_plugin_api::{
    ContentChecks, ContributionKind, LOCAL_SERVER_PACK, LOCAL_USER_PACK, Manifest, PackageFiles,
    Platform, SourceClass, ValidateCtx, validate,
};
use semver::Version;
use serde_json::{Value, json};
use support::{
    MemFiles, check, check_with, ctx, ctx_with, fixture, reasons, remove, set, ui_contributes,
};

#[test]
fn content_pack_with_permissions_is_invalid() {
    let v = set(
        fixture("content-pack"),
        "/permissions",
        json!([{ "perm": "project:read" }]),
    );
    assert_eq!(reasons(check(&v)), ["contentPermissions"]);
    let v = set(fixture("content-pack"), "/platforms", json!(["linux-x64"]));
    assert_eq!(reasons(check(&v)), ["contentPlatforms"]);
    let v = set(
        fixture("content-pack"),
        "/runtime",
        json!({ "type": "node", "main": "dist/plugin.mjs", "node": ">=24.22" }),
    );
    assert_eq!(reasons(check(&v)), ["contentRuntime"]);
    let v = set(fixture("content-pack"), "/contributes", json!({}));
    assert_eq!(reasons(check(&v)), ["contentEmpty"]);
}

#[test]
fn code_plugin_needs_runtime_and_platforms() {
    assert!(check(&fixture("code-node")).is_ok());
    let v = remove(fixture("code-node"), "/runtime");
    assert_eq!(reasons(check(&v)), ["codeRuntime"]);
    let v = set(fixture("code-node"), "/platforms", json!([]));
    assert_eq!(reasons(check(&v)), ["codePlatforms"]);
    let v = set(
        fixture("code-node"),
        "/platforms",
        json!(["linux-x64", "linux-x64"]),
    );
    assert_eq!(reasons(check(&v)), ["duplicatePlatform"]);
    let v = set(fixture("code-node"), "/platforms", json!(["linux-riscv64"]));
    assert_eq!(reasons(check(&v)), ["schema"]);
    // A code plugin with nothing to contribute installs (8A Decision 4).
    assert!(
        check(&fixture("code-native"))
            .unwrap()
            .contributes
            .is_empty()
    );
}

#[test]
fn node_runtime_needs_min_version() {
    for ok in [">=24.22", "^24", "24.*", "~24.22.2", ">=24.22, <30"] {
        let v = set(fixture("code-node"), "/runtime/node", json!(ok));
        assert!(check(&v).is_ok(), "{ok}");
    }
    for bad in ["*", "<30", "<=29.9"] {
        let v = set(fixture("code-node"), "/runtime/node", json!(bad));
        assert_eq!(reasons(check(&v)), ["nodeMinVersion"], "{bad}");
    }
    let v = remove(fixture("code-node"), "/runtime/node");
    assert_eq!(reasons(check(&v)), ["schema"]);
    let v = set(
        fixture("code-node"),
        "/runtime/main",
        json!("dist/plugin.js"),
    );
    let files = MemFiles::full().with("dist/plugin.js", b"");
    assert_eq!(
        reasons(check_with(&v, &files, &ctx(SourceClass::Registry))),
        ["nodeMain"]
    );
}

#[test]
fn exec_per_platform_matches_platforms() {
    let v = set(
        fixture("code-native"),
        "/platforms",
        json!(["darwin-arm64"]),
    );
    assert_eq!(reasons(check(&v)), ["execPlatforms"]);
    let v = set(
        fixture("code-native"),
        "/platforms",
        json!(["darwin-arm64", "linux-x64", "win32-x64"]),
    );
    assert_eq!(reasons(check(&v)), ["execPlatforms"]);
    let m = check(&fixture("code-native")).unwrap();
    assert_eq!(
        m.executables(),
        ["bin/darwin-arm64/tools", "bin/linux-x64/tools"]
    );
}

#[test]
fn every_referenced_file_exists() {
    for (fixture_name, file, pointer) in [
        (
            "code-native",
            "bin/linux-x64/tools",
            "/runtime/exec/linux-x64",
        ),
        ("code-native", "i18n/de.json", "/locales/1"),
        ("code-node", "dist/plugin.mjs", "/runtime/main"),
        (
            "content-pack",
            "fonts/catalog.json",
            "/contributes/fontCatalogs/0/file",
        ),
        (
            "content-pack",
            "styles/bold-pop.json",
            "/contributes/captionStyles/0/file",
        ),
    ] {
        let files = MemFiles::full().without(file);
        let errs = check_with(&fixture(fixture_name), &files, &ctx(SourceClass::Registry))
            .expect_err(file);
        assert_eq!(errs.len(), 1, "{file}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("fileMissing"));
        assert_eq!(errs[0].path(), Some(pointer));
    }
    for bad in [
        "../styles/bold-pop.json",
        "/styles/bold-pop.json",
        "styles\\bold-pop.json",
        "C:/styles/bold-pop.json",
        "styles//bold-pop.json",
        "styles/./bold-pop.json",
        "",
    ] {
        let v = set(
            fixture("content-pack"),
            "/contributes/captionStyles/0/file",
            json!(bad),
        );
        assert_eq!(reasons(check(&v)), ["path"], "{bad:?}");
    }
    let v = set(
        fixture("content-pack"),
        "/contributes/captionStyles/0/file",
        json!("finisher-plugin.json"),
    );
    let files = MemFiles::full().with("finisher-plugin.json", b"{}");
    assert_eq!(
        reasons(check_with(&v, &files, &ctx(SourceClass::Registry))),
        ["fileMissing"]
    );
}

#[test]
fn message_keys_in_en_catalogue() {
    let files = MemFiles::full().with("i18n/en.json", br#"{"model.tiny": "x"}"#);
    let errs = check_with(
        &fixture("content-pack"),
        &files,
        &ctx(SourceClass::Registry),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].reason(), Some("messageKeyMissing"));
    assert_eq!(errs[0].path(), Some("/contributes/captionStyles/0/title"));
    // Other catalogues may lag behind `en`.
    let files = MemFiles::full().with("i18n/de.json", b"{}");
    assert!(check_with(&fixture("code-native"), &files, &ctx(SourceClass::Registry)).is_ok());
    let v = set(fixture("code-native"), "/locales", json!(["de"]));
    assert_eq!(reasons(check(&v)), ["localeEnMissing"]);
    let v = remove(fixture("content-pack"), "/messages");
    let v = remove(v, "/locales");
    assert_eq!(reasons(check(&v)), ["messagesMissing"]);
    let files = MemFiles::full().with("i18n/en.json", br#"{"style.boldPop": 1}"#);
    assert_eq!(
        reasons(check_with(
            &fixture("content-pack"),
            &files,
            &ctx(SourceClass::Registry)
        )),
        ["messagesCatalogue"]
    );
    let v = set(
        fixture("content-pack"),
        "/contributes/captionStyles/0/title",
        json!("Bold Pop"),
    );
    assert_eq!(reasons(check(&v)), ["messageKey"]);
    let v = set(fixture("content-pack"), "/locales", json!(["en", "EN_us"]));
    let r = reasons(check(&v));
    assert!(r.contains(&"locale".to_string()), "{r:?}");
}

#[test]
fn unconsumable_kind_refused() {
    let host = fin_plugin_api::host_api();
    let mut refused = 0;
    for kind in ContributionKind::ALL {
        if fin_plugin_api::consumable(&host_features()).contains(&kind) {
            continue;
        }
        refused += 1;
        // A UI kind is a key of `contributes.ui`, a sub-kind inside its parent's.
        let v = match kind.key().strip_prefix("ui.") {
            Some(_) => set(
                fixture("content-pack"),
                "/contributes/ui",
                ui_contributes(kind.key()),
            ),
            None => set(
                fixture("content-pack"),
                &format!("/contributes/{}", kind.key()),
                json!([]),
            ),
        };
        let errs = check(&v).unwrap_err();
        assert_eq!(errs.len(), 1, "{}: {errs:?}", kind.key());
        assert_eq!(errs[0].code, "PLUGIN_CONTRIBUTION_UNSUPPORTED");
        assert_eq!(errs[0].details["kind"], json!(kind.key()));
        assert_eq!(errs[0].details["hostApi"], json!(host.to_string()));
        assert_eq!(
            errs[0].details["feature"],
            json!(format!("kind:{}", kind.key()))
        );
    }
    // The host consumes exactly the kinds of the table (`consumable.rs` pins its history).
    assert_eq!(
        refused,
        ContributionKind::ALL.len() - fin_plugin_api::consumable(&host_features()).len()
    );
    // A misspelt kind is refused the same way, never ignored.
    let v = set(
        fixture("content-pack"),
        "/contributes/fontCatalog",
        json!([]),
    );
    assert_eq!(reasons(check(&v)), ["PLUGIN_CONTRIBUTION_UNSUPPORTED"]);
    // A host API that does not consume them refuses the 8A kinds too.
    let mut c = ctx(SourceClass::Registry);
    c.host_api = Version::new(2, 0, 0);
    c.features = Default::default();
    let v = set(fixture("content-pack"), "/hostApi", json!(">=1.0"));
    let codes: Vec<String> = check_with(&v, &MemFiles::full(), &c)
        .unwrap_err()
        .iter()
        .map(|e| e.code.clone())
        .collect();
    assert_eq!(
        codes,
        [
            "PLUGIN_CONTRIBUTION_UNSUPPORTED",
            "PLUGIN_CONTRIBUTION_UNSUPPORTED"
        ]
    );
}

/// Records what it was asked and refuses files containing `bad`.
#[derive(Default)]
struct Recorder {
    fonts: RefCell<Vec<Vec<u8>>>,
    styles: RefCell<Vec<Vec<u8>>>,
    templates: RefCell<Vec<Vec<u8>>>,
}

impl ContentChecks for Recorder {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String> {
        self.fonts.borrow_mut().push(bytes.to_vec());
        refuse_bad(bytes)
    }

    fn caption_style(&self, bytes: &[u8]) -> Result<(), String> {
        self.styles.borrow_mut().push(bytes.to_vec());
        refuse_bad(bytes)
    }

    fn format_template(&self, bytes: &[u8]) -> Result<(), String> {
        self.templates.borrow_mut().push(bytes.to_vec());
        refuse_bad(bytes)
    }
}

fn refuse_bad(bytes: &[u8]) -> Result<(), String> {
    if bytes.windows(3).any(|w| w == b"bad") {
        Err("marked bad".into())
    } else {
        Ok(())
    }
}

#[test]
fn font_catalog_contribution_uses_injected_check() {
    let rec = Recorder::default();
    let c = ctx_with(SourceClass::Registry, &rec);
    assert!(check_with(&fixture("content-pack"), &MemFiles::full(), &c).is_ok());
    assert_eq!(*rec.fonts.borrow(), [br#"{"entries": []}"#.to_vec()]);
    let files = MemFiles::full().with("fonts/catalog.json", b"bad catalog");
    let errs = check_with(&fixture("content-pack"), &files, &c).unwrap_err();
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].reason(), Some("fontCatalog"));
    assert_eq!(errs[0].path(), Some("/contributes/fontCatalogs/0/file"));
    assert!(errs[0].message.contains("marked bad"));
}

#[test]
fn caption_style_contribution_uses_injected_check() {
    let rec = Recorder::default();
    let c = ctx_with(SourceClass::Registry, &rec);
    assert!(check_with(&fixture("content-pack"), &MemFiles::full(), &c).is_ok());
    assert_eq!(*rec.styles.borrow(), [br#"{"text": {}}"#.to_vec()]);
    let files = MemFiles::full().with("styles/bold-pop.json", b"bad style");
    let errs = check_with(&fixture("content-pack"), &files, &c).unwrap_err();
    assert_eq!(errs[0].reason(), Some("captionStyle"));
    let styles = json!([
        { "name": "bold-pop", "file": "styles/bold-pop.json" },
        { "name": "bold-pop", "file": "styles/bold-pop.json" },
        { "name": "Bold", "file": "styles/bold-pop.json" }
    ]);
    let v = set(
        fixture("content-pack"),
        "/contributes/captionStyles",
        styles,
    );
    assert_eq!(reasons(check(&v)), ["duplicateStyle", "styleName"]);
    // Without the injected check, a style that is not a JSON object still fails.
    let files = MemFiles::full().with("styles/bold-pop.json", b"[1]");
    assert_eq!(
        reasons(check_with(
            &fixture("content-pack"),
            &files,
            &ctx(SourceClass::Registry)
        )),
        ["captionStyle"]
    );
}

#[test]
fn compatibility_with_the_running_host() {
    let v = set(fixture("code-node"), "/hostApi", json!("^2.0"));
    let errs = check(&v).unwrap_err();
    assert_eq!(errs[0].code, "PLUGIN_HOST_API");
    assert_eq!(errs[0].details["wanted"], json!("^2.0"));
    assert_eq!(
        errs[0].details["host"],
        json!(fin_plugin_api::host_api().to_string())
    );
    let mut c: ValidateCtx = ctx(SourceClass::Registry);
    c.platform = Some(Platform::Win32Arm64);
    c.node = Some(Version::new(24, 21, 0));
    let codes: Vec<String> = check_with(&fixture("code-node"), &MemFiles::full(), &c)
        .unwrap_err()
        .iter()
        .map(|e| e.code.clone())
        .collect();
    assert_eq!(codes, ["PLUGIN_PLATFORM", "PLUGIN_NODE_VERSION"]);
    c.platform = Some(Platform::LinuxArm64);
    c.node = Some(Version::new(24, 22, 2));
    assert!(check_with(&fixture("code-node"), &MemFiles::full(), &c).is_ok());
    // Content packs run anywhere.
    c.platform = Some(Platform::Win32Arm64);
    assert!(check_with(&fixture("content-pack"), &MemFiles::full(), &c).is_ok());
}

#[test]
fn permission_grammar() {
    let net = |origins: Value| {
        set(
            fixture("code-native"),
            "/permissions/1",
            json!({ "perm": "net", "origins": origins }),
        )
    };
    for ok in ["https://api.example.org", "https://a.b.example:8443"] {
        assert!(check(&net(json!([ok]))).is_ok(), "{ok}");
    }
    for bad in [
        "http://api.example.org",
        "https://api.example.org/",
        "https://api.example.org/v1",
        "https://API.example.org",
        "https://localhost",
        "https://user@api.example.org",
        "https://api.example.org:0",
        "https://api.example.org:70000",
        "https://*.example.org",
    ] {
        assert_eq!(reasons(check(&net(json!([bad])))), ["origins"], "{bad}");
    }
    assert_eq!(reasons(check(&net(json!([])))), ["emptyPermissionList"]);
    let dup = net(json!([
        "https://api.example.org",
        "https://api.example.org"
    ]));
    assert_eq!(reasons(check(&dup)), ["duplicateEntry"]);
    let v = set(
        fixture("code-native"),
        "/permissions/0",
        json!({ "perm": "gpu" }),
    );
    let v = set(v, "/permissions/2", json!({ "perm": "gpu" }));
    assert_eq!(reasons(check(&v)), ["duplicatePermission"]);
    // hooks:modify needs the same hook observed.
    let v = set(
        fixture("code-node"),
        "/permissions/1/hooks",
        json!(["PreCommand", "SessionStart"]),
    );
    let errs = check(&v).unwrap_err();
    assert_eq!(errs[0].reason(), Some("modifyWithoutObserve"));
    assert_eq!(errs[0].details["hook"], json!("SessionStart"));
    let v = set(
        fixture("code-node"),
        "/permissions/2/names",
        json!(["Bad Name"]),
    );
    assert_eq!(reasons(check(&v)), ["names"]);
    let v = set(
        fixture("code-node"),
        "/permissions/0/hooks",
        json!(["post-command"]),
    );
    let r = reasons(check(&v));
    assert!(r.starts_with(&["hooks".to_string()]), "{r:?}");
}

#[test]
fn licences_refused_by_source() {
    let v = set(fixture("content-pack"), "/license", json!("CC-BY-NC-4.0"));
    assert_eq!(reasons(check(&v)), ["licenceNonCommercial"]);
    let v = set(
        fixture("content-pack"),
        "/license",
        json!("LicenseRef-acme"),
    );
    assert!(
        check(&v).is_ok(),
        "unknown is a plan warning outside bundled sources"
    );
    assert_eq!(
        reasons(check_with(
            &v,
            &MemFiles::full(),
            &ctx(SourceClass::Bundled)
        )),
        ["licenceUnknown"]
    );
    let v = set(fixture("content-pack"), "/license", json!("GPL-3.0-only"));
    assert!(
        check(&v).is_ok(),
        "copyleft is flagged by the plan, not refused"
    );
    // A bundled plugin is installed with no one to accept copyleft: refused at validation
    // (the build gate is `fin-node`'s `bundled_trees_validate_as_bundled_plugins`), weak
    // copyleft too (audit PLUG-9); from a registry or a dev folder, the plan flags it.
    for (spdx, class) in [
        ("GPL-3.0-only", "copyleft"),
        ("MIT AND LGPL-2.1-only", "copyleft"),
        ("CC-BY-SA-4.0", "copyleft"),
        ("MPL-2.0", "weakCopyleft"),
        ("EPL-2.0 AND MIT", "weakCopyleft"),
    ] {
        let v = set(fixture("content-pack"), "/license", json!(spdx));
        let errs = check_with(&v, &MemFiles::full(), &ctx(SourceClass::Bundled)).unwrap_err();
        assert_eq!(errs.len(), 1, "{spdx}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("licenceCopyleft"), "{spdx}");
        assert_eq!(errs[0].path(), Some("/license"));
        assert_eq!(errs[0].details["class"], json!(class), "{spdx}");
        for source in [SourceClass::Registry, SourceClass::Dev] {
            assert!(
                check_with(&v, &MemFiles::full(), &ctx(source)).is_ok(),
                "{spdx} {source:?}"
            );
        }
    }
    // Attribution-only CC-BY-4.0 is permissive for packages, as for models.
    let v = set(fixture("content-pack"), "/license", json!("CC-BY-4.0"));
    assert!(check_with(&v, &MemFiles::full(), &ctx(SourceClass::Bundled)).is_ok());
    let v = set(
        fixture("code-native"),
        "/models/0/license",
        json!("CC-BY-NC-SA-4.0"),
    );
    assert_eq!(reasons(check(&v)), ["licenceNonCommercial"]);
    let v = set(fixture("code-native"), "/models/0/sha256", json!("ABC"));
    assert_eq!(reasons(check(&v)), ["model"]);
    let v = set(
        fixture("content-pack"),
        "/publisher/url",
        json!("http://acme.example.org"),
    );
    assert_eq!(reasons(check(&v)), ["https"]);
}

/// The content pack fixture contributing `formatTemplates` only, and its files.
fn template_pack(list: Value) -> Value {
    let v = set(
        fixture("content-pack"),
        "/contributes",
        json!({ "formatTemplates": list }),
    );
    set(v, "/hostApi", json!("^1.3"))
}

fn template_files() -> MemFiles {
    MemFiles::full()
        .with("templates/reel.json", br#"{"name": "reel", "version": 1}"#)
        .with(
            "templates/master.json",
            br#"{"name": "master", "version": 1}"#,
        )
        .with(
            "templates/reel-again.json",
            br#"{"name": "reel", "version": 2}"#,
        )
}

#[test]
fn format_template_contribution_uses_injected_check() {
    let rec = Recorder::default();
    let c = ctx_with(SourceClass::Registry, &rec);
    let list = json!(["templates/reel.json", "templates/master.json"]);
    assert!(check_with(&template_pack(list.clone()), &template_files(), &c).is_ok());
    assert_eq!(
        *rec.templates.borrow(),
        [
            br#"{"name": "reel", "version": 1}"#.to_vec(),
            br#"{"name": "master", "version": 1}"#.to_vec()
        ]
    );
    // The injected check's refusal names the entry, the file and why.
    let files = template_files().with("templates/master.json", b"bad template");
    let errs = check_with(&template_pack(list), &files, &c).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(errs[0].reason(), Some("formatTemplate"));
    assert_eq!(errs[0].path(), Some("/contributes/formatTemplates/1"));
    assert_eq!(errs[0].details["file"], json!("templates/master.json"));
    assert!(
        errs[0].message.starts_with("templates/master.json: ")
            && errs[0].message.contains("marked bad"),
        "{}",
        errs[0].message
    );
}

#[test]
fn format_template_files_are_package_paths_unique_and_small() {
    let check_list = |list: Value, files: &MemFiles| {
        reasons(check_with(
            &template_pack(list),
            files,
            &ctx(SourceClass::Registry),
        ))
    };
    let files = template_files();
    // Unsafe or absent files are refused as any referenced file is.
    assert_eq!(
        check_list(json!(["../templates/reel.json", "/abs.json"]), &files),
        ["path", "path"]
    );
    assert_eq!(
        check_list(json!(["templates/none.json"]), &files),
        ["fileMissing"]
    );
    // A template name is the file's own `name`: two files of one name, or one file listed
    // twice, are one pack template twice.
    assert_eq!(
        check_list(
            json!(["templates/reel.json", "templates/reel-again.json"]),
            &files
        ),
        ["duplicateTemplate"]
    );
    assert_eq!(
        check_list(
            json!(["templates/reel.json", "templates/reel.json"]),
            &files
        ),
        ["duplicateTemplate"]
    );
    // Without the injected check, a file that is not a JSON object still fails.
    let files = template_files().with("templates/reel.json", b"[1]");
    assert_eq!(
        check_list(json!(["templates/reel.json"]), &files),
        ["formatTemplate"]
    );
    // A template is a few hundred bytes; a file over the cap is refused unread.
    let max = fin_plugin_api::validate::MAX_FORMAT_TEMPLATE_BYTES;
    assert_eq!(max, 64 * 1024);
    let mut big = br#"{"name": "reel", "title": ""#.to_vec();
    big.resize(max + 1 - 2, b'a');
    big.extend_from_slice(b"\"}");
    assert_eq!(big.len(), max + 1);
    let rec = Recorder::default();
    let c = ctx_with(SourceClass::Registry, &rec);
    let files = template_files().with("templates/reel.json", &big);
    let errs = check_with(&template_pack(json!(["templates/reel.json"])), &files, &c).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("formatTemplateSize"));
    assert_eq!(errs[0].details["bytes"], json!(max + 1));
    assert_eq!(errs[0].details["max"], json!(max));
    assert!(rec.templates.borrow().is_empty());
    // At the cap is fine.
    big.truncate(max - 2);
    big.extend_from_slice(b"\"}");
    let files = template_files().with("templates/reel.json", &big);
    assert!(check_with(&template_pack(json!(["templates/reel.json"])), &files, &c).is_ok());
}

#[test]
fn ui_contributions_are_keyed_by_surface() {
    // Audit PLUG-6: `contributes.ui` is an object of surfaces (first-class spec §3.13, §5.3),
    // each its own kind named `ui.<surface>`, refused by its own kind on a host that does not
    // consume it (as before 8K Task 7). An unknown surface is a schema error (plan 8K Decision
    // 1, `tests/ui_manifest.rs`).
    let v = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({ "panels": [], "themes": [] }),
    );
    let errs = support::past_declarations(
        check_with(
            &v,
            &MemFiles::full(),
            &support::ctx_without_ui(SourceClass::Registry),
        )
        .unwrap_err(),
    );
    assert!(
        errs.iter()
            .all(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED"),
        "{errs:?}"
    );
    let kinds: Vec<&Value> = errs.iter().map(|e| &e.details["kind"]).collect();
    assert_eq!(kinds, [&json!("ui.themes"), &json!("ui.panels")]);
    // An empty `ui` names no surface, so it contributes nothing and asks for no kind: the
    // pack is valid, as an empty `fontCatalogs` is.
    let v = set(fixture("content-pack"), "/contributes/ui", json!({}));
    let m = check(&v).unwrap();
    assert!(m.contributes.unsupported().is_empty());
    assert!(
        !m.contributes
            .kinds()
            .iter()
            .any(|k| k.key().starts_with("ui."))
    );
    // `ui` is not a list: the manifest does not parse.
    let v = set(fixture("content-pack"), "/contributes/ui", json!([]));
    let errs = check(&v).unwrap_err();
    assert_eq!(
        (errs[0].code.as_str(), &errs[0].details["reason"]),
        ("PLUGIN_MANIFEST_INVALID", &json!("schema"))
    );
    assert!(errs[0].message.contains("contributes.ui"), "{errs:?}");
    // Every `ui.*` kind is named by its key, in serde as in the table; `importers` became
    // `fileCommands` (§3.11), and neither `ui` nor `importers` is a kind any more.
    for kind in ContributionKind::ALL {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(kind.key()));
        assert_eq!(ContributionKind::from_key(kind.key()), Some(kind));
    }
    let ui: Vec<&str> = ContributionKind::ALL
        .iter()
        .map(|k| k.key())
        .filter(|k| k.starts_with("ui."))
        .collect();
    assert_eq!(
        ui,
        [
            "ui.surfaces",
            "ui.inspectors",
            "ui.overlays",
            "ui.railItems",
            "ui.menus",
            "ui.keybindings",
            "ui.keymaps",
            "ui.themes",
            "ui.layouts",
            "ui.panels",
            "ui.handles",
            "ui.tools",
            "ui.overlays.clip",
            "ui.editors",
            "ui.surfaces.cards"
        ]
    );
    assert_eq!(
        ContributionKind::from_key("fileCommands"),
        Some(ContributionKind::FileCommands)
    );
    assert_eq!(ContributionKind::from_key("importers"), None);
    assert_eq!(ContributionKind::from_key("ui"), None);
}

/// `v` with its id replaced.
fn with_id(v: Value, id: &str) -> Value {
    set(v, "/id", json!(id))
}

/// Validates `v` from `source` against every fixture file.
fn check_from(v: &Value, source: SourceClass) -> Vec<String> {
    reasons(check_with(v, &MemFiles::full(), &ctx(source)))
}

#[test]
fn local_admits_only_the_two_packs() {
    for id in [LOCAL_USER_PACK, LOCAL_SERVER_PACK] {
        let v = with_id(fixture("content-pack"), id);
        assert!(check_from(&v, SourceClass::Local).is_empty(), "{id}");
        // Registry and Dev refuse the reserved scope as before.
        for source in [SourceClass::Registry, SourceClass::Dev] {
            assert_eq!(
                check_from(&v, source),
                ["reservedPublisher"],
                "{id} {source:?}"
            );
        }
    }
    // Any other `@local/*` id is the reserved scope; any other publisher is not a local pack.
    let v = with_id(fixture("content-pack"), "@local/workspace");
    assert_eq!(check_from(&v, SourceClass::Local), ["reservedPublisher"]);
    let errs = check_with(&v, &MemFiles::full(), &ctx(SourceClass::Local)).unwrap_err();
    assert!(errs[0].message.contains("a person's own packs"), "{errs:?}");
    let v = fixture("content-pack");
    assert_eq!(check_from(&v, SourceClass::Local), ["localPackId"]);
    let v = with_id(fixture("content-pack"), "@finisher/pack");
    assert_eq!(check_from(&v, SourceClass::Local), ["localPackId"]);
}

#[test]
fn local_refuses_code() {
    let v = with_id(fixture("code-node"), LOCAL_USER_PACK);
    assert_eq!(check_from(&v, SourceClass::Local), ["localContentOnly"]);
}

#[test]
fn local_unknown_licence_accepted() {
    // Unknown is not flagged; copyleft is not refused either (only bundled refuses it).
    for spdx in ["LicenseRef-acme", "GPL-3.0-only"] {
        let v = set(
            with_id(fixture("content-pack"), LOCAL_USER_PACK),
            "/license",
            json!(spdx),
        );
        assert!(check_from(&v, SourceClass::Local).is_empty(), "{spdx}");
    }
}

#[test]
fn local_noncommercial_refused() {
    let v = set(
        with_id(fixture("content-pack"), LOCAL_SERVER_PACK),
        "/license",
        json!("CC-BY-NC-4.0"),
    );
    assert_eq!(check_from(&v, SourceClass::Local), ["licenceNonCommercial"]);
}

#[test]
fn bundled_may_not_use_local() {
    for id in [LOCAL_USER_PACK, LOCAL_SERVER_PACK, "@local/captions"] {
        let v = with_id(fixture("content-pack"), id);
        assert_eq!(
            check_from(&v, SourceClass::Bundled),
            ["localReserved"],
            "{id}"
        );
    }
    // The other reserved scopes stay bundled-only.
    let v = with_id(fixture("content-pack"), "@finisher/captions");
    assert!(check_from(&v, SourceClass::Bundled).is_empty());
}

/// A bundled tree on disk; `.1` are the executables the build places later (a native package's
/// binaries are not in the repository's tree), taken as present.
struct DirFiles(std::path::PathBuf, Vec<String>);

impl PackageFiles for DirFiles {
    fn exists(&self, path: &str) -> bool {
        self.1.iter().any(|e| e == path) || self.0.join(path).is_file()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(path)).ok()
    }
}

#[test]
fn bundled_tree_has_no_local_pack() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/plugins/bundled");
    let mut seen = 0;
    for entry in std::fs::read_dir(&root).unwrap() {
        let dir = entry.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        seen += 1;
        let bytes = std::fs::read(dir.join("finisher-plugin.json")).unwrap();
        let manifest: Manifest = serde_json::from_slice(&bytes).unwrap();
        assert!(
            !manifest.id.is_local(),
            "{} uses the @local scope",
            dir.display()
        );
        // Every folder validates as bundled, a native one with its executables (built later,
        // fin-node's `bundled_native` assembles them) taken as present.
        let files = DirFiles(dir.clone(), manifest.executables());
        validate(&bytes, &files, &ctx(SourceClass::Bundled))
            .unwrap_or_else(|e| panic!("{} does not validate: {e:?}", dir.display()));
    }
    assert!(seen > 0, "no bundled trees under {}", root.display());
}
