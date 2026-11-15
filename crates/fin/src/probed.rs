//! What the server's `asset.probe` answers `fin asset add` (split from `backend.rs`).

use fin_core::{
    AssetKind, AudioInfo, FontFile, ImageInfo, LottieInfo, LutInfo, Rational, VideoInfo,
};
use serde::{Deserialize, Serialize};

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
