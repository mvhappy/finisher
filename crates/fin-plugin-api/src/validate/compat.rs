//! Whether this host can run a package by its host API (arch D39, #300), by its platforms
//! (#481) and by a node plugin's Node range (#535): the one check behind the validator's
//! `PLUGIN_HOST_API {wanted, host, missing?}`, `PLUGIN_PLATFORM {platforms, platform}` and
//! `PLUGIN_NODE_VERSION {wanted, node}`, and registry search's `Listing.incompatible` (#428),
//! `Listing.platformExcluded` and `Listing.nodeExcluded`, so the two never disagree.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::features::FeatureId;
use crate::lenient::Lenient;
use crate::manifest::{Platform, PluginKind};

/// Why this host would refuse a package: exactly `PLUGIN_HOST_API`'s details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Incompatible {
    /// The package's `hostApi` range: the host API it wants.
    pub wanted: String,
    /// This host's API version.
    pub host: String,
    /// The required feature ids this host lacks, sorted; omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

impl Incompatible {
    /// `PLUGIN_HOST_API`'s message: each reason, `; `-joined.
    pub fn message(&self) -> String {
        let mut why = Vec::new();
        if !self.in_range() {
            why.push(format!(
                "the plugin needs host API {}; this host is {}",
                self.wanted, self.host
            ));
        }
        if !self.missing.is_empty() {
            why.push(format!(
                "the plugin requires {}, which this host lacks",
                self.missing.join(", ")
            ));
        }
        why.join("; ")
    }

    /// Whether `wanted` admits `host` (the refusal is then only `missing`).
    pub fn in_range(&self) -> bool {
        match (VersionReq::parse(&self.wanted), Version::parse(&self.host)) {
            (Ok(r), Ok(h)) => r.matches(&h),
            _ => false,
        }
    }
}

/// The ids of `requires` that `features` lacks, sorted and once each (an id the host has never
/// heard of reads as missing); none for a legacy package (`None`). Ids outside the grammar are
/// the validator's `featureId`, not missing.
pub fn missing(requires: Option<&[FeatureId]>, features: &BTreeSet<FeatureId>) -> Vec<String> {
    let required: BTreeSet<&FeatureId> = requires.into_iter().flatten().collect();
    required
        .into_iter()
        .filter(|f| f.is_valid() && !features.contains(*f))
        .map(ToString::to_string)
        .collect()
}

/// Why a host at `host_api` announcing `features` would refuse a package declaring `range` and
/// `requires`, or `None` when it would not. The full semver match stays (arch D39 as decided):
/// `^1.7` leaves a 1.6 host out.
pub fn incompatible(
    range: &VersionReq,
    requires: Option<&[FeatureId]>,
    host_api: &Version,
    features: &BTreeSet<FeatureId>,
) -> Option<Incompatible> {
    let missing = missing(requires, features);
    let in_range = range.matches(host_api);
    (!in_range || !missing.is_empty()).then(|| Incompatible {
        wanted: range.to_string(),
        host: host_api.to_string(),
        missing,
    })
}

/// Why this host's platform would refuse a package: exactly `PLUGIN_PLATFORM`'s plan-time details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlatformExcluded {
    /// The package's platforms, sorted by spelling, once each; a registry's may hold one this
    /// host does not know (#652).
    pub platforms: Vec<Lenient<Platform>>,
    /// This host's platform.
    pub platform: Platform,
}

impl PlatformExcluded {
    /// `PLUGIN_PLATFORM`'s message.
    pub fn message(&self) -> String {
        let platforms: Vec<&str> = self.platforms.iter().map(|p| p.as_str()).collect();
        format!(
            "the plugin runs on {}, not {}",
            platforms.join(", "),
            self.platform.as_str()
        )
    }
}

/// Why a host on `host` would refuse a `kind` package listing `platforms`, or `None` when it
/// would not: only a code package with a non-empty list is checked, and a host whose platform
/// is unknown (`None`) refuses nothing. `platforms` comes back sorted by spelling and once each,
/// so a manifest's order and a signed list's give the same answer.
pub fn platform_excluded(
    kind: PluginKind,
    platforms: &[Platform],
    host: Option<Platform>,
) -> Option<PlatformExcluded> {
    let signed: Vec<Lenient<Platform>> = platforms.iter().copied().map(Lenient::Known).collect();
    platform_excluded_signed(kind, &signed, host)
}

/// [`platform_excluded`] of a registry's signed list, which may name a platform this host does
/// not know: such a value matches no host (#652).
pub fn platform_excluded_signed(
    kind: PluginKind,
    platforms: &[Lenient<Platform>],
    host: Option<Platform>,
) -> Option<PlatformExcluded> {
    let host = host?;
    if kind != PluginKind::Code || platforms.is_empty() || platforms.contains(&Lenient::Known(host))
    {
        return None;
    }
    let mut sorted = platforms.to_vec();
    sorted.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    sorted.dedup();
    Some(PlatformExcluded {
        platforms: sorted,
        platform: host,
    })
}

/// Why this host's Node would refuse a node plugin: exactly `PLUGIN_NODE_VERSION`'s details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeExcluded {
    /// The plugin's Node range (`runtime.node`), as `VersionReq` prints it: the Node it wants.
    pub wanted: String,
    /// The Node this host runs plugins on.
    pub node: String,
}

impl NodeExcluded {
    /// `PLUGIN_NODE_VERSION`'s message.
    pub fn message(&self) -> String {
        format!(
            "the plugin needs Node {}; this host runs {}",
            self.wanted, self.node
        )
    }
}

/// Why a host running plugins on Node `host` would refuse a plugin whose runtime needs Node
/// `range`, or `None` when it would not: a plugin that is not a node plugin (`range` is `None`)
/// and a host whose Node is unknown (`None`) refuse nothing.
pub fn node_excluded(range: Option<&VersionReq>, host: Option<&Version>) -> Option<NodeExcluded> {
    let (range, host) = (range?, host?);
    (!range.matches(host)).then(|| NodeExcluded {
        wanted: range.to_string(),
        node: host.to_string(),
    })
}
