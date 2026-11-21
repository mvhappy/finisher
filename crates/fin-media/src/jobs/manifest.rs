//! The job inputs `fin-node` writes (spec §4.2): `in/snapshot.json` and `in/manifest.json`.

use std::collections::BTreeMap;

use fin_core::{AssetKind, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::proxy::{ProxyCodec, ProxyTier};

/// `in/snapshot.json` (plan 6A Decision 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobSnapshot {
    pub branch: String,
    pub rev: u64,
    pub project: Project,
}

/// The render manifest's version.
pub const MANIFEST_VERSION: u32 = 1;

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
}

/// One asset of the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestAsset {
    pub asset: String,
    pub kind: AssetKind,
    pub fingerprint: String,
    /// The file on this machine (plan 6A Decision 5: the model's stored path), `null` when it
    /// is missing or may not be granted.
    pub original: Option<OriginalFile>,
    /// Why `original` is `null` when the host refused it rather than found nothing there: 6A's
    /// reason (`escapes`: a stored relative path that leaves the project folder, never granted
    /// to a worker). The worker's `ORIGINALS_MISSING {reason}` says it; absent, `missing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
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
    /// The entry's directory on this machine, absolute.
    pub dir: String,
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
    /// The entry's directory on this machine, absolute.
    pub dir: String,
}

/// A file a worker opens, with what it looked like when the manifest was written.
///
/// `path` may be absolute anywhere on the machine (the model stores the path the user gave:
/// plan 6A Decision 5) and the directories above the file may be links: **by design** only the
/// file itself is opened no-follow and checked against these facts. The manifest is the host's,
/// written from the project's own model, never from anything a worker or a client sent in the
/// job; `--replay` of a directory that is not the caller's own is the exception, and confines
/// originals to the directory (`--originals-anywhere` lifts that). The worker
/// opens it through `fin-library`'s no-follow opener, which refuses it once its size, mtime or
/// file id changed (`ORIGINALS_MISSING {reason: changed}`); `mtimeNs` and `fileId` are
/// encoded as `fin-library`'s `Expect` encodes them (a decimal string; standard base64).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OriginalFile {
    /// Absolute.
    pub path: String,
    pub size: u64,
    pub mtime_ns: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub file_id: Option<String>,
}

/// Font bytes for captions (plan 6A Decision 3): the server's font cache, read-only, then the
/// project's font asset files by SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFonts {
    /// `<server-data>/fonts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub cache: Option<String>,
    #[serde(default)]
    pub files: Vec<FontFileRef>,
}

/// A project font asset's file and the SHA-256 its asset pins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FontFileRef {
    pub sha256: String,
    pub original: OriginalFile,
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
            original: None,
            refused: None,
            proxies: vec![ManifestProxy {
                tier: ProxyTier::Preview,
                key: "k".repeat(64),
                dir: "/c/kk/key".into(),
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
