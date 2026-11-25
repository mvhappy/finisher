//! What the server's `asset.probe` answers `fin asset add` (split from `backend.rs`).

use fin_core::{
    AssetKind, AssetLocation, AudioInfo, CoreError, FontFile, ImageInfo, LottieInfo, LutInfo,
    Rational, VideoInfo,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What the server's probe reports about a file: its kind and that kind's `asset.add`
/// fields (`fin-probe`'s `Probe`, less its size), where the file is as a record names it
/// (`location`, schema 9: the server chose the root) and, for a file it hashed, `contentHash`.
/// The answer names a few of the records' keys apart (#571, `@finisher/contracts`'
/// `AssetProbeAnswerSchema`): `fontFile`, a video's `displaySize`, a template's `fontFamilies`
/// and `slotDefs`; [`wire`] reads them back into `fin_core`'s records.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Probed {
    /// Absolute path as the server resolved it.
    #[serde(default)]
    pub path: String,
    pub kind: AssetKind,
    #[serde(default)]
    pub duration: Option<Rational>,
    #[serde(default, deserialize_with = "wire::video")]
    pub video: Option<VideoInfo>,
    #[serde(default)]
    pub audio: Option<AudioInfo>,
    #[serde(default)]
    pub image: Option<ImageInfo>,
    #[serde(default, deserialize_with = "wire::lottie")]
    pub lottie: Option<LottieInfo>,
    #[serde(default, rename = "fontFile")]
    pub font: Option<FontFile>,
    #[serde(default)]
    pub lut: Option<LutInfo>,
    pub fingerprint: String,
    /// The file as a record names it (arch D40): a root and a path below it. A server that
    /// answers none predates schema 9, and nothing is built from its answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<AssetLocation>,
    /// The whole file's BLAKE3 (`blake3:` and 64 hex) when the server hashed it at probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    /// A workspace file the server placed into `assets/` (`asset.probe {place: true}`, plan 7G
    /// Decision 9): the asset records `placed.path`, not the workspace file's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<Placed>,
}

/// What `asset.probe` placed: the copy's path relative to the project folder (`assets/…`), its
/// BLAKE3, and whether this call copied it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub path: String,
    pub blake3: String,
    pub copied: bool,
}

impl Probed {
    /// This answer for the file `fin` sent as `sent`: the path the asset records is the placed
    /// copy's when the server placed it, else the one sent (`asset.probe` answers no path).
    pub fn for_sent(self, sent: &str) -> Probed {
        let path = self
            .placed
            .as_ref()
            .map_or_else(|| sent.to_string(), |p| p.path.clone());
        Probed { path, ..self }
    }

    /// The location the server answered, or `SCHEMA_VERSION` for a server older than schema 9
    /// (its answer names an absolute path, which no record holds any more).
    fn location(&self) -> Result<AssetLocation, CoreError> {
        self.location.clone().ok_or_else(|| {
            CoreError::new(
                "SCHEMA_VERSION",
                "the server's probe names no location: it is older than this fin",
            )
            .with_details(json!({ "expected": fin_core::SCHEMA_VERSION, "field": "location" }))
            .with_fix("update finisherd to this fin's version")
        })
    }

    /// The `asset.update` that points asset `id` at the probed file (plan 7G Task 10).
    pub fn into_asset_update(self, id: String) -> Result<fin_core::AssetUpdate, CoreError> {
        Ok(fin_core::AssetUpdate {
            id,
            kind: self.kind,
            location: self.location()?,
            fingerprint: self.fingerprint,
            content_hash: self.content_hash,
            duration: self.duration,
            video: self.video,
            audio: self.audio,
            image: self.image,
            lottie: self.lottie,
            font: self.font,
            lut: self.lut,
            pins: Default::default(),
        })
    }

    /// The `asset.add` that registers the probed file as `id`.
    pub fn into_asset_add(self, id: String) -> Result<fin_core::AssetAdd, CoreError> {
        Ok(fin_core::AssetAdd {
            id,
            kind: self.kind,
            location: self.location()?,
            fingerprint: self.fingerprint,
            content_hash: self.content_hash,
            duration: self.duration,
            video: self.video,
            audio: self.audio,
            image: self.image,
            lottie: self.lottie,
            font: self.font,
            lut: self.lut,
            bin: None,
        })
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
    // An add or update (on a branch) places a workspace file; the server links any other.
    if branch.is_some() {
        payload["place"] = json!(true);
    }
    if let Some(kind) = as_kind {
        payload["as"] = json!(kind);
    }
    if let Some(b) = branch {
        payload["branch"] = json!(b);
    }
    payload
}

/// The answer's names of `fin_core` records' keys (#571), read back into the records.
mod wire {
    use fin_core::{LottieInfo, VideoInfo};
    use serde::{Deserialize, Deserializer, de::DeserializeOwned};
    use serde_json::Value;

    pub fn video<'de, D: Deserializer<'de>>(d: D) -> Result<Option<VideoInfo>, D::Error> {
        renamed(d, &[("displaySize", "display")])
    }

    pub fn lottie<'de, D: Deserializer<'de>>(d: D) -> Result<Option<LottieInfo>, D::Error> {
        renamed(d, &[("fontFamilies", "fonts"), ("slotDefs", "slots")])
    }

    fn renamed<'de, D: Deserializer<'de>, T: DeserializeOwned>(
        d: D,
        keys: &[(&str, &str)],
    ) -> Result<Option<T>, D::Error> {
        let Some(mut v) = Option::<Value>::deserialize(d)? else {
            return Ok(None);
        };
        if let Some(m) = v.as_object_mut() {
            for (wire, record) in keys {
                if let Some(x) = m.remove(*wire) {
                    m.insert((*record).to_string(), x);
                }
            }
        }
        serde_json::from_value(v)
            .map(Some)
            .map_err(serde::de::Error::custom)
    }
}
