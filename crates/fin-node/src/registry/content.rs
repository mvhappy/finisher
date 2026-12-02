//! What an installed content pack contributes, read from its store folder (8A Task 12a):
//! the font catalogs' text for the font manager, and the caption styles and (6E Task 2b) format
//! templates for `plugin.content.get`. Each is validated again here as the install validated it
//! (a store folder is read-only after install, but nothing here trusts that): a pack that no
//! longer validates serves nothing. A format template is named by its file's own `name`, so
//! serving one parses every template file of the pack (a few hundred bytes each) and any that
//! fails makes the pack serve none.

use fin_core::CoreError;
use fin_media::export::FormatTemplate;
use fin_plugin_api::content_ref::ContentRef;
use fin_plugin_api::{Manifest, PackageFiles, PluginKind};
use fin_registry::plan::DirFiles;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use serde_json::{Value, json};

use super::host::{package_dir, read_manifest};
use super::{Registry, bad_request, on_worker};
use crate::{encode, reject};

/// A caption style of a pack: its name, its title (the `en` message, else the key) and the
/// `CaptionStyle` without its `id`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StyleEntry {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    style: Value,
}

/// An installed content pack's contributions.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackContent {
    id: String,
    version: String,
    /// The text of each font catalog file, in manifest order.
    font_catalogs: Vec<String>,
    caption_styles: Vec<StyleEntry>,
}

fn damaged(file: &str, why: impl std::fmt::Display) -> CoreError {
    CoreError::new("PLUGIN_MANIFEST_INVALID", format!("{file}: {why}"))
        .with_details(json!({ "reason": "contentInvalid", "file": file }))
        .with_fix("remove the plugin and install it again")
}

/// The `en` message for `key`, if the pack has a catalogue with it.
fn title(m: &Manifest, files: &DirFiles<'_>, key: &str) -> String {
    let found = m.messages.as_ref().and_then(|dir| {
        let bytes = files.read(&format!("{}/en.json", dir.trim_end_matches('/')))?;
        let catalogue: Value = serde_json::from_slice(&bytes).ok()?;
        catalogue.get(key)?.as_str().map(str::to_string)
    });
    found.unwrap_or_else(|| key.to_string())
}

/// The manifest of the installed content pack at store folder `rel`, and the folder.
fn open_pack(
    base: &std::path::Path,
    rel: &str,
) -> std::result::Result<(Manifest, std::path::PathBuf), CoreError> {
    let dir = package_dir(base, rel).ok_or_else(|| {
        CoreError::new("PLUGIN_NOT_INSTALLED", "not a store folder")
            .with_details(json!({ "reason": "dir" }))
    })?;
    let m =
        read_manifest(&dir).ok_or_else(|| damaged(fin_plugin_api::MANIFEST_FILE, "unreadable"))?;
    if m.kind != PluginKind::Content {
        return Err(damaged(fin_plugin_api::MANIFEST_FILE, "not a content pack"));
    }
    Ok((m, dir))
}

/// A caption style file's bytes as a pack serves them: parsed and validated by
/// `fin_core::captions::parse_style_file` (so `"gap": "2/4"` is `"1/2"`, a positional `text` an
/// object), serialised, without its `id`. Installed packs (`style_entry`) and a person's own
/// (`Registry.canonicalStyle`, 8I Task 7) both serve this.
fn canonical_style_value(bytes: &[u8]) -> std::result::Result<Value, String> {
    let style = fin_core::captions::parse_style_file(bytes)?;
    let mut style = serde_json::to_value(&style).map_err(|e| e.to_string())?;
    if let Some(o) = style.as_object_mut() {
        o.remove("id");
    }
    Ok(style)
}

/// A format template file's bytes as a pack serves them: at most the install cap, through
/// `template::parse_bytes`, serialised.
fn canonical_template_value(bytes: &[u8]) -> std::result::Result<FormatTemplate, String> {
    if bytes.len() > fin_plugin_api::validate::MAX_FORMAT_TEMPLATE_BYTES {
        return Err("larger than 64 KiB".into());
    }
    fin_media::export::template::parse_bytes(bytes)
        .map_err(|e| format!("{}: {}", e.code, e.message))
}

/// One caption style of the pack, its file parsed and validated as at install.
fn style_entry(
    m: &Manifest,
    files: &DirFiles<'_>,
    s: &fin_plugin_api::manifest::CaptionStyleContribution,
) -> std::result::Result<StyleEntry, CoreError> {
    let bytes = files
        .read(&s.file)
        .ok_or_else(|| damaged(&s.file, "missing"))?;
    let style = canonical_style_value(&bytes).map_err(|e| damaged(&s.file, e))?;
    Ok(StyleEntry {
        name: s.name.clone(),
        title: s.title.as_deref().map(|k| title(m, files, k)),
        style,
    })
}

/// One caption style of a pack (`plugin.content.get`): only that style's file is parsed, so
/// serving one style does not re-read the pack's font catalogs or its other styles (review L2).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackStyle {
    id: String,
    version: String,
    /// Every caption style name of the pack, for the answer to an unknown name.
    available: Vec<String>,
    /// The style, when the pack has one of that name.
    #[serde(skip_serializing_if = "Option::is_none")]
    found: Option<StyleEntry>,
}

fn read_style(
    base: &std::path::Path,
    rel: &str,
    name: &str,
) -> std::result::Result<PackStyle, CoreError> {
    let (m, dir) = open_pack(base, rel)?;
    let files = DirFiles(&dir);
    let found = match m.contributes.caption_styles.iter().find(|s| s.name == name) {
        Some(s) => Some(style_entry(&m, &files, s)?),
        None => None,
    };
    Ok(PackStyle {
        id: m.id.to_string(),
        version: m.version.to_string(),
        available: m
            .contributes
            .caption_styles
            .iter()
            .map(|s| s.name.clone())
            .collect(),
        found,
    })
}

fn read(base: &std::path::Path, rel: &str) -> std::result::Result<PackContent, CoreError> {
    let (m, dir) = open_pack(base, rel)?;
    let files = DirFiles(&dir);
    let mut font_catalogs = Vec::new();
    for c in &m.contributes.font_catalogs {
        let bytes = files
            .read(&c.file)
            .ok_or_else(|| damaged(&c.file, "missing"))?;
        let text = String::from_utf8(bytes).map_err(|_| damaged(&c.file, "not UTF-8"))?;
        fin_fonts::FontCatalog::from_json(&text).map_err(|e| damaged(&c.file, e.message))?;
        font_catalogs.push(text);
    }
    let mut caption_styles = Vec::new();
    for s in &m.contributes.caption_styles {
        caption_styles.push(style_entry(&m, &files, s)?);
    }
    Ok(PackContent {
        id: m.id.to_string(),
        version: m.version.to_string(),
        font_catalogs,
        caption_styles,
    })
}

/// The format templates of a pack (6E Task 2b): each file through `template::parse`, as at
/// install, in manifest order.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackTemplates {
    id: String,
    version: String,
    templates: Vec<FormatTemplate>,
}

fn read_templates(
    base: &std::path::Path,
    rel: &str,
) -> std::result::Result<PackTemplates, CoreError> {
    let (m, dir) = open_pack(base, rel)?;
    let files = DirFiles(&dir);
    let mut templates = Vec::new();
    for file in m.contributes.format_templates.iter().flatten() {
        let bytes = files.read(file).ok_or_else(|| damaged(file, "missing"))?;
        // The install cap again: a store file that grew after install is not parsed.
        templates.push(canonical_template_value(&bytes).map_err(|e| damaged(file, e))?);
    }
    Ok(PackTemplates {
        id: m.id.to_string(),
        version: m.version.to_string(),
        templates,
    })
}

/// One template of a pack: `{id, version, available: [name], found?: FormatTemplate}`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackTemplate {
    id: String,
    version: String,
    available: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    found: Option<FormatTemplate>,
}

fn read_template(
    base: &std::path::Path,
    rel: &str,
    name: &str,
) -> std::result::Result<PackTemplate, CoreError> {
    let all = read_templates(base, rel)?;
    Ok(PackTemplate {
        available: all.templates.iter().map(|t| t.name.clone()).collect(),
        found: all.templates.into_iter().find(|t| t.name == name),
        id: all.id,
        version: all.version,
    })
}

#[napi]
impl Registry {
    /// Parses a content reference `@<publisher>/<pack>:<name>` (`fin_plugin_api::content_ref`,
    /// the parser `fin` uses too): `{id, name}` JSON, or `INVALID_OP {reason, ref}` (`refShape`
    /// for a bare name, which is always first-party content).
    #[napi(catch_unwind)]
    pub fn parse_content_ref(text: String) -> Result<String> {
        match ContentRef::parse(&text) {
            Ok(r) => encode(&json!({ "id": r.id.to_string(), "name": r.name })),
            Err(e) => Err(reject(
                CoreError::new("INVALID_OP", format!("{text:?}: {e}"))
                    .with_details(json!({ "reason": e.reason(), "ref": text }))
                    .with_fix("name a pack's content as @publisher/pack:name"),
            )),
        }
    }

    /// A caption style file's bytes (a person's own pack's, validated by `validateManifest(dir,
    /// "local")`, 8I Task 7) as an installed pack's style is served: the `CaptionStyle` JSON
    /// without `id`; `PLUGIN_MANIFEST_INVALID {reason: contentInvalid}` when it does not parse.
    #[napi(catch_unwind)]
    pub fn canonical_style(bytes: Buffer) -> Result<String> {
        let v = canonical_style_value(&bytes).map_err(|e| reject(damaged("style", e)))?;
        encode(&v)
    }

    /// A format template file's bytes as an installed pack's template is served: the
    /// `FormatTemplate` JSON; `PLUGIN_MANIFEST_INVALID {reason: contentInvalid}` when it does not
    /// parse.
    #[napi(catch_unwind)]
    pub fn canonical_template(bytes: Buffer) -> Result<String> {
        let t = canonical_template_value(&bytes).map_err(|e| reject(damaged("template", e)))?;
        encode(&t)
    }

    /// The format templates of the installed content pack in `dir`: `{id, version, templates:
    /// [FormatTemplate]}` JSON, every file parsed and validated as at install.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn pack_templates<'e>(&self, env: &'e Env, dir: String) -> Result<Object<'e>> {
        if dir.is_empty() {
            return Err(bad_request("the pack folder", "empty"));
        }
        let inner = self.inner.clone();
        on_worker(env, &self.worker, move || {
            encode(&read_templates(&inner.base, &dir).map_err(reject)?)
        })
    }

    /// The format template `name` of the installed content pack in `dir`: `{id, version,
    /// available: [name], found?: FormatTemplate}` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn pack_template<'e>(&self, env: &'e Env, dir: String, name: String) -> Result<Object<'e>> {
        if dir.is_empty() {
            return Err(bad_request("the pack folder", "empty"));
        }
        let inner = self.inner.clone();
        on_worker(env, &self.worker, move || {
            encode(&read_template(&inner.base, &dir, &name).map_err(reject)?)
        })
    }

    /// The contributions of the installed content pack in `dir` (the folder as `control.db`
    /// records it, `store/@pub/name/<version>-<hash>`): `{id, version, fontCatalogs: [text],
    /// captionStyles: [{name, title?, style}]}` JSON, every file validated as at install.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn pack_content<'e>(&self, env: &'e Env, dir: String) -> Result<Object<'e>> {
        if dir.is_empty() {
            return Err(bad_request("the pack folder", "empty"));
        }
        let inner = self.inner.clone();
        on_worker(env, &self.worker, move || {
            encode(&read(&inner.base, &dir).map_err(reject)?)
        })
    }

    /// One caption style of the installed content pack in `dir`: `{id, version, available:
    /// [name], found?: {name, title?, style}}` JSON, only that style's file read and validated.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn pack_style<'e>(&self, env: &'e Env, dir: String, name: String) -> Result<Object<'e>> {
        if dir.is_empty() {
            return Err(bad_request("the pack folder", "empty"));
        }
        let inner = self.inner.clone();
        on_worker(env, &self.worker, move || {
            encode(&read_style(&inner.base, &dir, &name).map_err(reject)?)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_style_is_the_decoded_model() {
        // The bundled bold style, its `gap` written non-canonically.
        let bold =
            include_str!("../../../../resources/plugins/bundled/captions-basic/styles/bold.json");
        assert!(bold.contains(r#""gap": "1/2""#));
        let raw = bold.replace(r#""gap": "1/2""#, r#""gap": "2/4""#);
        let v = canonical_style_value(raw.as_bytes()).expect("a style");
        assert_eq!(v["gap"], json!("1/2"));
        assert!(v.get("id").is_none());
        assert!(v["text"].is_object());
        // A positional `text` (the `TextStyle` fields in order) is served as the object.
        const TEXT: &str = r#""text": { "family": "Inter", "weight": 700, "italic": false, "size": 72.0, "lineHeight": 1.2, "letterSpacing": 0.0, "align": "center" }"#;
        assert!(bold.contains(TEXT));
        let positional = bold.replace(
            TEXT,
            r#""text": ["Inter", 700, false, 72.0, 1.2, 0.0, "center"]"#,
        );
        let v = canonical_style_value(positional.as_bytes()).expect("a positional style");
        assert_eq!(
            v["text"],
            json!({ "family": "Inter", "weight": 700, "italic": false, "size": 72.0, "lineHeight": 1.2, "letterSpacing": 0.0, "align": "center" })
        );
        // A style file with an `id` is refused, as validation refuses it.
        assert!(canonical_style_value(br#"{"id": "x", "name": "Bold"}"#).is_err());
        assert!(canonical_style_value(b"[]").is_err());
    }

    #[test]
    fn canonical_template_round_trips_a_bundled_template() {
        let raw =
            include_bytes!("../../../../resources/plugins/bundled/formats/templates/av1-web.json");
        let t = canonical_template_value(raw).expect("a template");
        assert_eq!(t.name, "av1-web");
        assert!(canonical_template_value(b"{}").is_err());
        assert!(canonical_template_value(" ".repeat(64 * 1024 + 1).as_bytes()).is_err());
    }
}
