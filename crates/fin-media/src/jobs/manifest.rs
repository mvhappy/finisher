//! The job inputs `fin-node` writes (spec §4.2): `in/snapshot.json` and `in/manifest.json`.
//! Both name inputs ([`InputName`], listed in `in/inputs.json`), never a place on the machine
//! (#327, arch D38).

use std::collections::BTreeMap;

use fin_core::{AssetKind, AssetRoot, CoreError, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::inputs::{InputName, JobInputs};
use super::proxy::{ProxyCodec, ProxyTier};

/// `in/snapshot.json` (plan 6A Decision 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobSnapshot {
    pub branch: String,
    pub rev: u64,
    pub project: Project,
}

impl JobSnapshot {
    /// The snapshot a worker reads: `project` with the path of every `legacy` location blanked,
    /// for every asset, referenced or not (schema 8's string is often absolute: it stays in the
    /// host's model, #327). Evaluation reads asset ids, never paths, so plans and their hashes
    /// are the same with and without it. The typed `Project` carries no reader floor
    /// (`minModelSchemaVersion`, which `snapshot.get` and a plugin's snapshot add, arch D39):
    /// the worker is this build and checks none (#734).
    pub fn for_worker(branch: String, rev: u64, mut project: Project) -> JobSnapshot {
        for a in project.assets.values_mut() {
            if a.location.root == AssetRoot::Legacy {
                a.location.path.clear();
            }
        }
        JobSnapshot {
            branch,
            rev,
            project,
        }
    }
}

/// The render manifest's version: 2 names inputs (#327); a version-1 manifest is never read.
pub const MANIFEST_VERSION: u32 = 2;

/// `in/manifest.json` (spec §4.2): built by `fin-node` from the snapshot's asset table,
/// never by the worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenderManifest {
    /// [`MANIFEST_VERSION`].
    pub version: u32,
    /// Every asset the snapshot references, once.
    pub assets: Vec<ManifestAsset>,
    #[serde(default)]
    pub fonts: ManifestFonts,
    /// The `pcm48` entries the media cache holds for the assets, by asset id (plan 6C Task 21:
    /// `media.listen` mixes from them and decodes the originals of the others), pinned for the
    /// job's life by the host. Absent for every other kind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pcm: BTreeMap<String, ManifestPcm>,
}

impl RenderManifest {
    pub fn asset(&self, id: &str) -> Option<&ManifestAsset> {
        self.assets.iter().find(|a| a.asset == id)
    }

    /// Every input the manifest names, once each, in name order.
    pub fn names(&self) -> Vec<&InputName> {
        let mut out: Vec<&InputName> = self
            .assets
            .iter()
            .flat_map(|a| std::iter::once(&a.input).chain(a.proxies.iter().map(|p| &p.input)))
            .chain(self.pcm.values().map(|p| &p.input))
            .chain(self.fonts.cache_input.iter())
            .chain(self.fonts.files.iter().map(|f| &f.input))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// This build's version, and every input it names listed in `inputs`.
    pub fn check(&self, inputs: &JobInputs) -> Result<(), CoreError> {
        if self.version != MANIFEST_VERSION {
            return Err(CoreError::new(
                "JOB_INPUT_INVALID",
                format!(
                    "manifest.json is version {}, this worker reads {MANIFEST_VERSION}",
                    self.version
                ),
            ));
        }
        match self.names().into_iter().find(|n| inputs.get(n).is_none()) {
            Some(n) => Err(CoreError::new(
                "JOB_INPUT_INVALID",
                format!("manifest.json names {n}, which inputs.json does not list"),
            )
            .with_details(serde_json::json!({ "input": n.as_str() }))),
            None => Ok(()),
        }
    }
}

/// One asset of the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestAsset {
    pub asset: String,
    pub kind: AssetKind,
    pub fingerprint: String,
    /// The original (`asset:<id>`). The binding says where it is, or why it is absent (6A's
    /// refusals: `escapes`, `link`, `changed`, … which the worker's `ORIGINALS_MISSING {reason}`
    /// says; none: `notFound`).
    pub input: InputName,
    /// The proxies the media cache holds for this asset's fingerprint when the manifest was
    /// written (spec §4.2 "from 6B"; plan 6B-1 Task 16), pinned for the job's life by the host.
    /// A layer reads the `1080` one only under [`LayerReads::ProxyFirst`] (a `media.look` that
    /// does not ask for originals; [`ManifestAsset::proxy_for`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxies: Vec<ManifestProxy>,
}

impl ManifestAsset {
    /// The proxy of `tier`, if the manifest lists one.
    pub fn proxy(&self, tier: ProxyTier) -> Option<&ManifestProxy> {
        self.proxies.iter().find(|p| p.tier == tier)
    }

    /// The proxy of `tier` a layer of this asset may read under `reads`: none for
    /// [`LayerReads::Originals`], whatever the manifest lists and whether or not the original is
    /// there.
    pub fn proxy_for(&self, reads: LayerReads, tier: ProxyTier) -> Option<&ManifestProxy> {
        match reads {
            LayerReads::Originals => None,
            LayerReads::ProxyFirst => self.proxy(tier),
        }
    }
}

/// What a media job's layers may be read from (owner answer 4, 2026-11-14; spec §26.7, §7.2
/// "offline libraries"). A proxy stands in for an original that is gone only when the job opts
/// in with [`LayerReads::ProxyFirst`]: the default refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerReads {
    /// Originals only: a layer never reads a proxy, and an original that is gone is
    /// `ORIGINALS_MISSING`. The default, and **the only mode an export (6E) may use**: a proxy
    /// never stands in for a missing original there. Also `fin look --originals`.
    #[default]
    Originals,
    /// Looks and preview: the listed proxy while the original is the file the manifest describes
    /// or is gone, which is only not found at its path or cloud-only (then the frame carries an
    /// `originalOffline` notice); the original when the proxy cannot be read, or when the opener
    /// refuses the original any other way: changed, a link, outside `--replay`, or an I/O error
    /// such as EACCES (a proxy is never drawn for a file that may not be the content it was made
    /// from, nor over a fault that `ORIGINALS_MISSING` must report).
    ProxyFirst,
}

impl LayerReads {
    /// A `media.look`'s mode: [`ProxyFirst`](Self::ProxyFirst) unless it asks for `originals`.
    pub fn look(originals: bool) -> LayerReads {
        if originals {
            LayerReads::Originals
        } else {
            LayerReads::ProxyFirst
        }
    }
}

/// One proxy entry of the media cache (`cache/media/<key[0..2]>/<key>/`): `proxy.mp4`,
/// `table.bin` (the original's sample table) and `meta.json` (plan 6B-1 Decision 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestProxy {
    pub tier: ProxyTier,
    /// The entry's cache key.
    pub key: String,
    /// The entry's directory (`cache:<key>`).
    pub input: InputName,
    pub codec: ProxyCodec,
}

/// One `pcm48` entry of the media cache (`cache/media/<key[0..2]>/<key>/`): `meta.json` and its
/// chunks (plan 6C Decision 7). The worker reads it through `audio_src::CachedSource`, which
/// recomputes the key from `meta.json` and checks every chunk's size and BLAKE3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestPcm {
    /// The entry's cache key.
    pub key: String,
    /// The entry's directory (`cache:<key>`).
    pub input: InputName,
}

/// Font bytes for captions (plan 6A Decision 3): the server's font cache, read-only, then the
/// project's font asset files by SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFonts {
    /// `<server-data>/fonts` (`fonts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "InputName")]
    pub cache_input: Option<InputName>,
    #[serde(default)]
    pub files: Vec<FontFileRef>,
}

/// A project font asset's file (`font:<assetId>`) and the SHA-256 its asset pins. Several assets
/// may pin one SHA: each is listed, and the worker tries them in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FontFileRef {
    pub sha256: String,
    pub input: InputName,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::ProxyCodec;

    fn offline_with_proxy() -> ManifestAsset {
        ManifestAsset {
            asset: "a1".into(),
            kind: AssetKind::Media,
            fingerprint: "fp".into(),
            input: InputName::asset("a1").unwrap(),
            proxies: vec![ManifestProxy {
                tier: ProxyTier::Preview,
                key: "k".repeat(64),
                input: InputName::cache(&"k".repeat(64)).unwrap(),
                codec: ProxyCodec::Av1,
            }],
        }
    }

    #[test]
    fn the_default_and_export_mode_never_reads_a_proxy() {
        let a = offline_with_proxy();
        // An export builds its sources with the default: the original is gone, a proxy is
        // listed, and still nothing stands in for it.
        assert_eq!(LayerReads::default(), LayerReads::Originals);
        assert_eq!(a.proxy_for(LayerReads::default(), ProxyTier::Preview), None);
        assert_eq!(
            a.proxy_for(LayerReads::look(true), ProxyTier::Preview),
            None
        );
        // A look opts in.
        assert_eq!(LayerReads::look(false), LayerReads::ProxyFirst);
        assert_eq!(
            a.proxy_for(LayerReads::ProxyFirst, ProxyTier::Preview),
            a.proxies.first()
        );
        assert_eq!(a.proxy_for(LayerReads::ProxyFirst, ProxyTier::Scrub), None);
    }
}
