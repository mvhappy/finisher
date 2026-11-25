//! What a registry offers, read from signed custom metadata only (spec §6.1): no package is
//! downloaded to search or describe it. A package target is listed only when its custom
//! metadata parses and agrees with where it is signed: the id's publisher is the role that
//! signs it, and the target name is `<publisher>/<name>/<version>.finpkg`. A listing this host
//! would refuse is marked, not hidden (#428): `incompatible` is the `PLUGIN_HOST_API` details
//! the plan would give, from the one check the validator makes ([`fin_plugin_api::incompatible`]),
//! `platformExcluded` its `PLUGIN_PLATFORM` details ([`fin_plugin_api::platform_excluded`],
//! #481), and `nodeExcluded` its `PLUGIN_NODE_VERSION` details, from the signed `node` range
//! ([`fin_plugin_api::node_excluded`], #535). A version whose signed `custom` this host cannot
//! use (a key `critical` lists that it does not know, or a `kind` or platform it does not know) is marked
//! `needsNewerHost`, never hidden (#652).

use std::collections::{BTreeMap, BTreeSet};

use fin_plugin_api::{
    FeatureId, Incompatible, Lenient, NodeExcluded, Platform, PlatformExcluded, PluginId,
    PluginKind,
};
use schemars::JsonSchema;
use semver::{Version, VersionReq};
use serde::Serialize;

use crate::advisory::SignedAdvisory;
use crate::tuf::TrustedRepo;
use crate::tuf::custom::package_target;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Matches the id, case-insensitively, as a substring.
    pub text: Option<String>,
    pub kind: Option<PluginKind>,
}

/// What the searching host announces: its feature ids, its host API version, its platform
/// (`fin-node` passes `host_features()`, `host_api()` and the platform plan validation uses;
/// `None` when plugins cannot target it) and the Node it runs plugins on (the one plan
/// validation uses; `None` when unknown, which marks nothing); `fin-registry` itself stays
/// host-agnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCaps {
    pub features: BTreeSet<FeatureId>,
    pub host_api: Version,
    pub platform: Option<Platform>,
    pub node: Option<Version>,
}

/// Why this host cannot use a version: the signed `custom` keys it does not understand
/// (`PLUGIN_HOST_TOO_OLD`'s `keys`, #652), sorted; `kind` for a kind it does not know,
/// `platforms` for a platform it does not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NeedsNewerHost {
    pub keys: Vec<String>,
}

/// One published version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub version: String,
    pub yanked: bool,
    pub kind: Lenient<PluginKind>,
    pub host_api: String,
    pub platforms: Vec<Lenient<Platform>>,
    pub license: String,
    pub permissions_digest: String,
    pub manifest_sha256: String,
    pub bytes_unpacked: u64,
    /// The signed `requires` (sorted), absent for a legacy package (#428).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<Vec<FeatureId>>,
    /// The signed Node range of a node plugin, absent for any other runtime (#535).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// The target name, its signed length and SHA-256.
    pub target: String,
    pub length: u64,
    pub sha256: String,
    /// Set when this host cannot use the version (#652); install refuses it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_newer_host: Option<NeedsNewerHost>,
}

/// A plugin in search results: its newest version that is not yanked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub registry_id: String,
    pub id: String,
    pub latest: String,
    /// Versions offered to new installs (not yanked), oldest first.
    pub versions: Vec<String>,
    pub kind: Lenient<PluginKind>,
    pub license: String,
    /// Why this host would refuse `latest` (`PLUGIN_HOST_API`'s details); absent when it
    /// would not. Nothing is hidden for it (#428).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incompatible: Option<Incompatible>,
    /// Why this host's platform would refuse `latest` (`PLUGIN_PLATFORM`'s details, #481);
    /// absent when it would not. A listing may carry both marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform_excluded: Option<PlatformExcluded>,
    /// Why this host's Node would refuse `latest` (`PLUGIN_NODE_VERSION`'s details, #535); absent
    /// when it would not, or when this host's Node is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_excluded: Option<NodeExcluded>,
    /// Why this host cannot use `latest` at all (#652): install refuses it
    /// `PLUGIN_HOST_TOO_OLD` with these keys. Nothing is hidden for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_newer_host: Option<NeedsNewerHost>,
}

/// Everything a registry signs about one plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub registry_id: String,
    pub id: String,
    /// Every version, yanked ones included, oldest first.
    pub versions: Vec<VersionInfo>,
    /// In-scope advisories that apply to at least one listed version.
    pub advisories: Vec<SignedAdvisory>,
}

/// Every consistent package target by plugin id, versions oldest first.
pub(crate) fn packages(repo: &TrustedRepo) -> BTreeMap<String, Vec<(Version, VersionInfo)>> {
    packages_by(repo, |t| t.package())
}

/// Every package target whose custom metadata only parses, by plugin id: what picks the version
/// an install fetches; the fetch then refuses a malformed one (review of #428).
pub(crate) fn resolvable(repo: &TrustedRepo) -> BTreeMap<String, Vec<(Version, VersionInfo)>> {
    packages_by(repo, |t| t.package_parsed())
}

fn packages_by(
    repo: &TrustedRepo,
    custom: impl Fn(&crate::tuf::trusted::TargetInfo) -> Option<crate::target::TargetCustom>,
) -> BTreeMap<String, Vec<(Version, VersionInfo)>> {
    let mut out: BTreeMap<String, Vec<(Version, VersionInfo)>> = BTreeMap::new();
    for t in repo.targets() {
        let Some(p) = custom(&t) else { continue };
        let keys = p.needs_newer_host(&t.custom);
        let (Ok(id), Ok(version)) = (PluginId::parse(&p.id), Version::parse(&p.version)) else {
            continue;
        };
        if t.role != id.publisher()
            || t.name != package_target(id.publisher(), id.name(), &p.version)
            || !version.build.is_empty()
        {
            continue;
        }
        let info = VersionInfo {
            version: p.version.clone(),
            yanked: p.yanked,
            kind: p.kind,
            host_api: p.host_api,
            platforms: p.platforms,
            license: p.license,
            permissions_digest: p.permissions_digest,
            manifest_sha256: p.manifest_sha256,
            bytes_unpacked: p.bytes_unpacked,
            requires: p.requires,
            node: p.node,
            target: t.name.clone(),
            length: t.length,
            sha256: t.sha256.clone(),
            needs_newer_host: (!keys.is_empty()).then_some(NeedsNewerHost { keys }),
        };
        out.entry(p.id).or_default().push((version, info));
    }
    for v in out.values_mut() {
        v.sort_by(|a, b| a.0.cmp(&b.0));
    }
    out
}

pub(crate) fn search(
    registry_id: &str,
    repo: &TrustedRepo,
    q: &SearchQuery,
    host: &HostCaps,
) -> Vec<Listing> {
    let text = q.text.as_ref().map(|t| t.to_lowercase());
    packages(repo)
        .into_iter()
        .filter(|(id, _)| text.as_ref().is_none_or(|t| id.to_lowercase().contains(t)))
        .filter_map(|(id, versions)| {
            let offered: Vec<&VersionInfo> = versions
                .iter()
                .map(|(_, i)| i)
                .filter(|i| !i.yanked)
                .collect();
            let latest = *offered.last()?;
            if q.kind.is_some_and(|k| latest.kind != Lenient::Known(k)) {
                return None;
            }
            // `packages` lists only targets whose range parses.
            let range = VersionReq::parse(&latest.host_api).ok()?;
            let incompatible = fin_plugin_api::incompatible(
                &range,
                latest.requires.as_deref(),
                &host.host_api,
                &host.features,
            );
            let platform_excluded = latest.kind.known().and_then(|k| {
                fin_plugin_api::platform_excluded_signed(*k, &latest.platforms, host.platform)
            });
            // `packages` lists only targets whose `node`, when present, parses.
            let node = latest
                .node
                .as_deref()
                .and_then(|n| VersionReq::parse(n).ok());
            let node_excluded = fin_plugin_api::node_excluded(node.as_ref(), host.node.as_ref());
            Some(Listing {
                registry_id: registry_id.to_string(),
                id,
                latest: latest.version.clone(),
                versions: offered.iter().map(|i| i.version.clone()).collect(),
                kind: latest.kind.clone(),
                license: latest.license.clone(),
                incompatible,
                platform_excluded,
                node_excluded,
                needs_newer_host: latest.needs_newer_host.clone(),
            })
        })
        .collect()
}

pub(crate) fn info(
    registry_id: &str,
    repo: &TrustedRepo,
    advisories: &[SignedAdvisory],
    id: &PluginId,
) -> Option<PluginInfo> {
    let id = id.to_string();
    let versions = packages(repo).remove(&id)?;
    let applying = advisories
        .iter()
        .filter(|a| versions.iter().any(|(v, _)| a.applies_to(&id, v)))
        .cloned()
        .collect();
    Some(PluginInfo {
        registry_id: registry_id.to_string(),
        id,
        versions: versions.into_iter().map(|(_, i)| i).collect(),
        advisories: applying,
    })
}
