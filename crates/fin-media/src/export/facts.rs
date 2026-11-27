//! The pre-submit facts of an export (6E Decision 9): what `fin-node`'s `renderFacts` reads
//! from the project and the disk before a `media.render` job exists, and what the preflight
//! (`export::preflight`, Task 8a) and the kind's `prepare` (Task 7b, the same facts at the rev
//! preflight checked) decide from. Types only, and the digest `RenderParams.factsDigest` carries.
//!
//! - `originals`: one row per asset the range reaches ([`RangeRefs::assets`], id order), with
//!   the state its original file is in (`ok`, `missing`, `link`, `cloudOnly`, `escapes`,
//!   `changed`, `io`, `unmapped`; 6A's reasons for a source that cannot be opened, and a
//!   library or linked folder this server has no folder for) and, for one that opened, its
//!   fast fingerprint (`fin_probe::fingerprint`, `fp2:`) and whether it names the model's
//!   content (a `legacy` asset's stored `fp1:` checked as `fp1`). A
//!   cloud-only placeholder is never read, so it has no fingerprint.
//! - `codecs`: what the shallow probe of each opened media original says it holds (container,
//!   video codec and profile, audio codec), from the same handle as the fingerprint.
//! - The captions that do not measure are [`RangeRefs::unmeasured`].
//! - `templates`: each Lottie graphic item's `fit × S` and its timeline's resolution (Task 19):
//!   the export's output is applied by `export::template_sides`, so the facts stay free of the
//!   template and the destination.
//!
//! Nothing here depends on the clock or the destination, so the same project at the same rev
//! over unchanged files gives the same facts and the same [`RenderFacts::digest`].

use fin_core::eval::range::RangeRefs;
use fin_core::{AssetKind, Rational, Resolution};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::export::template_sides::TemplateBound;
use crate::jobs::RenderRange;
use crate::{AudioCodec, ContainerKind, VideoCodec};

/// What `renderFacts` answers for `[from, to)` of a timeline at `rev`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenderFacts {
    pub branch: String,
    /// The rev the facts were read at: the head when none was asked for.
    pub rev: u64,
    /// The `txHash` of the record at `rev` (absent at rev 0): the rev alone does not name a
    /// state, since an import rewind can give the same seq to another record (4B).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_hash: Option<String>,
    pub timeline: String,
    /// The timeline's resolution at `rev`: the preflight's output size and frame fit
    /// (`export::fit`).
    pub resolution: Resolution,
    pub range: RangeFacts,
    pub refs: RangeRefs,
    pub originals: Vec<OriginalFact>,
    pub codecs: Vec<CodecFact>,
    /// Each Lottie graphic item's raster bound (Task 19, `export::template_sides`), in the
    /// order met; omitted when empty, so a range without templates keeps its bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<TemplateBound>,
}

impl RenderFacts {
    /// BLAKE3 of the facts' compact JSON, lowercase hex: `RenderParams.factsDigest`, which the
    /// kind's `prepare` compares with the facts it reads again at the same rev.
    pub fn digest(&self) -> String {
        let json = serde_json::to_vec(self).expect("facts serialise");
        blake3::hash(&json).to_hex().to_string()
    }
}

/// The range and its frame and sample counts (`jobs::RenderRange`), with the timeline's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeFacts {
    pub from: Rational,
    pub to: Rational,
    /// The timeline's rate (every template's, spec §9.2).
    pub rate: Rational,
    /// The timeline's end.
    pub end: Rational,
    pub frames: u64,
    pub first_sample: i64,
    pub samples: u64,
}

impl RangeFacts {
    pub fn new(r: &RenderRange, end: Rational) -> RangeFacts {
        RangeFacts {
            from: r.from,
            to: r.to,
            rate: r.rate,
            end,
            frames: r.frames,
            first_sample: r.first_sample,
            samples: r.samples,
        }
    }
}

/// The state of an asset's original file, as the worker's opener would find it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OriginalState {
    /// A regular file opened without following a link; `fingerprint` is set.
    Ok,
    /// No file there (or not a regular file), or an asset id the project does not have.
    Missing,
    /// A symbolic link (or another name surrogate): never followed.
    Link,
    /// A cloud placeholder whose data is not on this machine, or an original in a placeholder
    /// directory: never read.
    CloudOnly,
    /// A stored relative path that leaves the project folder.
    Escapes,
    /// The file changed between its stat and its open (6A's `changed`): read again.
    Changed,
    /// The file could not be stat'ed, opened or read.
    Io,
    /// The asset's location names a library or linked folder this server has no folder for
    /// (`ASSET_ROOT_UNMAPPED`, schema 9): offline here until it is mapped or relinked.
    Unmapped,
}

/// One original of the range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OriginalFact {
    pub asset: String,
    /// Absent for an asset id the project does not have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AssetKind>,
    pub state: OriginalState,
    /// The file's fast fingerprint now (`ok` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// Whether `fingerprint` is the model's (`ok` only): `false` is `ASSET_CHANGED`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint_matches: Option<bool>,
    /// The shallow probe's error code for a media original that opened but does not parse
    /// (`ok` only; the source cannot be decoded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_error: Option<String>,
}

/// What an opened media original holds (its shallow probe's `media`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecFact {
    pub asset: String,
    pub container: ContainerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoCodecFact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioCodecFact>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VideoCodecFact {
    pub codec: VideoCodec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioCodecFact {
    pub codec: AudioCodec,
}
