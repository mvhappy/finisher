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
//!   context, validates each returned document against its schema and 64 KiB bound
//!   (`UI_STATE_INVALID`), enforces the 2 s timeout and no-egress / no-subjob rules, and retires
//!   crashed or hung processes without leaving orphans;
//! - **no contributions:** a plugin declaring no `ui.*` contributions fails with
//!   `UI_NO_CONTRIBUTIONS` rather than passing vacuously.

mod render;

use std::path::{Path, PathBuf};

use fin_plugin_api::manifest::ui::UiContributions;
use fin_plugin_api::validate::ui::{contrast, labels};
use fin_plugin_api::validate::{
    ContentChecks, Invalid, PackageFiles, ValidateCtx, is_package_path, validate,
};
use fin_plugin_api::{MANIFEST_FILE, Manifest, PluginKind, Runtime, host_api, host_features};
use serde_json::{Value, json};

use self::render::{RenderInput, StatefulSurface, run_renders};
use super::judge::finding;
use crate::fixtures::{Snapshot, ui_context};
use crate::plugin::{absolute, raw_executables};
use crate::report::{Finding, Report, UiReport, UiSurfaceReport};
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

fn has_ui_contributions(m: &Manifest) -> bool {
    m.contributes
        .ui
        .as_ref()
        .is_some_and(|u| !u.kinds().is_empty())
}

fn raw_has_ui_object(raw: &Value) -> bool {
    raw.pointer("/contributes/ui")
        .and_then(Value::as_object)
        .is_some_and(|o| !o.is_empty())
}

/// Maps a `fin_plugin_api::validate` refusal into one of the `ui` profile's check buckets.
fn classify_invalid(inv: &Invalid) -> &'static str {
    if inv.code == "UI_AGENT_PARITY" {
        return "parity";
    }
    if inv.code == "UI_LABEL_MISSING" {
        return "labels";
    }
    let path = inv
        .details
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("");
    let reason = inv
        .details
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("");
    if path.starts_with("/contributes/ui/themes")
        || matches!(
            reason,
            "themeName"
                | "duplicateTheme"
                | "tokenLocked"
                | "tokenUnknown"
                | "tokenCssOrUrl"
                | "tokenValue"
                | "fontFamilyUnknown"
        )
    {
        return "theme";
    }
    if matches!(
        reason,
        "commandUnknown"
            | "foreignCommand"
            | "agentOnlyCommand"
            | "commandRef"
            | "argUnknown"
            | "argPointer"
            | "buttonTarget"
            | "menuTarget"
            | "menuArgIdsOnly"
            | "menuArgType"
            | "menuActionArgs"
            | "panelCommands"
            | "toolGeometry"
            | "uiOnlyCommand"
    ) {
        return "commands";
    }
    if path.starts_with("/contributes/ui/keybindings")
        || path.starts_with("/contributes/ui/keymaps")
        || matches!(
            reason,
            "chord"
                | "reservedChord"
                | "duplicateKeybinding"
                | "bindingTarget"
                | "trustActionUnbindable"
                | "keymapCount"
                | "keymapName"
                | "duplicateKeymap"
                | "keymapExtends"
                | "keymapExtendsCycle"
                | "keymapExtendsDepth"
        )
    {
        return "keybindings";
    }
    if path.contains("/dependsOn")
        || path.contains("/state")
        || matches!(
            reason,
            "stateSchema"
                | "stateUndeclared"
                | "statePointer"
                | "contextPath"
                | "liveSource"
                | "liveSourceUnknown"
        )
    {
        return "state";
    }
    if path.starts_with("/messages")
        || path.starts_with("/locales")
        || matches!(
            reason,
            "messageKey"
                | "messageKeyMissing"
                | "messagesMissing"
                | "localeEnMissing"
                | "messagesCatalogue"
                | "locale"
        )
    {
        return "messages";
    }
    if inv.code == "UI_SPACE_UNKNOWN"
        || path.starts_with("/contributes/ui")
        || inv.message.contains("contributes.ui")
    {
        return "surfaces";
    }
    "manifest"
}

fn push_invalid_findings(problems: Vec<Invalid>, out: &mut Vec<Finding>) {
    for p in problems {
        let check = classify_invalid(&p);
        let subject = p
            .details
            .get("surface")
            .and_then(Value::as_str)
            .or_else(|| p.details.get("command").and_then(Value::as_str))
            .or_else(|| p.details.get("path").and_then(Value::as_str))
            .map(str::to_owned);
        out.push(finding(
            check,
            &p.code,
            subject.as_deref(),
            None,
            p.message,
            Value::Object(p.details),
        ));
    }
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

fn collect_ui_report(m: &Manifest) -> (UiReport, Vec<StatefulSurface<'_>>) {
    let Some(ui) = &m.contributes.ui else {
        return (
            UiReport {
                kinds: Vec::new(),
                surfaces: Vec::new(),
                themes: Vec::new(),
                keymaps: Vec::new(),
                layouts: Vec::new(),
                warnings: Vec::new(),
            },
            Vec::new(),
        );
    };
    let kinds = ui.kinds().into_iter().map(|k| k.key()).collect();
    let mut surfaces = Vec::new();
    let mut stateful = Vec::new();
    collect_surfaces(ui, &mut surfaces, &mut stateful);
    let themes = ui.themes.iter().flatten().map(|t| t.name.clone()).collect();
    let keymaps = ui
        .keymaps
        .iter()
        .flatten()
        .map(|k| k.name.clone())
        .collect();
    let layouts = ui
        .layouts
        .iter()
        .flatten()
        .map(|l| l.name.clone())
        .collect();
    let warnings = labels::warnings(m)
        .into_iter()
        .map(|w| json!({ "code": w.code, "details": w.details }))
        .collect();
    (
        UiReport {
            kinds,
            surfaces,
            themes,
            keymaps,
            layouts,
            warnings,
        },
        stateful,
    )
}

fn collect_surfaces<'a>(
    ui: &'a UiContributions,
    surfaces: &mut Vec<UiSurfaceReport>,
    stateful: &mut Vec<StatefulSurface<'a>>,
) {
    let mut push = |kind: &'static str, id: String, is_stateful: bool| -> usize {
        let idx = surfaces.len();
        surfaces.push(UiSurfaceReport {
            kind,
            id,
            stateful: is_stateful,
            context: None,
            state: None,
            render: None,
        });
        idx
    };
    if let Some(s) = &ui.surfaces {
        for item in s.status_items.iter().flatten() {
            let idx = push("statusItem", item.id.clone(), item.state.is_some());
            if let Some(schema) = &item.state {
                stateful.push(StatefulSurface {
                    report_index: idx,
                    id: &item.id,
                    schema,
                    depends_on: item.depends_on.as_deref().unwrap_or_default(),
                });
            }
        }
        for b in s.badges.iter().flatten() {
            push("badge", b.id.clone(), false);
        }
        for t in s.toasts.iter().flatten() {
            push("toast", t.id.clone(), false);
        }
        for pane in s.panes.iter().flatten() {
            let idx = push("pane", pane.id.clone(), pane.state.is_some());
            if let Some(schema) = &pane.state {
                stateful.push(StatefulSurface {
                    report_index: idx,
                    id: &pane.id,
                    schema,
                    depends_on: pane.depends_on.as_deref().unwrap_or_default(),
                });
            }
        }
        for card in s.cards.iter().flatten() {
            push("card", card.command.clone(), false);
        }
    }
    for x in ui.inspectors.iter().flatten() {
        push("inspector", x.id.clone(), false);
    }
    for x in ui.rail_items.iter().flatten() {
        push("railItem", x.id.clone(), false);
    }
    for x in ui.handles.iter().flatten() {
        push("handle", x.id.clone(), false);
    }
    for x in ui.tools.iter().flatten() {
        push("tool", x.id.clone(), false);
    }
    if let Some(o) = &ui.overlays {
        for x in o
            .timeline
            .iter()
            .flatten()
            .chain(o.preview.iter().flatten())
        {
            push("overlay", x.id.clone(), false);
        }
        for x in o.clip.iter().flatten() {
            push("clipOverlay", x.id.clone(), false);
        }
    }
    for x in ui.editors.iter().flatten() {
        push("editor", x.id.clone(), false);
    }
    for x in ui.panels.iter().flatten() {
        push("panel", x.id.clone(), false);
    }
}

fn no_contributions_finding(label: &str) -> Finding {
    finding(
        "surfaces",
        "UI_NO_CONTRIBUTIONS",
        None,
        None,
        format!("{label} declares no ui.* contributions to test"),
        json!({ "profile": "ui" }),
    )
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
                        findings.push(no_contributions_finding(&m.id.to_string()));
                    }
                    (format!("{}@{}", m.id, m.version), runtime_label(m))
                }
                None => {
                    if !raw_has_ui_object(&raw) {
                        findings.push(no_contributions_finding("manifest"));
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
                content: Vec::new(),
                ui: None,
                calls: Vec::new(),
                findings,
            });
        }
    };

    if !has_ui_contributions(&manifest) {
        findings.push(no_contributions_finding(&manifest.id.to_string()));
        return Ok(Report {
            ok: false,
            profile: "ui",
            plugin: format!("{}@{}", manifest.id, manifest.version),
            runtime: runtime_label(&manifest),
            fixture,
            commands: Vec::new(),
            hooks: Vec::new(),
            analyzers: Vec::new(),
            content: Vec::new(),
            ui: None,
            calls: Vec::new(),
            findings,
        });
    }

    check_contrast(&manifest, &mut findings);
    let (mut ui_report, stateful) = collect_ui_report(&manifest);
    let calls = if manifest.kind == PluginKind::Code && !stateful.is_empty() {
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
        content: Vec::new(),
        ui: Some(ui_report),
        calls,
        findings,
    })
}
