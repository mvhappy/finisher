//! The manifest's features (arch D39, #300). With `requires`, each entry is a feature id
//! (`PLUGIN_MANIFEST_INVALID {path: /requires/<i>, reason: featureId}`) listed once
//! (`duplicateFeature`), and every derivable feature the manifest uses (each `kind:` it
//! contributes, the 1.0 kinds included, and the `field:` ids it sets) is listed
//! (`featureUndeclared {features}`); `call:`, `wire:` and `model:` ids cannot be derived and are
//! voluntary. Which required ids the host lacks is [`super::compat::missing`]
//! (`PLUGIN_HOST_API {missing}` in `kind`). Without `requires` the manifest is a legacy 1.x one
//! (audit PLUG-4): a range that admits a 1.x host older than the highest minor in
//! [`LEGACY_MINORS`] the manifest uses is
//! `PLUGIN_MANIFEST_INVALID {reason: hostApiTooLow, needs, features, admits}`, so a pack never
//! reaches a registry claiming a host it would fail on; one that uses a derivable feature added
//! after the freeze (not in [`LEGACY_MINORS`]) is `featureUndeclared {features}` at `/requires`
//! (plugins §3.4; no previously valid pack is affected).

use std::collections::BTreeSet;

use semver::{Version, VersionReq};

use super::{Host, Invalid, PackageFiles};
use crate::contribution::ContributionKind;
use crate::features::{
    ANALYZER_ARTIFACT_SCHEMA, ANALYZER_QUALIFIED_KIND, COMMAND_ALIASES, COMMAND_AUDIENCE,
    COMMAND_CATEGORY, COMMAND_ICON, COMMAND_INPUT, COMMAND_OUTPUTS, DERIVED_FIELDS, FILE_PUBLISH,
    Feature, FeatureId, HOOK_ON_TIMEOUT, LEGACY_MINORS, MODEL_LANGUAGES, PREVIEW, TEMPLATE_ENCODER,
    UI_SURFACE_REVEALABLE,
};
use crate::manifest::{AnalyzerInputs, FileDirection, Manifest};

/// Whether a format template file of `m` sets `video.encoder` (6E Task 32). A file that is
/// missing or not JSON is reported by `files` and `content`, not here.
fn template_sets_encoder(m: &Manifest, files: &dyn PackageFiles) -> bool {
    m.contributes
        .format_templates
        .iter()
        .flatten()
        .filter_map(|f| files.read(f))
        .filter_map(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .any(|v| v.pointer("/video/encoder").is_some())
}

/// Whether `m` uses the field `f`.
fn uses_field(m: &Manifest, files: &dyn PackageFiles, f: Feature) -> bool {
    if f == HOOK_ON_TIMEOUT {
        m.contributes
            .hooks
            .iter()
            .flatten()
            .any(|h| h.on_timeout.is_some())
    } else if f == TEMPLATE_ENCODER {
        template_sets_encoder(m, files)
    } else if f == ANALYZER_QUALIFIED_KIND {
        m.contributes.analyzers.iter().any(|a| {
            let read = match &a.inputs {
                AnalyzerInputs::Artifacts { kinds } => kinds.as_slice(),
                AnalyzerInputs::Audio { .. } => &[],
            };
            a.artifact.pack().is_some() || read.iter().any(|k| k.pack().is_some())
        })
    } else if f == ANALYZER_ARTIFACT_SCHEMA {
        m.contributes
            .analyzers
            .iter()
            .any(|a| a.artifact_schema.is_some())
    } else if f == COMMAND_ALIASES {
        m.contributes.commands.iter().any(|c| !c.aliases.is_empty())
    } else if f == MODEL_LANGUAGES {
        m.models.iter().any(|x| x.languages.is_some())
    } else if f == PREVIEW {
        m.preview.is_some()
    } else if f == FILE_PUBLISH {
        m.contributes
            .file_commands
            .iter()
            .flatten()
            .any(|c| c.direction == FileDirection::Publish)
    } else if f == COMMAND_AUDIENCE {
        m.contributes.commands.iter().any(|c| c.audience.is_some())
    } else if f == COMMAND_CATEGORY {
        m.contributes.commands.iter().any(|c| c.category.is_some())
    } else if f == COMMAND_ICON {
        m.contributes.commands.iter().any(|c| c.icon.is_some())
    } else if f == COMMAND_INPUT {
        m.contributes.commands.iter().any(|c| c.input.is_some())
    } else if f == COMMAND_OUTPUTS {
        m.contributes.commands.iter().any(|c| c.outputs.is_some())
    } else if f == UI_SURFACE_REVEALABLE {
        m.contributes.ui.as_ref().is_some_and(|ui| {
            ui.surfaces
                .as_ref()
                .and_then(|s| s.panes.as_ref())
                .is_some_and(|panes| panes.iter().any(|p| p.revealable.is_some()))
                || ui
                    .panels
                    .as_ref()
                    .is_some_and(|panels| panels.iter().any(|p| p.revealable.is_some()))
        })
    } else {
        unreachable!("no use test for feature {f:?}")
    }
}

/// The kinds `m` contributes: the typed ones, and each untyped key that names a kind.
fn kinds(m: &Manifest) -> Vec<ContributionKind> {
    let mut v = m.contributes.kinds();
    v.extend(
        m.contributes
            .unsupported()
            .iter()
            .filter_map(|k| ContributionKind::from_key(k)),
    );
    v
}

/// The features of [`LEGACY_MINORS`] `m` uses, with their minors.
fn used_legacy(m: &Manifest, files: &dyn PackageFiles) -> Vec<(u64, Feature)> {
    let kinds = m.contributes.kinds();
    LEGACY_MINORS
        .iter()
        .copied()
        .filter(|(_, f)| match f {
            Feature::Kind(k) => kinds.contains(k),
            other => uses_field(m, files, *other),
        })
        .collect()
}

/// The derivable features `m` uses: every kind it contributes and every field it sets.
fn used(m: &Manifest, files: &dyn PackageFiles) -> BTreeSet<FeatureId> {
    kinds(m)
        .into_iter()
        .map(|k| Feature::Kind(k).id())
        .chain(
            DERIVED_FIELDS
                .iter()
                .copied()
                .filter(|f| uses_field(m, files, *f))
                .map(Feature::id),
        )
        .collect()
}

/// The lowest `1.x` host below `1.<below>` that `req` admits, if any. Patches probed: 0, the
/// largest, and each one a comparator of that minor names (and its neighbours), so exact,
/// tilde and bounded ranges are all caught.
pub(crate) fn lowest_admitted_below(req: &VersionReq, below: u64) -> Option<Version> {
    (0..below).find_map(|minor| {
        let mut patches = vec![0, u64::MAX];
        for c in &req.comparators {
            if c.major == 1 && c.minor == Some(minor) {
                let p = c.patch.unwrap_or(0);
                patches.extend([p.saturating_sub(1), p, p.saturating_add(1)]);
            }
        }
        patches.sort_unstable();
        patches
            .into_iter()
            .map(|p| Version::new(1, minor, p))
            .find(|v| req.matches(v))
    })
}

/// Without a host ([`super::check_manifest`]) only `requires`' own grammar: what the manifest
/// uses is derived from its files too, and the legacy rule from the host's features.
pub(super) fn check(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
    match (&m.requires, host) {
        (None, Some(h)) => legacy(m, h.files, &h.ctx.features, out),
        (None, None) => {}
        (Some(list), host) => requires(m, list, host.map(|h| h.files), out),
    }
}

fn requires(
    m: &Manifest,
    list: &[FeatureId],
    files: Option<&dyn PackageFiles>,
    out: &mut Vec<Invalid>,
) {
    let mut seen = BTreeSet::new();
    for (i, f) in list.iter().enumerate() {
        let path = format!("/requires/{i}");
        if let Err(e) = FeatureId::parse(f.as_str()) {
            out.push(Invalid::manifest(&path, "featureId", e).with("feature", f.as_str()));
        } else if !seen.insert(f) {
            out.push(
                Invalid::manifest(&path, "duplicateFeature", format!("{f} is listed twice"))
                    .with("feature", f.as_str()),
            );
        }
    }
    let Some(files) = files else {
        return;
    };
    let undeclared: Vec<String> = used(m, files)
        .into_iter()
        .filter(|f| !list.contains(f))
        .map(|f| f.to_string())
        .collect();
    if !undeclared.is_empty() {
        out.push(
            Invalid::manifest(
                "/requires",
                "featureUndeclared",
                format!(
                    "the manifest uses {} but does not require it; add it to requires",
                    undeclared.join(", ")
                ),
            )
            .with("features", undeclared),
        );
    }
}

fn legacy(
    m: &Manifest,
    files: &dyn PackageFiles,
    host: &BTreeSet<FeatureId>,
    out: &mut Vec<Invalid>,
) {
    // The derivable features the host validated for has that no 1.x minor had (`ctx.features`:
    // with `fin-plugin validate --features`, the ones it adds too): listed in `requires` or not
    // used.
    let frozen: BTreeSet<FeatureId> = LEGACY_MINORS.iter().map(|(_, f)| f.id()).collect();
    let post_freeze: Vec<String> = used(m, files)
        .into_iter()
        .filter(|f| host.contains(f) && !frozen.contains(f))
        .map(|f| f.to_string())
        .collect();
    if !post_freeze.is_empty() {
        out.push(
            Invalid::manifest(
                "/requires",
                "featureUndeclared",
                format!(
                    "the manifest uses {}, added after host API 1.6, and has no requires; list \
                     every feature it uses in requires",
                    post_freeze.join(", ")
                ),
            )
            .with("features", post_freeze),
        );
    }
    let used = used_legacy(m, files);
    let Some(needs) = used.iter().map(|(minor, _)| *minor).max() else {
        return;
    };
    let Some(admits) = lowest_admitted_below(&m.host_api, needs) else {
        return;
    };
    // What the lowest admitted host lacks.
    let features: Vec<&str> = used
        .iter()
        .filter(|(minor, _)| *minor > admits.minor)
        .map(|(_, f)| f.legacy_name())
        .collect();
    let needs = Version::new(1, needs, 0);
    out.push(
        Invalid::manifest(
            "/hostApi",
            "hostApiTooLow",
            format!(
                "hostApi {} admits host {admits}, which lacks {}; declare ^{}.{} or later, or \
                 list the features in requires",
                m.host_api,
                features.join(", "),
                needs.major,
                needs.minor
            ),
        )
        .with("needs", needs.to_string())
        .with("admits", admits.to_string())
        .with("features", features),
    );
}

/// The refusal-only pre-read (#742, plugins §5.3): when the strict parse of `text` fails, only
/// its `hostApi` and `requires` are read, leniently, so that on an older host a manifest with a
/// field added after it was built reads as the feature this host lacks (`PLUGIN_HOST_API`, the
/// details of [`super::compat::incompatible`]) rather than as a schema error. A `hostApi` that is
/// not a range, or a `requires` that is not a list, says nothing (its non-string entries are
/// skipped); `None` leaves the schema error as it was.
pub(super) fn pre_read(text: &str, ctx: &super::ValidateCtx) -> Option<Invalid> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let range = VersionReq::parse(v.get("hostApi")?.as_str()?).ok()?;
    let requires: Option<Vec<FeatureId>> = v.get("requires").and_then(|r| {
        let list = r.as_array()?;
        Some(
            list.iter()
                .filter_map(|f| f.as_str().and_then(|s| FeatureId::parse(s).ok()))
                .collect(),
        )
    });
    let i = super::compat::incompatible(&range, requires.as_deref(), &ctx.host_api, &ctx.features)?;
    let details = serde_json::to_value(&i).expect("details serialise");
    Some(Invalid::new("PLUGIN_HOST_API", i.message(), details))
}
