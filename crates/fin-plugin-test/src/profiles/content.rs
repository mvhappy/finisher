//! The `content` conformance profile (8J Task 15; plugins-first-class §7.3):
//! - **definitions (`definition`):** every declared content file (`roles`, `prompts`, `skills`,
//!   `captionStyles`, `fontCatalogs`, `formatTemplates`) validates with its consumer's check
//!   (`fin_plugin_api::definitions::{parse_role, parse_saved_prompt, parse_skill}`,
//!   `fin_core::captions::parse_style_file`, `fin_fonts::FontCatalog::from_json`,
//!   `fin_media::export::template::parse_bytes`, plus cross-checks within the pack such as a saved
//!   prompt's mode against its pack role's ceiling and intra-pack role/skill references);
//! - **names (`names`):** the plugin id is publishable (not a reserved publisher scope or `@dev`),
//!   every definition has a valid qualified `ContentRef` (`@publisher/pack:<local>`), and local
//!   names do not collide within a kind or with reserved prefixes (`default.` role rule ids);
//! - **messages (`messages`):** every referenced message key exists in `messages/en.json`, with
//!   valid locale tags and catalogues;
//! - **scrubber (`scrub`):** agent-facing text (role titles and prompts, saved-prompt titles,
//!   templates and parameter text, skill titles, summaries and bodies, and `en` catalogue values)
//!   holds no host path (`scan::has_data_path`, matching `scrub.ts`'s `stripDataPaths`) and no
//!   forbidden control/bidi/zero-width/tag character (`fin_plugin_api::forbidden_char`; `\n` and
//!   `\t` are allowed in multi-line bodies).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use fin_core::events::payloads::AgentMode;
use fin_plugin_api::content_ref::ContentRef;
use fin_plugin_api::definitions::{
    PromptDefault, RoleDefinition, parse_role, parse_saved_prompt, parse_skill,
};
use fin_plugin_api::validate::{
    ContentChecks, Invalid, PackageFiles, ValidateCtx, forbidden_char, is_package_path, validate,
};
use fin_plugin_api::{MANIFEST_FILE, Manifest, PluginKind, Runtime, host_api, host_features};
use serde_json::{Value, json};

use super::judge::finding;
use crate::plugin::absolute;
use crate::report::{ContentReport, Finding, Report};
use crate::{HarnessError, scan};

/// Reads package files inside `dir`, never following symbolic links or unsafe paths.
struct ContentFiles<'a> {
    dir: &'a Path,
}

impl ContentFiles<'_> {
    fn safe_path(&self, rel: &str) -> Option<std::path::PathBuf> {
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

impl PackageFiles for ContentFiles<'_> {
    fn exists(&self, path: &str) -> bool {
        self.safe_path(path).is_some()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.safe_path(path)?).ok()
    }
}

/// Consumer-level content checks for `fin_plugin_api::validate` (matching `fin-node`'s `Checks`).
struct ConsumerChecks;

impl ContentChecks for ConsumerChecks {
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

fn has_content_contributions(m: &Manifest) -> bool {
    let c = &m.contributes;
    !c.caption_styles.is_empty()
        || !c.font_catalogs.is_empty()
        || c.format_templates.as_ref().is_some_and(|v| !v.is_empty())
        || c.roles.as_ref().is_some_and(|v| !v.is_empty())
        || c.prompts.as_ref().is_some_and(|v| !v.is_empty())
        || c.skills.as_ref().is_some_and(|v| !v.is_empty())
}

fn runtime_label(m: &Manifest) -> &'static str {
    match (&m.kind, &m.runtime) {
        (PluginKind::Content, _) => "content",
        (PluginKind::Code, Some(Runtime::Native { .. })) => "native",
        (PluginKind::Code, Some(Runtime::Node { .. })) => "node",
        (PluginKind::Code, None) => "code",
    }
}

fn mode_rank(mode: AgentMode) -> u8 {
    match mode {
        AgentMode::Plan => 0,
        AgentMode::Draft => 1,
        AgentMode::Auto => 2,
    }
}

/// Maps a `fin_plugin_api::validate` refusal into one of the `content` profile's check buckets.
fn classify_invalid(inv: &Invalid) -> &'static str {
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
    if path == "/id"
        || matches!(
            reason,
            "reservedPublisher"
                | "devPublisher"
                | "idShape"
                | "idPublisher"
                | "idName"
                | "duplicateRole"
                | "duplicatePrompt"
                | "duplicateSkill"
                | "duplicateStyle"
                | "duplicateFormatTemplate"
                | "reservedId"
        )
    {
        return "names";
    }
    if path.starts_with("/contributes/")
        || matches!(
            reason,
            "role"
                | "prompt"
                | "skill"
                | "skillFileName"
                | "agentContentSize"
                | "captionStyle"
                | "fontCatalog"
                | "formatTemplate"
                | "formatTemplateSize"
        )
    {
        return "definition";
    }
    "manifest"
}

fn scrub_check(
    text: &str,
    multiline: bool,
    target: &str,
    field: &str,
    findings: &mut Vec<Finding>,
) {
    if scan::has_data_path(text) {
        findings.push(finding(
            "scrub",
            "CONTENT_SCRUB_FAILED",
            Some(target),
            None,
            format!("{target}: {field} contains a host path"),
            json!({ "field": field, "reason": "path" }),
        ));
    }
    let bad_char = |c: char| -> bool {
        if multiline && matches!(c, '\n' | '\t') {
            return false;
        }
        forbidden_char(c)
    };
    if text.chars().any(bad_char) {
        findings.push(finding(
            "scrub",
            "CONTENT_SCRUB_FAILED",
            Some(target),
            None,
            format!(
                "{target}: {field} contains a forbidden control, bidi, separator or tag character"
            ),
            json!({ "field": field, "reason": "forbiddenChar" }),
        ));
    }
}

fn push_content(
    pack_id: &str,
    kind: &'static str,
    local: &str,
    file: &str,
    sha256: Option<String>,
    out: &mut Vec<ContentReport>,
    findings: &mut Vec<Finding>,
) -> String {
    let qualified = format!("{pack_id}:{local}");
    if let Err(err) = ContentRef::parse(&qualified) {
        findings.push(finding(
            "names",
            "CONTENT_NAME_INVALID",
            Some(file),
            None,
            format!("{file}: {qualified:?} is not a qualified content id: {err}"),
            json!({ "kind": kind, "id": qualified, "reason": err.reason() }),
        ));
    }
    out.push(ContentReport {
        kind,
        id: qualified.clone(),
        file: file.to_owned(),
        sha256,
    });
    qualified
}

fn check_agent_content(
    m: &Manifest,
    files: &ContentFiles<'_>,
    reports: &mut Vec<ContentReport>,
    findings: &mut Vec<Finding>,
) {
    let pack = m.id.to_string();
    let pack = pack.as_str();
    let mut roles: BTreeMap<String, (String, RoleDefinition)> = BTreeMap::new();
    let mut skill_slugs: BTreeSet<String> = BTreeSet::new();

    for file in m.contributes.roles.as_deref().unwrap_or_default() {
        let Some(bytes) = files.read(file) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let Ok(parsed) = parse_role(text) else {
            continue;
        };
        let def = parsed.definition;
        let qid = push_content(
            pack,
            "roles",
            &def.name,
            file,
            Some(parsed.sha256),
            reports,
            findings,
        );
        scrub_check(&def.title, false, &qid, "title", findings);
        scrub_check(&def.prompt.text, true, &qid, "prompt.text", findings);
        roles.insert(def.name.clone(), (qid, def));
    }

    for file in m.contributes.prompts.as_deref().unwrap_or_default() {
        let Some(bytes) = files.read(file) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let Ok(parsed) = parse_saved_prompt(text) else {
            continue;
        };
        let def = parsed.definition;
        let qid = push_content(
            pack,
            "prompts",
            &def.name,
            file,
            Some(parsed.sha256),
            reports,
            findings,
        );
        scrub_check(&def.title, false, &qid, "title", findings);
        scrub_check(&def.template, true, &qid, "template", findings);
        for (i, param) in def.params.iter().enumerate() {
            for (j, val) in param.values.iter().flatten().enumerate() {
                scrub_check(
                    val,
                    false,
                    &qid,
                    &format!("params[{i}].values[{j}]"),
                    findings,
                );
            }
            if let Some(PromptDefault::Text(t)) = &param.default {
                scrub_check(t, false, &qid, &format!("params[{i}].default"), findings);
            }
        }
        // Consumer check: if the prompt names a role in this pack (local or `<pack>:<local>`),
        // that role must exist here and its `modeCeiling` must admit the prompt's `mode`.
        let local_target = if let Some(rest) = def.role.strip_prefix(&format!("{pack}:")) {
            if !roles.contains_key(rest) {
                findings.push(finding(
                    "definition",
                    "CONTENT_ROLE_UNKNOWN",
                    Some(&qid),
                    None,
                    format!("{qid}: role {} is not defined by {pack}", def.role),
                    json!({ "file": file, "field": "role", "role": def.role }),
                ));
                None
            } else {
                Some(rest)
            }
        } else if !def.role.starts_with('@') {
            Some(def.role.as_str())
        } else {
            None
        };
        if let Some(local) = local_target
            && let Some((_, role)) = roles.get(local)
            && mode_rank(def.mode) > mode_rank(role.mode_ceiling)
        {
            findings.push(finding(
                "definition",
                "CONTENT_MODE_ABOVE_CEILING",
                Some(&qid),
                None,
                format!(
                    "{qid}: mode {:?} exceeds role {} ceiling {:?}",
                    def.mode, role.name, role.mode_ceiling
                ),
                json!({
                    "file": file,
                    "field": "mode",
                    "role": role.name,
                    "mode": def.mode,
                    "ceiling": role.mode_ceiling,
                }),
            ));
        }
    }

    for file in m.contributes.skills.as_deref().unwrap_or_default() {
        let Some(bytes) = files.read(file) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let Ok(parsed) = parse_skill(text) else {
            continue;
        };
        let def = parsed.definition;
        let qid = push_content(
            pack,
            "skills",
            &def.slug,
            file,
            Some(parsed.sha256),
            reports,
            findings,
        );
        scrub_check(&def.title, false, &qid, "title", findings);
        scrub_check(&def.summary, false, &qid, "summary", findings);
        scrub_check(&def.text, true, &qid, "text", findings);
        skill_slugs.insert(def.slug);
    }

    // Cross-checks for intra-pack references declared on roles.
    let prefix = format!("{pack}:");
    for (qid, role) in roles.values() {
        for skill in &role.prompt.skills {
            if let Some(local) = skill.strip_prefix(&prefix) {
                if !skill_slugs.contains(local) {
                    findings.push(finding(
                        "definition",
                        "CONTENT_SKILL_UNKNOWN",
                        Some(qid),
                        None,
                        format!("{qid}: skill {skill} is not defined by {pack}"),
                        json!({ "field": "prompt.skills", "skill": skill }),
                    ));
                }
            } else if !skill.starts_with('@') && skill_slugs.contains(skill.as_str()) {
                let expected = format!("{prefix}{skill}");
                findings.push(finding(
                    "names",
                    "CONTENT_SKILL_UNQUALIFIED",
                    Some(qid),
                    None,
                    format!("{qid}: bare skill {skill} is defined by {pack}; write {expected}"),
                    json!({ "field": "prompt.skills", "skill": skill, "expected": expected }),
                ));
            }
        }
        if let Some(spawn) = &role.spawn {
            for target in &spawn.roles {
                if let Some(local) = target.strip_prefix(&prefix)
                    && !roles.contains_key(local)
                {
                    findings.push(finding(
                        "definition",
                        "CONTENT_ROLE_UNKNOWN",
                        Some(qid),
                        None,
                        format!("{qid}: spawn role {target} is not defined by {pack}"),
                        json!({ "field": "spawn.roles", "role": target }),
                    ));
                }
            }
        }
    }
}

fn check_other_content(
    m: &Manifest,
    files: &ContentFiles<'_>,
    reports: &mut Vec<ContentReport>,
    findings: &mut Vec<Finding>,
) {
    let pack = m.id.to_string();
    let pack = pack.as_str();
    for s in &m.contributes.caption_styles {
        let sha = files
            .read(&s.file)
            .and_then(|b| std::str::from_utf8(&b).ok().map(String::from))
            .and_then(|t| fin_plugin_api::canonical_sha256(&t).ok());
        push_content(
            pack,
            "captionStyles",
            &s.name,
            &s.file,
            sha,
            reports,
            findings,
        );
    }
    for (i, c) in m.contributes.font_catalogs.iter().enumerate() {
        let sha = files
            .read(&c.file)
            .and_then(|b| std::str::from_utf8(&b).ok().map(String::from))
            .and_then(|t| fin_plugin_api::canonical_sha256(&t).ok());
        push_content(
            pack,
            "fontCatalogs",
            &format!("catalog-{i}"),
            &c.file,
            sha,
            reports,
            findings,
        );
    }
    for (i, file) in m
        .contributes
        .format_templates
        .as_deref()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let bytes = files.read(file);
        let name = bytes
            .as_deref()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok())
            .and_then(|v| v.get("name").and_then(Value::as_str).map(String::from))
            .unwrap_or_else(|| format!("template-{i}"));
        let sha = bytes
            .as_deref()
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|t| fin_plugin_api::canonical_sha256(t).ok());
        push_content(pack, "formatTemplates", &name, file, sha, reports, findings);
    }
}

fn check_english_messages_scrub(
    m: &Manifest,
    files: &ContentFiles<'_>,
    findings: &mut Vec<Finding>,
) {
    let Some(dir) = m.messages.as_deref() else {
        return;
    };
    let path = format!("{}/en.json", dir.trim_end_matches('/'));
    let Some(bytes) = files.read(&path) else {
        return;
    };
    let Ok(catalogue) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) else {
        return;
    };
    for (key, text) in catalogue {
        scrub_check(&text, false, &path, &key, findings);
    }
}

/// Runs the `content` conformance profile on the plugin in `dir`.
pub fn run(dir: &Path) -> Result<Report, HarnessError> {
    let dir = absolute(dir)?;
    let path = dir.join(MANIFEST_FILE);
    let bytes = std::fs::read(&path).map_err(|e| {
        HarnessError::new("IO_ERROR", format!("read {}: {e}", path.display()))
            .with("op", "read")
            .with("path", path.display().to_string())
    })?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| {
        HarnessError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!("{} is not a valid plugin manifest: {e}", MANIFEST_FILE),
        )
    })?;
    if !has_content_contributions(&manifest) {
        return Err(HarnessError::new(
            "USAGE",
            format!("{} declares no content contributions to test", manifest.id),
        )
        .with("profile", "content"));
    }

    let files = ContentFiles { dir: &dir };
    let ctx = ValidateCtx {
        host_api: host_api(),
        features: host_features(),
        platform: None,
        source: fin_plugin_api::provenance::publishable(),
        node: None,
        content_checks: &ConsumerChecks,
    };

    let mut findings = Vec::new();
    if let Err(problems) = validate(&bytes, &files, &ctx) {
        for p in problems {
            let check = classify_invalid(&p);
            let cmd = p
                .details
                .get("file")
                .and_then(Value::as_str)
                .or_else(|| p.details.get("path").and_then(Value::as_str))
                .map(str::to_owned);
            findings.push(finding(
                check,
                &p.code,
                cmd.as_deref(),
                None,
                p.message,
                Value::Object(p.details),
            ));
        }
    }

    let mut content = Vec::new();
    check_agent_content(&manifest, &files, &mut content, &mut findings);
    check_other_content(&manifest, &files, &mut content, &mut findings);
    check_english_messages_scrub(&manifest, &files, &mut findings);

    Ok(Report {
        ok: findings.is_empty(),
        profile: "content",
        plugin: format!("{}@{}", manifest.id, manifest.version),
        runtime: runtime_label(&manifest),
        fixture: json!({ "source": "none" }),
        commands: Vec::new(),
        hooks: Vec::new(),
        analyzers: Vec::new(),
        content,
        calls: Vec::new(),
        findings,
    })
}
