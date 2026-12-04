//! One encoder's part of the probe: a software encoder listed as it is, a hardware one's test
//! clip, intra-only clip and session count (module docs of `probe`).

use std::sync::Arc;
use std::time::Duration;

use fin_media::VideoCodec;
use fin_media::jobs::{EncoderCaps, ExclusionReason};

use super::clip;
use crate::frame::RawFrame;
use crate::hung::EncoderSession;
use crate::registry::EncoderBackend;

/// A software encoder's row: listed as it is (no clip, no speed, no limit).
pub(super) fn software_encoder(e: &Arc<dyn EncoderBackend>, codec: VideoCodec) -> EncoderCaps {
    EncoderCaps {
        backend: e.entry().name.to_string(),
        class: e.entry().class,
        codec,
        hw: false,
        intra_only: false,
        intra_fps: None,
        session_limit: None,
        adapter: e.adapter().map(|a| a.id),
        // Only a hardware encoder's check needs its environment (#285).
        env_id: None,
        // Filled by `finisherd` from its server data (6E Task 30), never here.
        export_quality: None,
    }
}

/// Frames per second of `frames` encoded in `took`, rounded down.
fn fps(frames: usize, took: Duration) -> u32 {
    let secs = took.as_secs_f64();
    if secs <= 0.0 {
        return u32::MAX;
    }
    (frames as f64 / secs).floor().min(u32::MAX as f64) as u32
}

/// The test clip, retried once while `budget` lasts when it missed its deadline or did not open
/// for a transient reason (#1018, `open_failure.rs`). A failure returned is final unless it is
/// a hang or [`clip::Failure::transient`] (the rows then say `unknown`, the report provisional).
fn test_clip(
    e: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    frames: &[RawFrame],
    (d, budget): (&clip::Deadlines, &clip::RetryBudget),
    wedged: &mut Vec<crate::hung::abandoned::Abandoned>,
) -> Result<clip::Encoded, clip::Failure> {
    let retry = || budget.retry(|t| clip::encode(e, codec, frames, false, Some(t)));
    match clip::encode(e, codec, frames, false, d.clip) {
        // Should the retry not open, the first one's wedged session may still hold the
        // encoder: still a hang.
        Err(f) if f.reason == ExclusionReason::Hung => match retry() {
            Some(Ok(c)) => {
                wedged.extend(f.wedged);
                Ok(c)
            }
            None => Err(f),
            Some(Err(r)) if r.reason == ExclusionReason::OpenFailed => Err(f),
            Some(Err(r)) => Err(r),
        },
        // A session that did not open, not for a reason that says it cannot here: perhaps the
        // machine's load. The retry's own failure stands (a definite one is final).
        Err(f) if f.transient => match retry() {
            Some(r) => r,
            None => Err(f),
        },
        r => r,
    }
}

/// The test clip, the intra-only clip and the session count of one hardware encoder, the
/// one-frame fixture its clip gives a decoder, and whether the report is unsure of it (the
/// intra-only clip hung or did not open for a transient reason, or the count opened nothing:
/// perhaps the machine's load, `Report::provisional`).
pub(super) fn test_encoder(
    e: &Arc<dyn EncoderBackend>,
    codec: VideoCodec,
    frames: &[RawFrame],
    deadlines: (&clip::Deadlines, &clip::RetryBudget),
) -> Result<(EncoderCaps, Option<Vec<u8>>, bool), clip::Failure> {
    let d = deadlines.0;
    let mut wedged = Vec::new();
    let clip = test_clip(e, codec, frames, deadlines, &mut wedged)?;
    let hw = clip.session.hw();
    let fixture = clip::mux(&clip.config, clip::CLIP_SIZE, &clip.packets[..1]);
    let mut held = vec![clip.session];
    let intra = match clip::encode(e, codec, frames, true, d.intra) {
        // A limit of one session: the clip's is closed, then intra-only opens alone.
        Err(f) if f.reason == ExclusionReason::OpenFailed => {
            held.drain(..).for_each(EncoderSession::close);
            clip::encode(e, codec, frames, true, d.intra)
        }
        r => r,
    };
    // A failed intra-only session was closed (`clip::encode`); a hung one still holds its own.
    let mut unsure = false;
    let (intra_only, intra_fps) = match intra {
        Ok(i) => {
            let every = i.packets.iter().all(|p| p.keyframe);
            held.push(i.session);
            (every, every.then(|| fps(frames.len(), i.took)))
        }
        Err(f) => {
            // A deadline miss, or a session that did not open (tried twice: once beside the
            // clip's, once alone) for a transient reason, is unsure: perhaps the machine's load
            // (#1018, owner decision 2026-12-03). A definite refusal is the encoder's answer,
            // listed without all-intra.
            unsure = f.reason == ExclusionReason::Hung || f.transient;
            wedged.extend(f.wedged);
            (false, None)
        }
    };
    // The clip's own session proves one, even when another process has taken every session
    // since (a busy machine: the intra-only clip and the count then open none, #1018); a count
    // that opened nothing is unmeasured, so the report is provisional and counted again.
    let counted = clip::count_sessions(e, codec, held, &wedged);
    let session_limit = counted.max(1);
    let caps = EncoderCaps {
        backend: e.entry().name.to_string(),
        class: e.entry().class,
        codec,
        hw,
        intra_only,
        intra_fps,
        session_limit: Some(session_limit),
        adapter: e.adapter().map(|a| a.id),
        // The driver build and OS build its quality check speaks for (#285): read here, on the
        // worker, and only as a digest.
        env_id: crate::quality_env(e.adapter()),
        // Filled by `finisherd` from its server data (6E Task 30), never here.
        export_quality: None,
    };
    Ok((caps, fixture, unsure || counted == 0))
}
