//! What a registry vouches for (spec §6.1): a target's signed custom metadata, and a target
//! the TUF client fetched and verified ([`VerifiedTarget`], made by `Registry` in Task 7 and
//! by tests). [`permissions_digest`] is the digest publishers sign into the custom metadata.

use std::path::PathBuf;

use fin_plugin_api::{FeatureId, Manifest, Permission, Platform, PluginKind, Runtime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::plan::PlanWarning;

/// A package target's signed custom metadata (`custom` in its publisher's delegated role): one
/// type for the editor that signs it, the TUF client that reads it and the plan that checks it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TargetCustom {
    pub id: String,
    pub version: String,
    pub kind: fin_plugin_api::PluginKind,
    pub host_api: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<Platform>,
    pub license: String,
    /// [`permissions_digest`] of the manifest's permissions.
    pub permissions_digest: String,
    /// Lowercase hex SHA-256 of `finisher-plugin.json`.
    pub manifest_sha256: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yanked: bool,
    pub bytes_unpacked: u64,
    /// The manifest's `requires` (host-API feature ids, arch D39), sorted and once each;
    /// absent for a legacy manifest, present even when empty (#428). Search says from it what
    /// this host lacks; the plan checks it against the manifest. Present means a list: a signed
    /// `null` does not parse.
    #[serde(
        default,
        deserialize_with = "present_list",
        skip_serializing_if = "Option::is_none"
    )]
    pub requires: Option<Vec<FeatureId>>,
    /// A node plugin's Node range (the manifest's `runtime.node`) as `VersionReq` prints it, as
    /// `hostApi` is; absent for any other runtime (#535). Search marks from it a range this
    /// host's Node misses; the plan checks it against the manifest. Present means a string: a
    /// signed `null` does not parse.
    #[serde(
        default,
        deserialize_with = "present_string",
        skip_serializing_if = "Option::is_none"
    )]
    pub node: Option<String>,
}

impl TargetCustom {
    /// The custom metadata of a package whose manifest is `m` (bytes `manifest_bytes`) and
    /// whose files unpack to `bytes_unpacked` bytes.
    pub fn from_manifest(m: &Manifest, manifest_bytes: &[u8], bytes_unpacked: u64) -> Self {
        custom_for(m, manifest_bytes, bytes_unpacked)
    }

    pub fn to_map(&self) -> serde_json::Map<String, serde_json::Value> {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(m)) => m,
            _ => unreachable!("a struct serialises to an object"),
        }
    }

    /// The metadata in a target's `custom` map, when it is valid package metadata: it parses
    /// (a `requires` key holding a list, a `node` key a string), `hostApi` is a semver range,
    /// `requires`, when present, holds ids in the grammar, sorted and once each (#428), and
    /// `node`, when present, is a semver range on a code package (#535; a content pack has no
    /// runtime, and a code package whose runtime is not node is the plan's `metadataMismatch`,
    /// since the custom does not say its runtime). Search, `info` and the fetch read it through
    /// this.
    pub fn from_map(m: &serde_json::Map<String, serde_json::Value>) -> Option<TargetCustom> {
        let c: TargetCustom = serde_json::from_value(serde_json::Value::Object(m.clone())).ok()?;
        let requires_ok = c
            .requires
            .as_deref()
            .is_none_or(|r| r.iter().all(FeatureId::is_valid) && r.windows(2).all(|w| w[0] < w[1]));
        let node_ok = c
            .node
            .as_deref()
            .is_none_or(|n| c.kind == PluginKind::Code && semver::VersionReq::parse(n).is_ok());
        (requires_ok && node_ok && semver::VersionReq::parse(&c.host_api).is_ok()).then_some(c)
    }

    /// The metadata in a target's `custom` map when it only parses (the shape, not the values):
    /// what picks the version an install fetches, so a malformed newest version is fetched and
    /// refused `REGISTRY_INVALID {reason: custom}` rather than skipped (review of #428).
    /// A `requires` that is not a list of strings (`null`, a number, a list of numbers), and a
    /// `node` that is not a string (#535), are read as absent here, so the version stays
    /// eligible and its fetch says why.
    pub fn parse_map(m: &serde_json::Map<String, serde_json::Value>) -> Option<TargetCustom> {
        let mut m = m.clone();
        if m.get("requires").is_some_and(|r| {
            !r.as_array()
                .is_some_and(|a| a.iter().all(serde_json::Value::is_string))
        }) {
            m.remove("requires");
        }
        if m.get("node").is_some_and(|n| !n.is_string()) {
            m.remove("node");
        }
        serde_json::from_value(serde_json::Value::Object(m)).ok()
    }
}

/// `requires` when the key is there: a list, never `null` (absent is the legacy `None`).
fn present_list<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<FeatureId>>, D::Error> {
    Vec::<FeatureId>::deserialize(d).map(Some)
}

/// `node` when the key is there: a string, never `null` (absent is "not a node plugin").
fn present_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

/// A target fetched by the TUF client, whose bytes matched its signed length and hashes.
/// [`crate::plan::make_plan`] checks the file against them again while copying it into
/// staging.
#[derive(Debug, Clone)]
pub struct VerifiedTarget {
    pub registry_id: String,
    /// The fetched `.finpkg`.
    pub archive: PathBuf,
    /// The signed length and SHA-256 (lowercase hex).
    pub length: u64,
    pub sha256: String,
    pub custom: TargetCustom,
    /// Days the registry is past its expiry (relaxed freshness), when it is.
    pub stale_days: Option<u16>,
    /// Advisories and other registry warnings that apply to this version (Task 7).
    pub warnings: Vec<PlanWarning>,
}

/// BLAKE3 (hex) over the permissions' canonical JSON, sorted, so order never matters.
pub fn permissions_digest(perms: &[Permission]) -> String {
    let mut items: Vec<String> = perms
        .iter()
        .map(|p| crate::plan::canonical_json(&serde_json::to_value(p).unwrap_or_default()))
        .collect();
    items.sort();
    items.dedup();
    blake3::hash(format!("[{}]", items.join(",")).as_bytes())
        .to_hex()
        .to_string()
}

/// The custom metadata a publisher signs for `manifest` (`fin-plugin registry publish`, tests).
pub fn custom_for(manifest: &Manifest, manifest_bytes: &[u8], bytes_unpacked: u64) -> TargetCustom {
    use sha2::Digest;
    TargetCustom {
        id: manifest.id.to_string(),
        version: manifest.version.to_string(),
        kind: manifest.kind,
        host_api: manifest.host_api.to_string(),
        platforms: manifest.platforms.clone(),
        license: manifest.license.clone(),
        permissions_digest: permissions_digest(&manifest.permissions),
        manifest_sha256: crate::package::hex(&sha2::Sha256::digest(manifest_bytes)),
        yanked: false,
        bytes_unpacked,
        requires: signed_requires(manifest),
        node: node_range(manifest).map(ToString::to_string),
    }
}

/// The manifest's Node range when its runtime is node, what a publisher signs as `node` (#535).
pub fn node_range(manifest: &Manifest) -> Option<&semver::VersionReq> {
    match &manifest.runtime {
        Some(Runtime::Node { node, .. }) => Some(node),
        _ => None,
    }
}

/// The set of the manifest's `requires` as a publisher signs it: sorted, once each; `None` for a
/// legacy manifest (#428).
pub fn signed_requires(manifest: &Manifest) -> Option<Vec<FeatureId>> {
    manifest.requires.as_ref().map(|r| {
        let mut v = r.clone();
        v.sort();
        v.dedup();
        v
    })
}

/// A package described as a publisher signs it: its length, SHA-256 and custom metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub length: u64,
    pub sha256: String,
    pub custom: TargetCustom,
}

/// Reads `archive` through the strict reader into `scratch` (which must not exist, and is
/// removed again) and describes it ([`custom_for`]); `fin-plugin registry publish` and test
/// sources use it.
pub fn describe_package(
    archive: &std::path::Path,
    scratch: &std::path::Path,
) -> Result<Described, crate::RegistryError> {
    use sha2::Digest;
    let bytes = std::fs::read(archive).map_err(|e| crate::RegistryError::io("read", archive, e))?;
    let unpacked = crate::package::unpack(
        archive,
        scratch,
        |m: &Manifest| m.executables(),
        &crate::package::Limits::default(),
    );
    let _ = std::fs::remove_dir_all(scratch);
    let unpacked = unpacked?;
    let manifest: Manifest = serde_json::from_slice(&unpacked.manifest).map_err(|e| {
        crate::RegistryError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!("the manifest does not parse: {e}"),
            serde_json::json!({ "path": "", "reason": "schema" }),
        )
    })?;
    let total = unpacked.files.values().map(|f| f.size).sum();
    Ok(Described {
        length: bytes.len() as u64,
        sha256: crate::package::hex(&sha2::Sha256::digest(&bytes)),
        custom: custom_for(&manifest, &unpacked.manifest, total),
    })
}
