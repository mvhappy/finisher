//! The encoders an export may open, and the check of the session that made it (OD4, 6E Tasks
//! 31 and 33; split from `render_encode.rs`, whose module docs describe them: **Hardware
//! encoders** and **Software held**).

use fin_codecs::{EncoderSession, ProbeResult};
use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::backend::{BackendEntry, VendorClass};
use fin_media::export::choose::EXPORT_HELD_BACK;
use fin_media::jobs::{QUALITY_CHECK_VERSION, QualifiedEncoder};
use serde_json::json;

/// `caps` with the encoders an export of `codec` may open (module docs): every software one,
/// and each hardware one that `qualified` lists with this worker's check version, the
/// encoder's own GPU and its environment as read now (by `env`: `fin_codecs::quality_env`,
/// tests give their own); none when `software_only`. Hardware is the plan's: a `gpu`-class
/// encoder, or one the host's chooser did not take as software (`software`, from the same probe
/// row's `hw` the preflight read); without the plan's list, the backend's own `hw()`. One the plan
/// takes as software whose own `hw()` is true is replaced by its software-held variant
/// (`EncoderBackend::software`), and dropped without one.
/// `PLAN_MISMATCH {reason: encoderQuality, backend, stale}` for a listed one whose check does not
/// match (`stale`: `checkVersion`, `adapter` or `environment`, the first that differs). A
/// hardware encoder the export choice holds back (`choose::EXPORT_HELD_BACK`, the one switch:
/// 6E Task 33; empty since Task 35) is never kept and its row never checked, whatever the plan
/// lists.
pub fn qualified_only_in(
    caps: &ProbeResult,
    codec: VideoCodec,
    qualified: &[QualifiedEncoder],
    software: Option<&[String]>,
    software_only: bool,
    env: &dyn Fn(Option<fin_codecs::AdapterBinding>) -> Option<String>,
) -> Result<ProbeResult, CoreError> {
    let plan = Plan {
        qualified,
        software,
        software_only,
    };
    qualified_holding(caps, codec, &plan, env, EXPORT_HELD_BACK)
}

/// The plan's half of [`qualified_only_in`].
pub struct Plan<'a> {
    pub qualified: &'a [QualifiedEncoder],
    pub software: Option<&'a [String]>,
    pub software_only: bool,
}

/// [`qualified_only_in`] holding back `held` (the switch's tests name their own).
pub fn qualified_holding(
    caps: &ProbeResult,
    codec: VideoCodec,
    plan: &Plan<'_>,
    env: &dyn Fn(Option<fin_codecs::AdapterBinding>) -> Option<String>,
    held: &[&str],
) -> Result<ProbeResult, CoreError> {
    let Plan {
        qualified,
        software,
        software_only,
    } = *plan;
    let hardware = |e: &dyn fin_codecs::EncoderBackend| {
        e.entry().class == VendorClass::Gpu
            || software.map_or(e.hw(), |s| !s.iter().any(|n| n == e.entry().name))
    };
    let is_held = |e: &dyn fin_codecs::EncoderBackend| held.contains(&e.entry().name);
    for e in (caps.encoders().iter()).filter(|e| hardware(e.as_ref()) && !is_held(e.as_ref())) {
        let name = e.entry().name;
        let Some(q) = qualified
            .iter()
            .find(|q| q.backend == name && q.codec == codec)
        else {
            continue;
        };
        let gpu = e.adapter().map(|a| (a.id.vendor_id, a.id.device_id));
        let checked = q.adapter.map(|a| (a.vendor_id, a.device_id));
        // The environment is read now (#285): an absent digest, the plan's or this machine's,
        // vouches for nothing.
        let stale = if q.check_version != QUALITY_CHECK_VERSION {
            Some("checkVersion")
        } else if checked != gpu {
            Some("adapter")
        } else if q.env_id.is_none() || q.env_id != env(e.adapter()) {
            Some("environment")
        } else {
            None
        };
        if let Some(stale) = stale {
            // The digests stay out of the error (it is journaled).
            return Err(CoreError::new(
                "PLAN_MISMATCH",
                format!(
                    "the export planned {name}'s quality check, which this worker cannot vouch for"
                ),
            )
            .with_details(json!({
                "reason": "encoderQuality",
                "backend": name,
                "checkVersion": q.check_version,
                "workerCheckVersion": QUALITY_CHECK_VERSION,
                "stale": stale,
            }))
            .with_fix("run `fin media caps --requalify`, then `fin render` again"));
        }
    }
    Ok(caps.mapping_encoders(|e| {
        if hardware(e.as_ref()) {
            let listed =
                (qualified.iter()).any(|q| q.backend == e.entry().name && q.codec == codec);
            return (!software_only && listed && !is_held(e.as_ref())).then(|| e.clone());
        }
        if e.hw() {
            e.software()
        } else {
            Some(e.clone())
        }
    }))
}

/// `ENCODE_FAILED {reason: unqualifiedHardware, backend}` for a session of `entry` that runs on
/// hardware when `qualified` does not list it for `codec`: a software-held backend the OS still
/// ran on hardware never makes an export (OD4). Hardware is the session's own report
/// (`reported`); one that says nothing is taken as hardware for an OS's or a GPU vendor's
/// backend, else as `hw` (the session's word, its backend's preference).
pub fn vouch(
    entry: &BackendEntry,
    (hw, reported): (bool, Option<bool>),
    qualified: &[QualifiedEncoder],
    codec: VideoCodec,
) -> Result<(), CoreError> {
    let platform = matches!(entry.class, VendorClass::Os | VendorClass::Gpu);
    let hardware = reported.unwrap_or(hw || platform);
    if !hardware || (qualified.iter()).any(|q| q.backend == entry.name && q.codec == codec) {
        return Ok(());
    }
    Err(CoreError::new(
        "ENCODE_FAILED",
        format!(
            "{} encoded on hardware this machine has not qualified for export",
            entry.name
        ),
    )
    .with_details(json!({ "backend": entry.name, "reason": "unqualifiedHardware" }))
    .with_fix("run `fin media caps --requalify`, or export with a `software` template"))
}

/// A session's hardware as [`vouch`] reads it: its word and its own report.
pub fn modes(s: &EncoderSession) -> (bool, Option<bool>) {
    (s.hw(), s.hw_reported())
}
