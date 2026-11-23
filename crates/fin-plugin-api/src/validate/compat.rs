//! Whether this host can run a package by its host API (arch D39, #300): the one check behind
//! the validator's `PLUGIN_HOST_API {range, host, missing?}` and registry search's
//! `Listing.incompatible` (#428), so the two never disagree.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::features::FeatureId;

/// Why this host would refuse a package: exactly `PLUGIN_HOST_API`'s details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Incompatible {
    /// The package's `hostApi` range.
    pub range: String,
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
                self.range, self.host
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

    /// Whether `range` admits `host` (the refusal is then only `missing`).
    pub fn in_range(&self) -> bool {
        match (VersionReq::parse(&self.range), Version::parse(&self.host)) {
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
        range: range.to_string(),
        host: host_api.to_string(),
        missing,
    })
}
