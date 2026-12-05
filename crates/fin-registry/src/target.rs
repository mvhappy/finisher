//! What a registry vouches for (spec §6.1): a target's signed custom metadata, and a target
//! the TUF client fetched and verified ([`VerifiedTarget`], made by `Registry` in Task 7 and
//! by tests). [`permissions_digest`] is the digest publishers sign into the custom metadata.

use std::path::PathBuf;

use fin_plugin_api::{FeatureId, Lenient, Manifest, Permission, Platform, PluginKind, Runtime};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::plan::PlanWarning;

/// A package target's signed custom metadata (`custom` in its publisher's delegated role): one
/// type for the editor that signs it, the TUF client that reads it and the plan that checks it.
/// The reader is tolerant (#652): a key this host does not know is ignored unless `critical`
/// lists it, and a `kind` or platform it does not know is kept by its spelling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TargetCustom {
    pub id: String,
    pub version: String,
    /// An unknown kind reads as needing a newer host ([`TargetCustom::needs_newer_host`]).
    pub kind: Lenient<PluginKind>,
    pub host_api: String,
    /// An unknown platform matches no host and needs a newer host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<Lenient<Platform>>,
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
    /// The keys a host must understand to use this version (#652; JWS `crit`): a listed key
    /// this host does not know, present in the map, marks the version `needsNewerHost` and
    /// install refuses it `PLUGIN_HOST_TOO_OLD`. Never lists a `BASELINE_KEYS` key. Anything
    /// but a list of strings is not valid metadata.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub critical: Vec<String>,
}

/// The keys of the first release (#652): every host reads them, so `critical` never lists one.
pub const BASELINE_KEYS: [&str; 13] = [
    "id",
    "version",
    "kind",
    "hostApi",
    "platforms",
    "license",
    "permissionsDigest",
    "manifestSha256",
    "yanked",
    "bytesUnpacked",
    "requires",
    "node",
    "critical",
];

/// Whether a host that does not know a key may ignore it (#652).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyClass {
    Critical,
    Hint,
}

/// Each key added after the first release with its class; the one place a key is declared a
/// hint. [`custom_for`] lists in `critical` every key it writes that is neither baseline nor a
/// hint here, so a key left out is critical.
pub const LATER_KEYS: &[(&str, KeyClass)] = &[];

/// Whether this host understands the signed `custom` key `k`.
pub fn known_key(k: &str) -> bool {
    BASELINE_KEYS.contains(&k) || LATER_KEYS.iter().any(|(n, _)| *n == k)
}

/// The keys of `m` a writer lists in `critical`: neither baseline nor declared a hint.
fn critical_keys(m: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    m.keys()
        .filter(|k| !BASELINE_KEYS.contains(&k.as_str()))
        .filter(|k| {
            LATER_KEYS
                .iter()
                .find(|(n, _)| n == k)
                .is_none_or(|(_, c)| *c == KeyClass::Critical)
        })
        .cloned()
        .collect()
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
        let node_ok = c.node.as_deref().is_none_or(|n| {
            c.kind != Lenient::Known(PluginKind::Content) && semver::VersionReq::parse(n).is_ok()
        });
        (requires_ok && node_ok && semver::VersionReq::parse(&c.host_api).is_ok()).then_some(c)
    }

    /// The metadata in a target's `custom` map when it only parses (the shape, not the values):
    /// what picks the version an install fetches, so a malformed newest version is fetched and
    /// refused `REGISTRY_INVALID {reason: custom}` rather than skipped (review of #428).
    /// A `requires` that is not a list of strings (`null`, a number, a list of numbers), and a
    /// `node` that is not a string (#535), and a `critical` that is not a list of strings
    /// (#652), are read as absent here, so the version stays eligible and its fetch says why.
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
        if m.get("critical").is_some_and(|r| {
            !r.as_array()
                .is_some_and(|a| a.iter().all(serde_json::Value::is_string))
        }) {
            m.remove("critical");
        }
        serde_json::from_value(serde_json::Value::Object(m)).ok()
    }

    /// Why this host cannot use the version `raw` (its signed `custom`) describes, sorted: each
    /// key `critical` lists that is in `raw` and this host does not know, `kind` when its
    /// value is one this host does not know, and `platforms` when it names a platform this host
    /// does not know (the strict manifest would refuse it at plan, after a download; #652).
    /// Empty when it can.
    pub fn needs_newer_host(
        &self,
        raw: &serde_json::Map<String, serde_json::Value>,
    ) -> Vec<String> {
        let mut keys: Vec<String> = self
            .critical
            .iter()
            .filter(|k| raw.contains_key(k.as_str()) && !known_key(k))
            .cloned()
            .collect();
        if self.kind.known().is_none() {
            keys.push("kind".into());
        }
        if self.platforms.iter().any(|p| p.known().is_none()) {
            keys.push("platforms".into());
        }
        keys.sort();
        keys.dedup();
        keys
    }

    /// Why a host at `host_api` announcing `features` would refuse this version by its signed
    /// `hostApi` and `requires` (`PLUGIN_HOST_API`'s details), by the one check registry search
    /// and the validator make ([`fin_plugin_api::incompatible`]); `None` when it would not, or
    /// when `hostApi` does not parse (no such custom is listed, and the plan refuses it).
    pub fn incompatible(
        &self,
        host_api: &semver::Version,
        features: &std::collections::BTreeSet<FeatureId>,
    ) -> Option<fin_plugin_api::validate::compat::Incompatible> {
        let range = semver::VersionReq::parse(&self.host_api).ok()?;
        fin_plugin_api::incompatible(&range, self.requires.as_deref(), host_api, features)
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
    /// The pinned root (SHA-256, lowercase hex) of the registry whose TUF metadata verified
    /// this target (plan 8H Task 27): a copyleft codec plan records it, and is refused when the
    /// registry now added under `registry_id` has another root.
    pub root_sha256: String,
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
    let mut c = TargetCustom {
        id: manifest.id.to_string(),
        version: manifest.version.to_string(),
        kind: Lenient::Known(manifest.kind),
        host_api: manifest.host_api.to_string(),
        platforms: manifest
            .platforms
            .iter()
            .copied()
            .map(Lenient::Known)
            .collect(),
        license: manifest.license.clone(),
        permissions_digest: permissions_digest(&manifest.permissions),
        manifest_sha256: crate::package::hex(&sha2::Sha256::digest(manifest_bytes)),
        yanked: false,
        bytes_unpacked,
        requires: signed_requires(manifest),
        node: node_range(manifest).map(ToString::to_string),
        critical: Vec::new(),
    };
    c.critical = critical_keys(&c.to_map());
    c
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
