//! What the server's `asset.probe` answers `fin asset add` (split from `backend.rs`).

use fin_core::{
    AssetKind, AudioInfo, FontFile, ImageInfo, LottieInfo, LutInfo, Rational, VideoInfo,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What the server's probe reports about a file: its kind and that kind's `asset.add`
/// fields (`fin-probe`'s `Probe`, less its size).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Probed {
    /// Absolute path as the server resolved it.
    #[serde(default)]
    pub path: String,
    pub kind: AssetKind,
    #[serde(default)]
    pub duration: Option<Rational>,
    #[serde(default)]
    pub video: Option<VideoInfo>,
    #[serde(default)]
    pub audio: Option<AudioInfo>,
    #[serde(default)]
    pub image: Option<ImageInfo>,
    #[serde(default)]
    pub lottie: Option<LottieInfo>,
    #[serde(default)]
    pub font: Option<FontFile>,
    #[serde(default)]
    pub lut: Option<LutInfo>,
    pub fingerprint: String,
}

impl Probed {
    /// The `asset.add` that registers the probed file as `id`.
    pub fn into_asset_add(self, id: String) -> fin_core::AssetAdd {
        fin_core::AssetAdd {
            id,
            kind: self.kind,
            path: self.path,
            fingerprint: self.fingerprint,
            duration: self.duration,
            video: self.video,
            audio: self.audio,
            image: self.image,
            lottie: self.lottie,
            font: self.font,
            lut: self.lut,
            bin: None,
        }
    }
}

/// The `asset.probe` payload: `as` a kind and the add's `branch` (whose font pins an SVG's
/// text must be in, 6D Task 14) when given.
pub(crate) fn probe_payload(
    project_id: &str,
    path: &str,
    as_kind: Option<&str>,
    branch: Option<&str>,
) -> Value {
    let mut payload = json!({ "projectId": project_id, "path": path });
    if let Some(kind) = as_kind {
        payload["as"] = json!(kind);
    }
    if let Some(b) = branch {
        payload["branch"] = json!(b);
    }
    payload
}
