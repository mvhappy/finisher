//! Manifest validation in Rust (spec §4.1), one module per rule family:
//! - [`kind`]: id (reserved scopes by source: `@local` only from the `local` source, which
//!   admits exactly the two person packs, content only), version, publisher, per-kind fields, runtimes, and compatibility with this
//!   host (`PLUGIN_HOST_API` through [`compat::incompatible`], shared with registry search;
//!   `PLUGIN_PLATFORM`, `PLUGIN_NODE_VERSION`);
//! - [`host_api`]: `requires` lists every derivable feature used (`featureUndeclared`); without
//!   it, `hostApi` admits no host older than the features used (`hostApiTooLow`);
//! - [`permissions`]: grammar, duplicates, `hooks:modify` within `hooks:observe`;
//! - [`files`]: every referenced file is a safe package path and present;
//! - [`messages`]: catalogues and message keys in the `en` catalogue;
//! - [`content`]: contributions: unconsumable kinds refused, consumable ones checked through
//!   the injected [`ContentChecks`], commands' names, timeouts and argument schemas, format
//!   templates' size and unique names, and file commands ([`file_commands`]) where consumed;
//! - [`agent_content`]: the role, saved-prompt and skill files of a pack, each parsed with the
//!   definitions' own checks, named once per kind (8J Task 8);
//! - [`models`]: each model's source (`url` xor a file set with its digest) and the model
//!   licence gate's list;
//! - `analyzers`: the analyzer contributions, whenever listed (8C Task 4);
//! - `slots`: the slot contributions, whenever listed (8H Task 11): names, unique, byte cap, schema;
//! - `codecs`: the codec backends, whenever listed (8H Task 27): ids, capabilities, `mux`
//!   refused, `media:file` for demuxing, the seek cost and each backend's licence;
//! - [`customise`]: `settings`, `profiles` and `suggestions` once consumed (8I Task 2): the
//!   settings' types, bounds, scopes and worst-case size, the fragments' kernel keys and aliases;
//! - [`media`]: `effects`, `transitions`, `generators` and `luts` once consumed (plan 8H Task 2):
//!   kinds, reservations, duplicates, parameters against the pack subset, asset inputs, LUT files;
//! - `ui`: the UI contributions and the `preview` key (plan 8K);
//! - licences (here): `nonCommercial` refused; `unknown`, `copyleft` and `weakCopyleft`
//!   refused for bundled plugins (installed with no one to accept them); a model off the
//!   gate's list refused for bundled plugins (`MODEL_LICENCE_REFUSED`) and a plan warning
//!   elsewhere ([`models::licence_warnings`]). This is fc §2.3's licence-class row, the one
//!   source-dependent licence site.
//!
//! [`check_manifest`] runs the same stages without the package's files, the host or the source:
//! each check that consults one of them is skipped (with the rest of a stage that needs the
//! files), so what it refuses install refuses anywhere (the registry reads an installed
//! manifest through it).
//!
//! The parse stops at the first structural error (serde), unless the manifest's own `hostApi`
//! and `requires`, read leniently, say this host cannot use it (`PLUGIN_HOST_API`, #742); the
//! rule families then report every violation they find.

mod agent_content;
mod analyzers;
mod codecs;
mod command_text;
pub mod compat;
mod content;
mod customise;
pub mod duplicates;
mod file_commands;
mod files;
pub(crate) mod host_api;
mod kind;
mod media;
mod messages;
pub mod models;
mod permissions;
mod slots;
pub mod ui;
mod workflows;

use std::collections::BTreeSet;

use schemars::JsonSchema;
use semver::Version;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::contribution::{ContributionKind, consumable};
use crate::features::FeatureId;
use crate::licence::{LicenceClass, classify};
use crate::manifest::{Manifest, Platform};
use crate::provenance;

pub use agent_content::MAX_AGENT_CONTENT_BYTES;
pub use command_text::{
    MAX_DESCRIPTION_BYTES, MAX_TITLE_CHARS, forbidden_char, property_name_ok, text_key_ok,
};
pub use content::{UiOnlySoleWarning, ui_only_sole_warnings};
pub use customise::{MAX_SETTING_STRING, MAX_SETTINGS, MAX_SETTINGS_BYTES, settings_worst_case};
pub use files::is_package_path;

/// The largest manifest accepted (8A Decision 1).
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;

/// A package's files, by package path (`/`-separated, relative to the root).
pub trait PackageFiles {
    fn exists(&self, path: &str) -> bool;
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

/// The largest format template file accepted (6E Task 2b); a template is a few hundred bytes.
pub const MAX_FORMAT_TEMPLATE_BYTES: usize = 64 * 1024;

/// Checks of contributed content that need crates above this one; `fin-node` implements them
/// over `fin-fonts` (`FontCatalog::from_json` + `validate`), `fin-core` (`CaptionStyle`) and
/// `fin-media` (`export::template::parse`). An `Err` is a human-readable reason.
pub trait ContentChecks {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String>;
    fn caption_style(&self, bytes: &[u8]) -> Result<(), String>;
    /// A format template file (6E Task 2b); structural (a JSON object) unless the caller links
    /// the template parser.
    fn format_template(&self, bytes: &[u8]) -> Result<(), String> {
        json_object(bytes)
    }
    /// A pack LUT's `.cube` file (plan 8H Task 2): `fin-node` and `fin-plugin` run `fin-media`'s
    /// `parse_cube` (`colour::lut_cube::check_cube_file`); this default, for a caller that links
    /// neither, is structural only: UTF-8 text with a `LUT_3D_SIZE` line.
    fn lut_cube(&self, bytes: &[u8]) -> Result<(), String> {
        cube_structural(bytes)
    }
    /// Font family names available in the host's installed font catalogs (built-in plus
    /// installed packs), for checking theme font tokens (fc §5.6; plan 8K Task 4).
    fn font_families(&self) -> Vec<String> {
        crate::manifest::ui::tokens::BUILTIN_FONT_FAMILIES
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    }
}

/// A `.cube` file's structural check: UTF-8 with a `LUT_3D_SIZE` line.
pub fn cube_structural(bytes: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    if text
        .lines()
        .any(|l| l.trim_start().starts_with("LUT_3D_SIZE"))
    {
        Ok(())
    } else {
        Err("no LUT_3D_SIZE line: not a 3D .cube LUT".into())
    }
}

/// Structural checks only (the file is a JSON object): for callers that link neither
/// `fin-fonts` nor `fin-core`'s styles.
pub struct StructuralChecks;

fn json_object(bytes: &[u8]) -> Result<(), String> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(_)) => Ok(()),
        Ok(_) => Err("not a JSON object".into()),
        Err(e) => Err(format!("not JSON: {e}")),
    }
}

impl ContentChecks for StructuralChecks {
    fn font_catalog(&self, bytes: &[u8]) -> Result<(), String> {
        json_object(bytes)
    }

    fn caption_style(&self, bytes: &[u8]) -> Result<(), String> {
        json_object(bytes)
    }
}

/// Where a package comes from, which decides reserved publishers and unknown licences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceClass {
    Bundled,
    Registry,
    /// `finisherd --plugin-dir` (developer mode, spec §5.5).
    Dev,
    /// A person's own content packs in server data (fc §2.3, §4.2).
    Local,
}

pub struct ValidateCtx<'a> {
    /// The running host's API version.
    pub host_api: Version,
    /// The feature ids the running host has ([`crate::features::host_features`]; an older host
    /// is modelled by [`crate::features::legacy_features`]): which kinds it consumes, and what a
    /// manifest's `requires` is checked against (arch D39).
    pub features: BTreeSet<FeatureId>,
    /// The running platform, when compatibility should be checked.
    pub platform: Option<Platform>,
    pub source: SourceClass,
    /// The running Node version, when a `node` runtime's range should be checked.
    pub node: Option<Version>,
    pub content_checks: &'a dyn ContentChecks,
}

/// One violation, shaped as an error `{code, message, details}`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Invalid {
    pub code: String,
    pub message: String,
    pub details: Map<String, Value>,
}

impl Invalid {
    fn new(code: &str, message: impl Into<String>, details: Value) -> Invalid {
        let Value::Object(details) = details else {
            unreachable!("details are an object")
        };
        Invalid {
            code: code.into(),
            message: message.into(),
            details,
        }
    }

    /// `PLUGIN_MANIFEST_INVALID {path, reason}`; `path` is a JSON pointer into the manifest.
    pub(crate) fn manifest(path: &str, reason: &str, message: impl Into<String>) -> Invalid {
        Invalid::new(
            "PLUGIN_MANIFEST_INVALID",
            message,
            json!({ "path": path, "reason": reason }),
        )
    }

    pub(crate) fn with(mut self, key: &str, value: impl Into<Value>) -> Invalid {
        self.details.insert(key.into(), value.into());
        self
    }

    /// `details.reason`, when the code has one.
    pub fn reason(&self) -> Option<&str> {
        self.details.get("reason").and_then(Value::as_str)
    }

    /// `details.path`, when the code has one.
    pub fn path(&self) -> Option<&str> {
        self.details.get("path").and_then(Value::as_str)
    }
}

/// What a validation stage may consult besides the manifest: install has the package's files
/// and the running host; [`check_manifest`] has neither.
#[derive(Clone, Copy)]
pub(crate) struct Host<'a> {
    pub files: &'a dyn PackageFiles,
    pub ctx: &'a ValidateCtx<'a>,
}

/// The contribution kinds whose own checks run: those the host consumes, or every kind for the
/// manifest alone (a kind a host does not consume is refused there as unsupported, so a check
/// of it refuses only what every host refuses).
pub(crate) fn eaten(host: Option<Host>) -> Vec<ContributionKind> {
    host.map_or_else(
        || ContributionKind::ALL.to_vec(),
        |h| consumable(&h.ctx.features),
    )
}

/// Validates `manifest_json` (the bytes of `finisher-plugin.json`) against the package's
/// files and the running host.
pub fn validate(
    manifest_json: &[u8],
    files: &dyn PackageFiles,
    ctx: &ValidateCtx,
) -> Result<Manifest, Vec<Invalid>> {
    run(manifest_json, Some(Host { files, ctx }))
}

/// Install's validation without the package's files, the running host or the source: the
/// stages of [`validate`] that run without them, by the same code (`run`). A check that
/// consults the files, the host's API, features, platform, Node or font catalogs, or where the
/// package comes from, is skipped, and so is the rest of a stage that needs the files (its
/// manifest-only parts too: package-path grammar, locale tags and messages, command argument
/// names), so this refuses a subset of what install does; per-kind checks run for every kind (see
/// [`eaten`]). What this refuses, install refuses on every host and from every source: the
/// registry reads an installed manifest through it (plan 8L Task 12).
pub fn check_manifest(manifest_json: &[u8]) -> Result<Manifest, Vec<Invalid>> {
    run(manifest_json, None)
}

fn run(manifest_json: &[u8], host: Option<Host>) -> Result<Manifest, Vec<Invalid>> {
    if manifest_json.len() > MAX_MANIFEST_BYTES {
        return Err(vec![Invalid::new(
            "MANIFEST_TOO_LARGE",
            format!(
                "the manifest is {} bytes; at most {MAX_MANIFEST_BYTES}",
                manifest_json.len()
            ),
            json!({ "bytes": manifest_json.len(), "max": MAX_MANIFEST_BYTES }),
        )]);
    }
    let text = std::str::from_utf8(manifest_json).map_err(|e| {
        vec![Invalid::manifest(
            "",
            "utf8",
            format!("the manifest is not UTF-8: {e}"),
        )]
    })?;
    if text.starts_with('\u{feff}') {
        return Err(vec![Invalid::manifest(
            "",
            "utf8",
            "the manifest starts with a byte-order mark",
        )]);
    }
    if let Some(path) = duplicates::first_duplicate(text) {
        return Err(vec![Invalid::manifest(
            &path,
            "duplicateKey",
            format!("the manifest has the key at {path} twice"),
        )]);
    }
    // A missing feature beats a schema error (#742): what an older host cannot parse may be a
    // field it lacks, so the manifest's own `hostApi` and `requires` answer first. A manifest
    // that parses is checked as before (`kind`'s `PLUGIN_HOST_API` among the others).
    let manifest: Manifest = serde_json::from_str(text).map_err(|e| {
        host.and_then(|h| host_api::pre_read(text, h.ctx))
            .map(|i| vec![i])
            .or_else(|| ui::labels::pre_read(text))
            .unwrap_or_else(|| {
                let message = e.to_string();
                let path = ui::schema_path(text, &message).unwrap_or_default();
                vec![Invalid::manifest(&path, "schema", message)]
            })
    })?;
    if manifest.manifest_version != 1 {
        return Err(vec![Invalid::manifest(
            "/manifestVersion",
            "manifestVersion",
            format!(
                "manifestVersion {} is not supported (1)",
                manifest.manifest_version
            ),
        )]);
    }
    let mut out = Vec::new();
    let ctx = host.map(|h| h.ctx);
    let files = host.map(|h| h.files);
    kind::check(&manifest, ctx, &mut out);
    host_api::check(&manifest, host, &mut out);
    permissions::check(&manifest, &mut out);
    licence(&manifest, ctx.map(|c| c.source), &mut out);
    if let Some(files) = files {
        files::check(&manifest, files, &mut out);
        messages::check(&manifest, files, &mut out);
    }
    content::check(&manifest, host, &mut out);
    media::check(&manifest, host, &mut out);
    customise::check(&manifest, &eaten(host), &mut out);
    analyzers::check(&manifest, &mut out);
    slots::check(&manifest, &mut out);
    codecs::check(&manifest, ctx, &mut out);
    ui::check(&manifest, host, &mut out);
    if out.is_empty() {
        Ok(manifest)
    } else {
        Err(out)
    }
}

/// Without a source, only what every source refuses: the strict refusals are a bundled
/// plugin's.
fn licence(m: &Manifest, source: Option<SourceClass>, out: &mut Vec<Invalid>) {
    let class = classify(&m.license);
    let strict = source.is_some_and(provenance::strict_licences);
    let refuse = match class {
        LicenceClass::NonCommercial => Some("licenceNonCommercial"),
        LicenceClass::Unknown if strict => Some("licenceUnknown"),
        // A bundled plugin is installed at start with no one to accept copyleft (audit
        // PLUG-9); elsewhere the plan's `copyleft` warning asks for it.
        LicenceClass::Copyleft | LicenceClass::WeakCopyleft if strict => Some("licenceCopyleft"),
        _ => None,
    };
    if let Some(reason) = refuse {
        out.push(
            Invalid::manifest(
                "/license",
                reason,
                format!("licence {:?} is not accepted here ({class:?})", m.license),
            )
            .with("license", m.license.clone())
            .with(
                "class",
                serde_json::to_value(class).expect("a class serialises"),
            ),
        );
    }
    for (i, model) in m.models.iter().enumerate() {
        // The model licence gate (8C Decision 9): bundled weights are on pl §18.2's list or the
        // build fails; elsewhere the plan warns (`models::licence_warnings`).
        if strict && !models::licence_ok(&model.license) {
            let path = format!("/models/{i}/license");
            out.push(Invalid::new(
                "MODEL_LICENCE_REFUSED",
                format!(
                    "model {} is licensed {:?}, which is not on the model licence list",
                    model.id, model.license
                ),
                json!({ "model": model.id, "license": model.license, "path": path }),
            ));
        } else if classify(&model.license) == LicenceClass::NonCommercial {
            out.push(Invalid::manifest(
                &format!("/models/{i}/license"),
                "licenceNonCommercial",
                format!("model {:?} has a non-commercial licence", model.id),
            ));
        }
    }
}
