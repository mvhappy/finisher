//! The `ui` conformance profile (plan 8K Task 13; first-class spec §5, §7.3):
//! - **surfaces & vocabulary (`surfaces`, `state`, `commands`, `messages`, `manifest`):** runs
//!   `fin_plugin_api::validate` directly against the package files (no copied rules or tables),
//!   validating the closed element vocabulary, host-context paths, live-source boundaries,
//!   expressions, coordinate spaces, gestures, overlays, layouts, panels, editors, cards, and
//!   dangling/foreign command references on every button, tool, card button, menu and keybinding;
//! - **themes (`theme`):** refuses unknown/locked tokens, CSS/font URLs and unknown font families
//!   via `fin_plugin_api::validate`, and runs `fin_plugin_api::validate::ui::contrast::theme_warnings`
//!   — contrast below WCAG AA (`lowContrast`) is a **failure** finding (`ok: false`) in this profile;
//! - **keybindings (`keybindings`):** refuses reserved chords and invalid chord grammar via
//!   `fin_plugin_api::validate`;
//! - **agent parity & labels (`parity`, `labels`):** refuses U7 parity breaches (`UI_AGENT_PARITY`)
//!   and unlabelled controls (`UI_LABEL_MISSING`) identically across bundled, registry and dev
//!   sources via `fin_plugin_api::validate`, and records non-blocking `overlayUnlabelled` warnings
//!   in `UiReport.warnings`;
//! - **state documents (`render`):** for a code plugin whose status items or panes declare `state`,
//!   runs `ui.render` (`plugin.ui` v1) in a warm process through `FakeHost` under a fixture host
//!   context, extracts `state` and validates it identically to the server (`UI_STATE_INVALID`,
//!   `documentJson`), enforces `UI_SURFACE_UNKNOWN` for targeted unknown surfaces, enforces the
//!   2 s timeout and no-egress / no-subjob rules, and terminates crashed or hung process groups
//!   without leaving orphans;
//! - **no contributions:** a plugin declaring no `ui.*` contributions, or a declared `ui.*` kind
//!   with an empty list (e.g. `ui: {"themes": []}`), fails with `UI_NO_CONTRIBUTIONS` rather than
//!   passing vacuously.

mod render;
mod surfaces;

use std::path::{Path, PathBuf};

use fin_plugin_api::validate::ui::contrast;
use fin_plugin_api::validate::{
    ContentChecks, PackageFiles, ValidateCtx, is_package_path, validate,
};
use fin_plugin_api::{MANIFEST_FILE, Manifest, PluginKind, Runtime, host_api, host_features};
use serde_json::{Value, json};

use self::render::{RenderInput, run_renders};
use self::surfaces::{
    collect_ui_report, empty_ui_kinds, has_renderable_surface, has_ui_contributions,
    push_invalid_findings,
};
use super::judge::finding;
use crate::fixtures::{Snapshot, ui_context};
use crate::plugin::{absolute, raw_executables};
use crate::report::{Finding, Report};
use crate::{HarnessError, Options};

/// Reads package files inside `dir`, rejecting unsafe paths and symbolic links while treating
/// declared native executables as present (a source tree may be tested with `--exec`).
struct UiFiles<'a> {
    dir: &'a Path,
    executables: Vec<String>,
}

impl UiFiles<'_> {
    fn safe_path(&self, rel: &str) -> Option<PathBuf> {
        if !is_package_path(rel) {
            return None;
        }
        let mut cur = self.dir.to_path_buf();
        for part in rel.split('/') {
            cur.push(part);
            let meta = std::fs::symlink_metadata(&cur).ok()?;
            if meta.file_type().is_symlink() {
                return None;
            }
        }
        cur.is_file().then_some(cur)
    }
}

impl PackageFiles for UiFiles<'_> {
    fn exists(&self, path: &str) -> bool {
        self.executables.iter().any(|e| e == path) || self.safe_path(path).is_some()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.safe_path(path)?).ok()
    }
}

/// Consumer-level content checks (matching `fin-node` and `profiles/content.rs`) so theme font
/// tokens validate against the built-in font catalog.
struct UiContentChecks;

impl ContentChecks for UiContentChecks {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String> {
        let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
        fin_fonts::FontCatalog::from_json(text)
            .map(|_| ())
            .map_err(|e| e.message)
    }

    fn caption_style(&self, bytes: &[u8]) -> Result<(), String> {
        fin_core::captions::parse_style_file(bytes)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn format_template(&self, bytes: &[u8]) -> Result<(), String> {
        fin_media::export::template::parse_bytes(bytes)
            .map(|_| ())
            .map_err(|e| format!("{}: {}", e.code, e.message))
    }

    fn font_families(&self) -> Vec<String> {
        fin_fonts::FontCatalog::builtin().families()
    }
}

fn runtime_label(m: &Manifest) -> &'static str {
    match (&m.kind, &m.runtime) {
        (PluginKind::Content, _) => "content",
        (PluginKind::Code, Some(Runtime::Native { .. })) => "native",
        (PluginKind::Code, Some(Runtime::Node { .. })) => "node",
        (PluginKind::Code, None) => "code",
    }
}

fn fallback_meta(raw: &Value) -> (String, &'static str) {
    let id = raw.get("id").and_then(Value::as_str).unwrap_or("unknown");
    let ver = raw
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("0.0.0");
    let runtime = match (
        raw.get("kind").and_then(Value::as_str),
        raw.pointer("/runtime/type").and_then(Value::as_str),
    ) {
        (Some("content"), _) => "content",
        (Some("code"), Some("native")) => "native",
        (Some("code"), Some("node")) => "node",
        (Some("code"), _) => "code",
        _ => "unknown",
    };
    (format!("{id}@{ver}"), runtime)
}

fn raw_has_ui_object(raw: &Value) -> bool {
    raw.pointer("/contributes/ui")
        .and_then(Value::as_object)
        .is_some_and(|o| !o.is_empty())
}

/// Runs WCAG AA contrast checks via `fin_plugin_api::validate::ui::contrast::theme_warnings`.
/// Contrast below AA is a failure finding (`code: "lowContrast"`) in the `ui` conformance profile.
fn check_contrast(m: &Manifest, out: &mut Vec<Finding>) {
    for w in contrast::theme_warnings(m) {
        out.push(finding(
            "theme",
            &w.code,
            Some(&w.theme),
            None,
            format!(
                "theme {} fails WCAG AA contrast on {}",
                w.theme,
                w.roles.join(", ")
            ),
            json!({ "theme": w.theme, "roles": w.roles, "pairs": w.pairs }),
        ));
    }
}

fn no_contributions_finding(label: &str, empty_kinds: &[&'static str]) -> Finding {
    if empty_kinds.is_empty() {
        finding(
            "surfaces",
            "UI_NO_CONTRIBUTIONS",
            None,
            None,
            format!("{label} declares no ui.* contributions to test"),
            json!({ "profile": "ui" }),
        )
    } else {
        finding(
            "surfaces",
            "UI_NO_CONTRIBUTIONS",
            None,
            None,
            format!(
                "{label} declares empty ui.* contribution kind(s): {}",
                empty_kinds.join(", ")
            ),
            json!({ "profile": "ui", "emptyKinds": empty_kinds }),
        )
    }
}

/// Runs the `ui` conformance profile on `opts.dir` against `snapshot` and the fixture host context.
pub fn run(opts: &Options, snapshot: &Snapshot) -> Result<Report, HarnessError> {
    let dir = absolute(&opts.dir)?;
    let path = dir.join(MANIFEST_FILE);
    let bytes = std::fs::read(&path).map_err(|e| {
        HarnessError::new("IO_ERROR", format!("read {}: {e}", path.display()))
            .with("op", "read")
            .with("path", path.display().to_string())
    })?;
    let raw: Value = serde_json::from_slice(&bytes).map_err(|e| {
        HarnessError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!("{MANIFEST_FILE} is not valid JSON: {e}"),
        )
    })?;

    let mut fixture_ctx = ui_context(snapshot);
    if let Some(overrides) = &opts.ui_context {
        for (k, v) in overrides {
            fixture_ctx.insert(k.clone(), v.clone());
        }
    }
    let fixture = json!({
        "source": snapshot.source,
        "rev": snapshot.rev,
        "context": Value::Object(fixture_ctx.clone()),
    });

    let files = UiFiles {
        dir: &dir,
        executables: raw_executables(&bytes),
    };
    let ctx = ValidateCtx {
        host_api: host_api(),
        features: host_features(),
        platform: None,
        source: opts
            .source
            .unwrap_or_else(fin_plugin_api::provenance::publishable),
        node: None,
        content_checks: &UiContentChecks,
    };

    let mut findings = Vec::new();
    let manifest = match validate(&bytes, &files, &ctx) {
        Ok(m) => m,
        Err(problems) => {
            push_invalid_findings(problems, &mut findings);
            let parsed = serde_json::from_slice::<Manifest>(&bytes).ok();
            let (plugin_label, runtime) = match &parsed {
                Some(m) => {
                    check_contrast(m, &mut findings);
                    if !has_ui_contributions(m) {
                        let empty = m
                            .contributes
                            .ui
                            .as_ref()
                            .map(empty_ui_kinds)
                            .unwrap_or_default();
                        findings.push(no_contributions_finding(&m.id.to_string(), &empty));
                    }
                    (format!("{}@{}", m.id, m.version), runtime_label(m))
                }
                None => {
                    if !raw_has_ui_object(&raw) {
                        findings.push(no_contributions_finding("manifest", &[]));
                    }
                    fallback_meta(&raw)
                }
            };
            return Ok(Report {
                ok: false,
                profile: "ui",
                plugin: plugin_label,
                runtime,
                fixture,
                commands: Vec::new(),
                hooks: Vec::new(),
                analyzers: Vec::new(),
                file_commands: Vec::new(),
                content: Vec::new(),
                ui: None,
                calls: Vec::new(),
                findings,
            });
        }
    };

    let empty_kinds = manifest
        .contributes
        .ui
        .as_ref()
        .map(empty_ui_kinds)
        .unwrap_or_default();
    if !has_ui_contributions(&manifest) {
        findings.push(no_contributions_finding(
            &manifest.id.to_string(),
            &empty_kinds,
        ));
        return Ok(Report {
            ok: false,
            profile: "ui",
            plugin: format!("{}@{}", manifest.id, manifest.version),
            runtime: runtime_label(&manifest),
            fixture,
            commands: Vec::new(),
            hooks: Vec::new(),
            analyzers: Vec::new(),
            file_commands: Vec::new(),
            content: Vec::new(),
            ui: None,
            calls: Vec::new(),
            findings,
        });
    }
    if !empty_kinds.is_empty() {
        findings.push(no_contributions_finding(
            &manifest.id.to_string(),
            &empty_kinds,
        ));
    }

    check_contrast(&manifest, &mut findings);
    let (mut ui_report, mut stateful) = collect_ui_report(&manifest);

    // When a specific surface is targeted (mirroring `plugin.ui.render`), enforce
    // `UI_SURFACE_UNKNOWN {plugin, surface}` if it is not one of the manifest's status items or
    // panes, otherwise render only that surface.
    let mut skip_renders = false;
    if let Some(target) = opts.ui_surface.as_deref() {
        if !has_renderable_surface(&manifest, target) {
            findings.push(finding(
                "surfaces",
                "UI_SURFACE_UNKNOWN",
                Some(target),
                None,
                format!("{} has no surface {target}", manifest.id),
                json!({ "plugin": manifest.id.to_string(), "surface": target }),
            ));
            skip_renders = true;
        } else {
            stateful.retain(|s| s.id == target);
        }
    }

    let calls = if !skip_renders && manifest.kind == PluginKind::Code && !stateful.is_empty() {
        let input = RenderInput {
            opts,
            dir: &dir,
            manifest: &manifest,
            snapshot,
            fixture_ctx: &fixture_ctx,
            stateful: &stateful,
        };
        run_renders(&input, &mut ui_report, &mut findings)?
    } else {
        Vec::new()
    };

    Ok(Report {
        ok: findings.is_empty(),
        profile: "ui",
        plugin: format!("{}@{}", manifest.id, manifest.version),
        runtime: runtime_label(&manifest),
        fixture,
        commands: Vec::new(),
        hooks: Vec::new(),
        analyzers: Vec::new(),
        file_commands: Vec::new(),
        content: Vec::new(),
        ui: Some(ui_report),
        calls,
        findings,
    })
}
