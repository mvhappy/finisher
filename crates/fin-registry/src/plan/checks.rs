//! The plan's checks beyond manifest validation: the signed custom metadata, catalog ids, the
//! action against the installed version, licence warnings and look-alike ids.

use std::collections::BTreeMap;
use std::path::Path;

use fin_plugin_api::{
    Invalid, LicenceClass, MANIFEST_FILE, Manifest, PackageFiles, Permission, PluginId,
    classify_worst, codec_needs_copyleft_rules,
};
use semver::{Version, VersionReq};
use serde_json::{Value, json};
use sha2::Digest;

use super::types::{
    InstalledPlugin, PlanAction, PlanBackendLicence, PlanLicence, PlanWarning, WorkflowDiff,
};
use super::{PlanHost, PlanRequest};
use crate::error::RegistryError;
use crate::target::{TargetCustom, node_range, permissions_digest, signed_requires};

/// Validation's violations as one error: the first one's code and details, with every one
/// under `details.errors` when there are several.
pub(super) fn invalid(all: Vec<Invalid>) -> RegistryError {
    let first = all.first().cloned().unwrap_or_else(|| Invalid {
        code: "PLUGIN_MANIFEST_INVALID".into(),
        message: "the manifest is invalid".into(),
        details: Default::default(),
    });
    let mut e = RegistryError::new(&first.code, first.message, Value::Object(first.details));
    if all.len() > 1 {
        e.details.insert(
            "errors".into(),
            serde_json::to_value(&all).unwrap_or(Value::Null),
        );
    }
    e
}

/// `PLUGIN_MANIFEST_INVALID {path, reason}`.
pub(super) fn mismatch(path: &str, reason: &str, message: impl Into<String>) -> RegistryError {
    RegistryError::new(
        "PLUGIN_MANIFEST_INVALID",
        message,
        json!({ "path": path, "reason": reason }),
    )
}

/// The manifest must be what the registry signed for (spec §5.3 step 1).
pub(super) fn custom_matches(
    c: &TargetCustom,
    m: &Manifest,
    manifest_bytes: &[u8],
    bytes: u64,
) -> Result<(), RegistryError> {
    let host_api_same = VersionReq::parse(&c.host_api).is_ok_and(|r| r == m.host_api);
    let mut want_platforms: Vec<&str> = c.platforms.iter().map(|p| p.as_str()).collect();
    let mut have_platforms: Vec<&str> = m.platforms.iter().map(|p| p.as_str()).collect();
    want_platforms.sort();
    have_platforms.sort();
    let sha = crate::package::hex(&sha2::Sha256::digest(manifest_bytes));
    // Strict (#535): a node manifest must have its range signed, and only a node manifest may.
    let node_same = match (c.node.as_deref(), node_range(m)) {
        (None, None) => true,
        (Some(signed), Some(r)) => VersionReq::parse(signed).is_ok_and(|s| &s == r),
        _ => false,
    };
    let fields = [
        ("id", c.id == m.id.to_string()),
        (
            "version",
            Version::parse(&c.version).is_ok_and(|v| v == m.version),
        ),
        ("kind", c.kind == fin_plugin_api::Lenient::Known(m.kind)),
        ("hostApi", host_api_same),
        ("platforms", want_platforms == have_platforms),
        ("license", c.license == m.license),
        (
            "permissionsDigest",
            c.permissions_digest == permissions_digest(&m.permissions),
        ),
        ("manifestSha256", c.manifest_sha256 == sha),
        ("bytesUnpacked", c.bytes_unpacked == bytes),
        // `None` and `Some([])` differ: a registry cannot sign "legacy" for a package with
        // `requires`, nor a smaller set (#428).
        ("requires", c.requires == signed_requires(m)),
        ("node", node_same),
    ];
    match fields.iter().find(|(_, ok)| !ok) {
        None => Ok(()),
        Some((field, _)) => {
            let mut e = mismatch(
                "",
                "metadataMismatch",
                format!("the package's {field} is not what the registry signed"),
            );
            e.details.insert("field".into(), json!(field));
            Err(e)
        }
    }
}

/// A contributed font catalog must merge into the server's (8A Decision 22): no entry id the
/// built-in catalog or another pack holds, and no file or face listed twice between them.
pub(super) fn catalog_merge(
    m: &Manifest,
    files: &dyn PackageFiles,
    id: &PluginId,
    host: &dyn PlanHost,
) -> Result<(), RegistryError> {
    if m.contributes.font_catalogs.is_empty() {
        return Ok(());
    }
    let catalogs: Vec<Vec<u8>> = m
        .contributes
        .font_catalogs
        .iter()
        .map(|c| files.read(&c.file).unwrap_or_default())
        .collect();
    let Some(clash) = host.catalog_clash(&catalogs, id) else {
        return Ok(());
    };
    let path = format!("/contributes/fontCatalogs/{}/file", clash.index);
    let mut e = match &clash.entry {
        Some(entry) if clash.rule == "catalogIdTaken" => mismatch(
            &path,
            "catalogIdTaken",
            format!("font catalog entry {entry:?} is taken"),
        ),
        _ => mismatch(&path, "catalogMerge", clash.message.clone()),
    };
    e.details.insert("rule".into(), json!(clash.rule));
    if let Some(entry) = clash.entry {
        e.details.insert("entry".into(), json!(entry));
    }
    Err(e)
}

/// The action against the installed version, and the grants the diff is taken against.
pub(super) fn action(
    m: &Manifest,
    req: &PlanRequest,
) -> Result<(PlanAction, Option<String>, Vec<Permission>), RegistryError> {
    if let Some(want) = req.version.as_ref().filter(|v| **v != m.version) {
        let mut e = mismatch(
            "/version",
            "versionMismatch",
            format!("the package is {} {}, not {want}", m.id, m.version),
        );
        e.details.insert("version".into(), json!(want.to_string()));
        return Err(e);
    }
    let Some(installed) = &req.installed else {
        return Ok((PlanAction::Install, None, Vec::new()));
    };
    let have = Version::parse(&installed.version).map_err(|e| {
        RegistryError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!(
                "the installed version {:?} is not semver: {e}",
                installed.version
            ),
            json!({ "path": "/installed/version", "reason": "version" }),
        )
    })?;
    let from = Some(installed.version.clone());
    let old = installed.permissions.clone();
    let details = json!({ "installed": installed.version, "version": m.version.to_string() });
    if m.version == have {
        return Err(RegistryError::new(
            "PLUGIN_ALREADY_INSTALLED",
            format!("{} {} is installed", m.id, m.version),
            details,
        ));
    }
    if !req.update {
        return Err(RegistryError::new(
            "PLUGIN_ALREADY_INSTALLED",
            format!("{} {have} is installed; plan an update", m.id),
            details,
        )
        .with_fix("plan with update: true"));
    }
    if m.version > have {
        return Ok((PlanAction::Update, from, old));
    }
    // Only a person naming this exact version downgrades (spec §5.3 step 4); `version` equals
    // the manifest's here when set.
    if !req.allow_downgrade || req.version.is_none() {
        return Err(RegistryError::new(
            "PLUGIN_DOWNGRADE_REFUSED",
            format!("{} {} is older than the installed {have}", m.id, m.version),
            details,
        )
        .with_fix("name the exact version and allow a downgrade"));
    }
    Ok((PlanAction::Downgrade, from, old))
}

/// The command warnings of an update or downgrade (#550), against `installed`, the installed
/// version's running spellings (its current names and live aliases, from the host's record):
/// `commandsRemoved {names}` for those the planned manifest `m` neither names nor lists as an
/// alias, and `commandsRetired {names}` for those it lists as a retired alias (they stop running;
/// a rule on them still holds). Each sorted, absent when empty. A rename that keeps the old name
/// as a live alias warns nothing.
pub(super) fn command_warnings(m: &Manifest, installed: &[String]) -> Vec<PlanWarning> {
    use fin_plugin_api::CommandAliasState;
    use std::collections::BTreeSet;
    let names: BTreeSet<&str> = m
        .contributes
        .commands
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    let aliases: Vec<(&str, CommandAliasState)> = m
        .contributes
        .commands
        .iter()
        .flat_map(|c| c.aliases.iter().map(|a| (a.name.as_str(), a.state)))
        .collect();
    let state = |n: &str| aliases.iter().find(|(a, _)| *a == n).map(|(_, s)| *s);
    let mut removed = BTreeSet::new();
    let mut retired = BTreeSet::new();
    for n in installed.iter().map(String::as_str) {
        if names.contains(n) {
            continue;
        }
        match state(n) {
            None => {
                removed.insert(n);
            }
            Some(CommandAliasState::Retired) => {
                retired.insert(n);
            }
            Some(CommandAliasState::Live) => {}
        }
    }
    [("commandsRemoved", removed), ("commandsRetired", retired)]
        .into_iter()
        .filter(|(_, n)| !n.is_empty())
        .map(|(code, n)| PlanWarning::new(code, json!({ "names": n })))
        .collect()
}

/// Workflows added, changed or removed compared with the installed version (fc §3.9, §4.7;
/// plan 8L Task 11): reads the installed manifest from `base/<installed.dir>/finisher-plugin.json`
/// when present, compares each workflow by name using its canonical JSON, and returns `None` when
/// there is no difference. Fails closed (`installed_unknown: true`) when an installed manifest
/// cannot be read or does not parse as a full manifest of the same plugin
/// ([`read_installed_workflows`]), so removing the last workflow can never silently auto-update.
pub(super) fn workflow_diff(
    m: &Manifest,
    installed: Option<&InstalledPlugin>,
    base: &Path,
) -> Option<WorkflowDiff> {
    let new_map: BTreeMap<String, String> = m
        .contributes
        .workflows
        .iter()
        .flatten()
        .map(|w| {
            (
                w.name.clone(),
                super::canonical_json(&serde_json::to_value(w).unwrap_or(Value::Null)),
            )
        })
        .collect();
    let old_map = match installed {
        None => BTreeMap::new(),
        Some(inst) => {
            match read_installed_workflows(&base.join(&inst.dir).join(MANIFEST_FILE), &m.id) {
                Ok(map) => map,
                Err(()) => {
                    return Some(WorkflowDiff {
                        installed_unknown: true,
                        ..WorkflowDiff::default()
                    });
                }
            }
        }
    };

    let mut diff = WorkflowDiff::default();
    for (name, new_json) in &new_map {
        match old_map.get(name) {
            None => diff.added.push(name.clone()),
            Some(old_json) if old_json != new_json => diff.changed.push(name.clone()),
            Some(_) => {}
        }
    }
    for name in old_map.keys() {
        if !new_map.contains_key(name) {
            diff.removed.push(name.clone());
        }
    }
    (!diff.is_empty()).then_some(diff)
}

/// The installed version's workflows by name (canonical JSON). The installed manifest must pass
/// install's checks that run without the package's files ([`fin_plugin_api::check_manifest`]:
/// the byte cap, UTF-8, the full [`Manifest`] type, `manifestVersion` 1, identity, kind,
/// permissions, contributions, workflows, …), the same code install runs, and name the same
/// plugin. Anything else is `Err` (unknown), never an empty set: a manifest install refuses,
/// such as `{}` or a version with build metadata, would otherwise read as "no workflows" and let
/// an update that drops them auto-install. The checks that need the host, the package's files or
/// the source are not re-run: a host upgrade would hold every update.
fn read_installed_workflows(
    manifest_path: &Path,
    id: &PluginId,
) -> Result<BTreeMap<String, String>, ()> {
    let bytes = std::fs::read(manifest_path).map_err(|_| ())?;
    let installed = fin_plugin_api::check_manifest(&bytes).map_err(|_| ())?;
    if installed.id != *id {
        return Err(());
    }
    Ok(installed
        .contributes
        .workflows
        .iter()
        .flatten()
        .map(|w| {
            let canon = super::canonical_json(&serde_json::to_value(w).unwrap_or(Value::Null));
            (w.name.clone(), canon)
        })
        .collect())
}

/// `previewApi {kinds}` (fc §3.14, §9; plan 8K Task 1): the preview kinds `m` contributes,
/// which the host may change in a minor, in `ContributionKind::ALL`'s order (as validation's
/// `kinds`); absent when there is none.
pub(super) fn preview_warning(m: &Manifest) -> Option<PlanWarning> {
    let kinds: std::collections::BTreeSet<fin_plugin_api::ContributionKind> = m
        .contributes
        .kinds()
        .into_iter()
        .filter(|k| k.stability() == fin_plugin_api::Stability::Preview)
        .collect();
    let kinds: Vec<&str> = kinds.into_iter().map(|k| k.key()).collect();
    (!kinds.is_empty()).then(|| PlanWarning::new("previewApi", json!({ "kinds": kinds })))
}

/// `lowContrast {theme, roles, pairs}` (fc §5.6, §9; plan 8K Task 4): one warning per theme whose
/// resolved tokens fall below WCAG AA on any text or UI role pair.
pub(super) fn contrast_warnings(m: &Manifest) -> Vec<PlanWarning> {
    fin_plugin_api::validate::ui::contrast::theme_warnings(m)
        .into_iter()
        .map(|w| {
            PlanWarning::new(
                &w.code,
                json!({
                    "theme": w.theme,
                    "roles": w.roles,
                    "pairs": w.pairs,
                }),
            )
        })
        .collect()
}

/// The plan's licence (plan 8H Task 27): the manifest's `class`, raised to `copyleft` when a
/// codec backend's licence is held to the copyleft rules, with every backend's licence.
pub(super) fn plan_licence(m: &Manifest, class: LicenceClass) -> PlanLicence {
    let backends: Vec<PlanBackendLicence> = m
        .contributes
        .codec_backends
        .iter()
        .flatten()
        .map(|b| PlanBackendLicence {
            id: b.id.clone(),
            spdx: b.licence.clone(),
            class: classify_worst(&b.licence),
        })
        .collect();
    let copyleft = backends.iter().any(|b| codec_needs_copyleft_rules(&b.spdx));
    let class = match class {
        LicenceClass::NonCommercial => class,
        _ if copyleft => LicenceClass::Copyleft,
        _ => class,
    };
    PlanLicence {
        spdx: m.license.clone(),
        class,
        backends,
    }
}

/// A codec backend held to the copyleft rules comes only from a registry the owner added
/// (pl §10.1, plan 8H Task 27): `registry_id` must be exactly an added registry's
/// ([`crate::registry::Registry::added_root`] under `base`, the server's plugins folder) and
/// that registry's pinned root must be `verified_root`, the one whose metadata verified the
/// package (a registry replaced under the id since is not it), else [`codec_source_refused`] at
/// the first such backend. Validation already refused every other source. Returns the verifying
/// root when such a backend is there, for the plan to record and the commit to check again.
pub(super) fn codec_registry(
    m: &Manifest,
    registry_id: &str,
    verified_root: &str,
    base: &std::path::Path,
) -> Result<Option<String>, RegistryError> {
    let backends: Vec<(&str, &str)> = m
        .contributes
        .codec_backends
        .iter()
        .flatten()
        .map(|b| (b.id.as_str(), b.licence.as_str()))
        .collect();
    let Some((i, (id, spdx))) = first_copyleft(&backends) else {
        return Ok(None);
    };
    match crate::registry::Registry::added_root(base, registry_id) {
        Some(now) if !verified_root.is_empty() && now.eq_ignore_ascii_case(verified_root) => {
            Ok(Some(verified_root.to_ascii_lowercase()))
        }
        _ => Err(codec_source_refused(i, id, spdx, registry_id)),
    }
}

/// The first of `backends` (`(id, licence)`, in manifest order) held to the copyleft rules,
/// with its index.
pub(crate) fn first_copyleft<'a>(
    backends: &[(&'a str, &'a str)],
) -> Option<(usize, (&'a str, &'a str))> {
    backends
        .iter()
        .copied()
        .enumerate()
        .find(|(_, (_, spdx))| codec_needs_copyleft_rules(spdx))
}

/// `PLUGIN_MANIFEST_INVALID {path, reason: copyleftCodecSource, license, class, source}`: the
/// copyleft codec backend `id` (index `i`, licence `spdx`) is not from a registry the owner added
/// as `registry_id`, or (at commit) no longer from the one the plan was made against.
pub(crate) fn codec_source_refused(
    i: usize,
    id: &str,
    spdx: &str,
    registry_id: &str,
) -> RegistryError {
    let class = serde_json::to_value(classify_worst(spdx)).unwrap_or(Value::Null);
    let mut e = mismatch(
        &format!("/contributes/codecBackends/{i}/licence"),
        "copyleftCodecSource",
        format!(
            "codec backend {id} is licensed {spdx:?}: it comes only from a registry the owner \
             added, and {registry_id:?} is not the one it was planned from"
        ),
    );
    e.details.insert("license".into(), json!(spdx));
    e.details.insert("class".into(), class);
    e.details
        .insert("source".into(), json!({ "registryId": registry_id }));
    e.with_fix("install it from a registry you added (`fin registry add`)")
}

pub(super) fn licence_warning(l: &PlanLicence) -> Option<PlanWarning> {
    let code = match l.class {
        LicenceClass::Copyleft | LicenceClass::WeakCopyleft => "copyleft",
        LicenceClass::Unknown => "licenceUnknown",
        _ => return None,
    };
    let class = serde_json::to_value(l.class).unwrap_or(Value::Null);
    let mut details = json!({ "spdx": l.spdx, "class": class });
    // The codec backends that made the plan copyleft (plan 8H Task 27), named with their own
    // licences, so the warning never reads as the manifest's licence alone.
    let backends: Vec<&PlanBackendLicence> = l
        .backends
        .iter()
        .filter(|b| codec_needs_copyleft_rules(&b.spdx))
        .collect();
    if !backends.is_empty() {
        details["backends"] = serde_json::to_value(backends).unwrap_or(Value::Null);
    }
    Some(PlanWarning::new(code, details))
}

/// The first of `known` that `id` could be mistaken for: the same after folding look-alike
/// characters (`0`/`o`, `1`/`l`/`i`, `5`/`s`, `rn`/`m`, `vv`/`w`, hyphens dropped), or one edit
/// away. `id` itself is never a look-alike of itself.
pub fn lookalike<'a>(id: &str, known: &'a [String]) -> Option<&'a str> {
    let skel = skeleton(id);
    known
        .iter()
        .filter(|k| k.as_str() != id)
        .find(|k| skeleton(k) == skel || edits_at_most_one(id, k))
        .map(String::as_str)
}

fn skeleton(s: &str) -> String {
    let folded: String = s
        .to_ascii_lowercase()
        .chars()
        .filter(|c| *c != '-')
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' => 'l',
            '5' => 's',
            _ => c,
        })
        .collect();
    folded.replace("rn", "m").replace("vv", "w")
}

fn edits_at_most_one(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if long.len() - short.len() > 1 {
        return false;
    }
    let mut i = 0;
    while i < short.len() && short[i] == long[i] {
        i += 1;
    }
    if i == short.len() {
        return true;
    }
    if short.len() == long.len() {
        short[i + 1..] == long[i + 1..]
    } else {
        short[i..] == long[i + 1..]
    }
}
