//! The export encoder choice (6E plan Decision 5; spec §6.2, §9.2; owner decisions 1 and 9).
//!
//! [`encoders`] answers, for a template on this machine, the template's own codecs and the
//! encoders that may produce them, in the order they are tried: the encoders the capability
//! answer lists that the policy (`encoder_allowed`, `audio_encoder_allowed`) accepts for an
//! export. Preflight asks it, and the worker opens through `open_encoder` with the same purpose,
//! so a mismatch fails typed there too. **It never switches template or codec**: a template
//! that cannot be produced is `EXPORT_TEMPLATE_UNSUPPORTED {reason: encoder, missing}`, each
//! missing codec with its reason (`noEncoder`, `gpuForDistributed`, `hevcBuiltIn`) and the
//! guidance codes that apply; for H.264 and HEVC the fix names the codec plugin and offers
//! `av1-web` (`details.offer`).
//!
//! The capability answer is read through [`CapsView`]:
//! - `V2` (`media.capabilities` v2, 6B-1 Task 8): the video candidates are the encode backends
//!   of the rows for the template's codec, profile and depth (8 bits; 10 for HEVC Main 10; a row
//!   with no profile or depth is the codec as a whole), in the order tried, with each backend's `hw`; the answer wins
//!   over `BACKENDS` (a macOS answer whose H.264 row encodes with nothing refuses H.264 although
//!   `BACKENDS` lists VideoToolbox). A refusal passes on those rows' guidance about encoding
//!   (or about both directions) only. Audio comes from the audio rows the same way; a missing
//!   audio row (before 6C Task 17) falls back to the static tables;
//! - `Static` (no answer cached): the encoders every build for the OS serves without asking
//!   (`BackendEntry::serves_without_answer`: SVT-AV1; an OS encoder only from an answer);
//!   libopus, and vo-aacenc on Linux.
//!
//! The H.264 level depends on the output size and rate, so [`ExportEncoders`]' `level` is
//! left to the caller, which knows them (`fit::h264_level`).

use fin_core::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::fit::H264Level;
use super::template::FormatTemplate;
pub use crate::backend::Os;
use crate::backend::{BACKENDS, EncodePurpose, PolicyReason, VendorClass, encoder_allowed};
use crate::backend_audio::audio_encoder_allowed;
use crate::jobs::{
    Batch, CapLevel, CodecCaps, Direction, Guidance, GuidanceCode, MediaCapabilities, Profile,
};
use crate::{AudioCodec, VideoCodec};

/// The capability answer the choice reads.
#[derive(Debug, Clone, Copy)]
pub enum CapsView<'a> {
    V2(&'a MediaCapabilities),
    /// No answer: the backends with code in every build.
    Static,
}

/// The bit depth an export at `profile` writes: 4:2:0 at 8 bits, 10 for HEVC Main 10 (the
/// template profiles: H.264 Baseline, Main, High; AV1 Main; HEVC Main, Main 10).
fn export_depth(profile: Profile) -> u8 {
    if profile == Profile::Main10 { 10 } else { 8 }
}

/// The rows of `caps` an export of `codec` at `profile` is encoded under.
fn export_rows(
    caps: &MediaCapabilities,
    codec: VideoCodec,
    profile: Profile,
) -> impl Iterator<Item = &CodecCaps> {
    let depth = export_depth(profile);
    caps.rows(codec).filter(move |r| {
        r.profile.is_none_or(|p| p == profile) && r.bit_depth.is_none_or(|d| d == depth)
    })
}

/// The encode lines of `guidance` (or about both directions), as a refusal lists them.
fn encode_lines<'a>(
    guidance: impl IntoIterator<Item = &'a Guidance>,
) -> impl Iterator<Item = (GuidanceCode, Option<Batch>, String)> {
    (guidance.into_iter())
        .filter(|g| g.about(Direction::Encode))
        .map(|g| (g.code, g.batch, g.fix.clone()))
}

/// One encoder that may be tried, by its `fin_media::backend` name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub backend: String,
    pub class: VendorClass,
    /// Runs on hardware: the job takes the `hwenc` pool (Decision 1).
    pub hw: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoEncoders {
    pub codec: VideoCodec,
    pub profile: Profile,
    /// H.264 only, set by the caller from the output size, rate and bitrate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<H264Level>,
    /// In the order tried; `ENCODER_HUNG` moves to the next (Decision 5).
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioEncoders {
    pub codec: AudioCodec,
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportEncoders {
    pub video: VideoEncoders,
    pub audio: AudioEncoders,
}

/// The audio encoders with code in every build of an OS (`CapsView::Static`), whatever the
/// target this crate is built for (`AUDIO_BACKENDS` is the current target's; a unit test holds
/// the two together): libopus everywhere, vo-aacenc on Linux only (6C Decision 9), AudioToolbox
/// on macOS (6C Task 15), Media Foundation on Windows (6C Task 16).
const STATIC_AUDIO: &[(&str, VendorClass, AudioCodec, &[Os])] = &[
    ("libopus", VendorClass::Software, AudioCodec::Opus, &Os::ALL),
    (
        "vo-aacenc",
        VendorClass::Software,
        AudioCodec::Aac,
        &[Os::Linux],
    ),
    (
        "audiotoolbox",
        VendorClass::Os,
        AudioCodec::Aac,
        &[Os::MacOs],
    ),
    // Media Foundation's AAC encoder (6C Task 16): part of every Windows 11 build but an N
    // edition without the Media Feature Pack, which a planned export then finds at encode
    // (`CODEC_UNAVAILABLE` with the `mediaFeaturePack` fix); the capability answer knows.
    (
        "mediafoundation",
        VendorClass::Os,
        AudioCodec::Aac,
        &[Os::Windows],
    ),
];

/// [`encoders_for`] an export.
pub fn encoders(t: &FormatTemplate, caps: &CapsView, os: Os) -> Result<ExportEncoders, CoreError> {
    encoders_for(t, caps, os, EncodePurpose::Export)
}

/// The encoders for `t` under `purpose` (`Export` or `QaRender`: a QA render follows export so
/// the QA gate checks the encoder that ships, spec §6.2).
pub fn encoders_for(
    t: &FormatTemplate,
    caps: &CapsView,
    os: Os,
    purpose: EncodePurpose,
) -> Result<ExportEncoders, CoreError> {
    debug_assert!(
        matches!(purpose, EncodePurpose::Export | EncodePurpose::QaRender),
        "the export choice is for Export or QaRender, not {purpose:?}"
    );
    let video = video(t, caps, os, purpose);
    let audio = audio(t.audio.codec, t.audio.bitrate, caps, os, purpose);
    match (video, audio) {
        (Ok(video), Ok(audio)) => Ok(ExportEncoders { video, audio }),
        (v, a) => Err(refusal(
            t,
            [v.err(), a.err()].into_iter().flatten().collect(),
        )),
    }
}

/// One codec no allowed encoder produces here.
struct Missing {
    item: Value,
    fixes: Vec<String>,
    offer: bool,
}

impl Missing {
    fn new(
        codec: Value,
        profile: Option<Profile>,
        reason: &str,
        guidance: Vec<(GuidanceCode, Option<Batch>, String)>,
    ) -> Missing {
        let mut item = json!({ "codec": codec, "direction": "encode", "reason": reason });
        if let Some(p) = profile {
            item["profile"] = json!(p);
        }
        item["guidance"] = json!(guidance.iter().map(|g| g.0).collect::<Vec<_>>());
        if let Some(b) = guidance.iter().find_map(|g| g.1) {
            item["batch"] = json!(b);
        }
        let offer = guidance.iter().any(|g| g.0 == GuidanceCode::CodecPlugin);
        Missing {
            item,
            fixes: guidance.into_iter().map(|g| g.2).collect(),
            offer,
        }
    }
}

fn refusal(t: &FormatTemplate, missing: Vec<Missing>) -> CoreError {
    let codecs: Vec<String> = missing
        .iter()
        .map(|m| m.item["codec"].as_str().unwrap_or("?").to_string())
        .collect();
    let offer = missing.iter().any(|m| m.offer);
    let mut fixes: Vec<String> = Vec::new();
    for f in missing.iter().flat_map(|m| m.fixes.iter()) {
        if !fixes.contains(f) {
            fixes.push(f.clone());
        }
    }
    if offer {
        fixes.push("or export with `av1-web` (AV1 + Opus, produced on every machine)".into());
    }
    let mut details = json!({
        "reason": "encoder",
        "template": t.name,
        "missing": missing.iter().map(|m| m.item.clone()).collect::<Vec<_>>(),
    });
    if offer {
        details["offer"] = json!("av1-web");
    }
    let e = CoreError::new(
        "EXPORT_TEMPLATE_UNSUPPORTED",
        format!(
            "{} cannot be exported on this machine: no allowed encoder for {}",
            t.name,
            codecs.join(" and ")
        ),
    )
    .with_details(details);
    if fixes.is_empty() {
        e
    } else {
        e.with_fix(fixes.join("; "))
    }
}

fn reason_name(r: PolicyReason) -> &'static str {
    match r {
        PolicyReason::GpuForDistributed => "gpuForDistributed",
        PolicyReason::HevcBuiltIn => "hevcBuiltIn",
    }
}

const PLUGIN_FIX: &str = "install the codec plugin";

fn video(
    t: &FormatTemplate,
    caps: &CapsView,
    os: Os,
    purpose: EncodePurpose,
) -> Result<VideoEncoders, Missing> {
    let codec = t.video.codec;
    // (backend, class, hw), as listed; the policy filters below.
    let (listed, mut guidance): (Vec<(String, VendorClass, bool)>, Vec<_>) = match caps {
        CapsView::V2(c) => {
            let mut listed: Vec<(String, VendorClass, bool)> = Vec::new();
            let mut guidance = Vec::new();
            for r in export_rows(c, codec, t.video.profile) {
                let encoders = (r.backends.iter())
                    .filter(|b| b.direction == Direction::Encode && r.encode != CapLevel::None);
                for b in encoders {
                    if !listed.iter().any(|(name, _, _)| *name == b.name) {
                        listed.push((b.name.clone(), b.class, b.hw));
                    }
                }
                for line in encode_lines(&r.guidance) {
                    if !guidance.contains(&line) {
                        guidance.push(line);
                    }
                }
            }
            (listed, guidance)
        }
        CapsView::Static => (
            BACKENDS
                .iter()
                .filter(|b| b.serves_without_answer(os, Direction::Encode, codec))
                .map(|b| (b.name.to_string(), b.class, false))
                .collect(),
            vec![],
        ),
    };
    let mut refused = None;
    let candidates: Vec<Candidate> = listed
        .into_iter()
        .filter(
            |(_, class, _)| match encoder_allowed(*class, codec, purpose) {
                Ok(()) => true,
                Err(r) => {
                    refused.get_or_insert(r.reason);
                    false
                }
            },
        )
        .map(|(backend, class, hw)| Candidate { backend, class, hw })
        .collect();
    if !candidates.is_empty() {
        return Ok(VideoEncoders {
            codec,
            profile: t.video.profile,
            level: None,
            candidates,
        });
    }
    let reason = match (refused, codec) {
        (Some(r), _) => reason_name(r),
        (None, VideoCodec::Hevc) => "hevcBuiltIn",
        (None, _) => "noEncoder",
    };
    if matches!(codec, VideoCodec::H264 | VideoCodec::Hevc)
        && !guidance.iter().any(|g| g.0 == GuidanceCode::CodecPlugin)
    {
        let name = if codec == VideoCodec::H264 {
            "H.264"
        } else {
            "HEVC"
        };
        guidance.push((
            GuidanceCode::CodecPlugin,
            None,
            format!("{PLUGIN_FIX} for {name} encoding"),
        ));
    }
    Err(Missing::new(
        json!(codec),
        Some(t.video.profile),
        reason,
        guidance,
    ))
}

fn audio(
    codec: AudioCodec,
    bitrate: u32,
    caps: &CapsView,
    os: Os,
    purpose: EncodePurpose,
) -> Result<AudioEncoders, Missing> {
    let row = match caps {
        // The codec's base row (AAC: AAC-LC), not a profile's (HE-AAC is never encoded).
        CapsView::V2(c) => c
            .audio
            .iter()
            .find(|r| r.codec == codec && r.profile.is_none()),
        CapsView::Static => None,
    };
    let (listed, guidance): (Vec<(String, VendorClass, bool)>, Vec<_>) = match row {
        Some(r) => (
            r.backends
                .iter()
                .filter(|b| b.direction == Direction::Encode && r.encode != CapLevel::None)
                .map(|b| (b.name.clone(), b.class, b.hw))
                .collect(),
            encode_lines(&r.guidance).collect(),
        ),
        None => {
            let listed: Vec<_> = STATIC_AUDIO
                .iter()
                .filter(|(_, _, c, oses)| *c == codec && oses.contains(&os))
                .map(|(name, class, _, _)| (name.to_string(), *class, false))
                .collect();
            // Every OS has a static AAC-LC encoder now (6C Tasks 14–16): nothing owed.
            (listed, vec![])
        }
    };
    // A backend that does not take the template's bitrate (Media Foundation's AAC set).
    let (listed, off_rate): (Vec<_>, Vec<_>) = (listed.into_iter())
        .partition(|(name, _, _)| crate::backend_audio::encodes_at(name, codec, bitrate));
    if listed.is_empty()
        && let Some((name, _, _)) = off_rate.first()
    {
        let kbps: Vec<String> = (crate::backend_audio::MEDIAFOUNDATION_AAC_STEREO_BITRATES.iter())
            .map(|b| (b / 1000).to_string())
            .collect();
        let fix = format!(
            "{name} encodes AAC at {} kb/s only: use a template with one of those",
            kbps.join(", ")
        );
        let mut m = Missing::new(json!(codec), None, "bitrate", vec![]);
        m.item["bitrate"] = json!(bitrate);
        m.fixes.push(fix);
        return Err(m);
    }
    let mut refused = None;
    let candidates: Vec<Candidate> = listed
        .into_iter()
        .filter(
            |(_, class, _)| match audio_encoder_allowed(*class, codec, purpose) {
                Ok(()) => true,
                Err(r) => {
                    refused.get_or_insert(r.reason);
                    false
                }
            },
        )
        .map(|(backend, class, hw)| Candidate { backend, class, hw })
        .collect();
    if !candidates.is_empty() {
        return Ok(AudioEncoders { codec, candidates });
    }
    let reason = refused.map_or("noEncoder", reason_name);
    Err(Missing::new(json!(codec), None, reason, guidance))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The static audio table agrees with this target's `AUDIO_BACKENDS`.
    #[test]
    fn static_audio_matches_this_target() {
        let os = Os::current();
        for b in crate::backend_audio::AUDIO_BACKENDS {
            for codec in b.encode {
                assert!(
                    STATIC_AUDIO.iter().any(|(n, class, c, oses)| *n == b.name
                        && *class == b.class
                        && c == codec
                        && oses.contains(&os)),
                    "{} encodes {codec:?} on {os:?} but the static table does not say so",
                    b.name
                );
            }
        }
        for (name, class, codec, oses) in STATIC_AUDIO {
            if oses.contains(&os) {
                let b = crate::backend_audio::audio_backend(name).expect("built for this target");
                assert!(b.encode.contains(codec), "{name}");
                assert_eq!(b.class, *class, "{name}");
            }
        }
    }
}
