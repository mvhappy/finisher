//! `media.probeDeep` v1 (plan 6B-1 Task 11; sub-project 6 spec §6.3): the decode-level probe of
//! one asset. The manifest (`in/manifest.json`, `fin-node`'s `prepareAssetJob`) names the asset
//! and its original; the asset's fingerprint there must be the one the job was submitted for
//! (`ASSET_CHANGED`). The original opens through `fin-library`'s no-follow opener, checked
//! against the manifest's size, mtime and file id (`ORIGINALS_MISSING {reason}`), is demuxed
//! under the default limits, and:
//!
//! - **HDR:** the sample entry's `mdcv`/`clli`/`dvcC` (`hdrSource: container`), else the
//!   H.264/HEVC SEI of the first sample (`hdrSource: sei`, `fin_container::demux::in_band_hdr`);
//! - **decode:** the first presented frame through `fin_codecs::open_decoder` with the job's
//!   backends (`Warm::backends`: the capability probe's set, VideoToolbox before dav1d on
//!   macOS, less the decoders the host's report dropped, `extra.avoid`; `backends.rs`), so it
//!   reports what the other jobs decode the asset with, not a decoder the probe found failing
//!   or hung (`fin media caps` says why one was dropped). Its backend, the backend's vendor
//!   class (`fin_media::backend`), whether it ran on hardware and the picture's size and
//!   format are reported. A codec no decoder here takes, or a bitstream the
//!   decoder refuses, is `decodable: false` with the error as `failure`: the probe itself
//!   succeeded. A container that does not parse fails the job, and so does a cancel that cut
//!   the decode short (`JOB_CANCELLED`, #555).
//!
//! Nothing is written: the result is the job's answer.

use std::io::{Read, Seek};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use fin_codecs::{DecodeThreads, FrameReader, ProbeResult};
use fin_container::{Demuxer, Limits};
use fin_core::CoreError;
use fin_core::events::payloads::RenderPhase;
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::backend::backend;
use fin_media::jobs::{FirstFrame, ProbeDeepParams, ProbeDeepResult, ProbeFailure};
use fin_media::{PixelFormat, Size};
use serde_json::{Value, json};

use super::diag::{self, RunFacts};
use super::inputs;
use super::open_cache::{WORKER_MAX_PIXELS, absent};
use super::sources::micros_since;
use super::{Warm, job_error};

fn input_invalid(message: String, details: Value) -> JobError {
    JobError::new("JOB_INPUT_INVALID", message).with_details(details)
}

fn failure(e: CoreError) -> ProbeFailure {
    ProbeFailure {
        code: e.code,
        message: e.message,
        details: e.details,
    }
}

/// The first frame's decode: its backend, whether it ran on hardware, its size and format.
type FirstDecode = (&'static str, bool, Size, PixelFormat);

/// The first presented frame of `src` through `backends`, under the job's `cancel`
/// (`OpenCache::cancel`, #555): a decode that failed is the probe's answer (inside), a cancel
/// that cut it short is the job's error (outside), never an asset that does not decode.
fn first_frame<R: Read + Seek>(
    src: R,
    limits: &Limits,
    backends: &ProbeResult,
    cancel: Arc<AtomicBool>,
) -> Result<Result<FirstDecode, CoreError>, JobError> {
    let decoded = FrameReader::open_with_limit(
        src,
        limits,
        backends,
        DecodeThreads::default(),
        WORKER_MAX_PIXELS,
    )
    .and_then(|mut reader| {
        reader.set_cancel(cancel);
        let name = reader.backend().0;
        let frame = reader.frame(0)?;
        Ok((name, frame.hw, frame.size, frame.format))
    });
    match decoded {
        Err(e) if e.code == "JOB_CANCELLED" => Err(JobError::cancelled()),
        d => Ok(d),
    }
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let p: ProbeDeepParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    let dir = inputs::job_dir(ctx)?;
    let manifest = super::bound::manifest_and_inputs(ctx, &dir, warm)?;
    let asset = manifest.asset(&p.asset).ok_or_else(|| {
        input_invalid(
            format!("the manifest does not name asset {}", p.asset),
            json!({ "file": "in/manifest.json", "asset": p.asset }),
        )
    })?;
    if asset.fingerprint != p.fingerprint {
        return Err(JobError::new(
            "ASSET_CHANGED",
            format!(
                "asset {} is not the content the probe was asked for",
                p.asset
            ),
        )
        .with_details(json!({ "asset": p.asset, "reason": "fingerprint" })));
    }
    let missing = |reason: &str, message: String| {
        JobError::new("ORIGINALS_MISSING", message)
            .with_details(json!({ "asset": p.asset, "reason": reason }))
    };
    let original = warm.sources.inputs().file(&asset.input).map_err(|why| {
        let (message, details) = absent(&asset.asset, why);
        JobError::new("ORIGINALS_MISSING", message).with_details(details)
    })?;
    let file = original.open().map_err(|r| missing(r.reason, r.message))?;
    let decode_handle = file
        .try_clone()
        .map_err(|e| job_error(CoreError::new("IO_ERROR", e.to_string())))?;

    let limits = Limits::default();
    let mut demux = Demuxer::open(file, &limits).map_err(job_error)?;
    let info = demux.info().video.clone().ok_or_else(|| {
        job_error(
            CoreError::new("NOT_FOUND", "the file has no video track")
                .with_details(json!({ "kind": "videoTrack", "asset": p.asset })),
        )
    })?;
    // In-band SEI fills what the boxes lack; a sample that cannot be read is no SEI (damaged
    // metadata is no reason to fail a probe; the decode below reports the sample itself).
    let (hdr, hdr_source) = fin_media::jobs::merge_hdr(info.hdr, || {
        fin_container::demux::in_band_hdr(&mut demux).ok().flatten()
    });
    drop(demux);
    if ctx.cancelled().is_some() {
        return Err(JobError::cancelled());
    }

    let mut result = ProbeDeepResult {
        asset: p.asset.clone(),
        fingerprint: p.fingerprint.clone(),
        codec: info.codec,
        decodable: false,
        backend: None,
        class: None,
        hw: None,
        hdr,
        hdr_source,
        first_frame: None,
        failure: None,
        media: None,
    };
    let started = std::time::Instant::now();
    let decoded = first_frame(
        decode_handle,
        &limits,
        &warm.backends,
        warm.sources.cancel(),
    )?;
    let decode_micros = micros_since(started);
    if ctx.diagnostics() {
        // 6B-1 Task 19: the first frame's decode (opening the decoder included) is the probe's
        // one stage; a probe that decoded nothing says `none`.
        let facts = match &decoded {
            Ok((name, hw, size, _)) => {
                warm.render_stats
                    .record(RenderPhase::Decode, name, decode_micros);
                RunFacts {
                    decode: Some((info.codec, name)),
                    hw: *hw,
                    largest: Some((size.width, size.height)),
                    frames: 1,
                    rt_factor_milli: 0,
                }
            }
            Err(_) => RunFacts::default(),
        };
        result.media = Some(diag::run_media(&facts));
    }
    match decoded {
        Ok((name, hw, size, format)) => {
            result.decodable = true;
            result.backend = Some(name.to_string());
            result.class = backend(name).map(|b| b.class);
            result.hw = Some(hw);
            result.first_frame = Some(FirstFrame {
                width: size.width,
                height: size.height,
                format,
            });
        }
        Err(e) => result.failure = Some(failure(e)),
    }
    serde_json::to_value(result).map_err(|e| job_error(CoreError::new("INTERNAL", e.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_codecs::DecoderBackend;
    use fin_codecs::fixture::{ClipSpec, pattern_clip};
    use fin_codecs::testing::fake::{DecodeBehaviour, FakeDecoderBackend};
    use std::io::Cursor;
    use std::sync::atomic::Ordering;

    /// A fake `d3d11va` (the decoder that opens in a session and reads the job's cancel) of
    /// `behaviour`, alone.
    fn session(behaviour: DecodeBehaviour) -> ProbeResult {
        let hw = FakeDecoderBackend::new("d3d11va", true, &[fin_media::VideoCodec::Av1])
            .behaving(behaviour)
            .arc();
        ProbeResult::new(vec![hw as Arc<dyn DecoderBackend>], Vec::new())
    }

    fn clip() -> Cursor<Vec<u8>> {
        Cursor::new(pattern_clip(&ClipSpec::default()).unwrap())
    }

    /// #555: a cancel that ends the wait on a stuck session is the job's `JOB_CANCELLED`, not
    /// a `decodable: false` answer the host would record for the asset.
    #[test]
    fn a_cancel_is_the_jobs_error_not_the_assets() {
        let cancel = Arc::new(AtomicBool::new(true));
        let e = first_frame(
            clip(),
            &Limits::default(),
            &session(DecodeBehaviour::Hang),
            cancel,
        )
        .unwrap_err();
        assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    }

    /// A decoder that fails is still the probe's answer.
    #[test]
    fn a_failed_decode_is_the_probes_answer() {
        let cancel = Arc::new(AtomicBool::new(false));
        let r = first_frame(
            clip(),
            &Limits::default(),
            &session(DecodeBehaviour::Corrupt),
            cancel,
        );
        let e = r.expect("not the job's error").unwrap_err();
        assert_ne!(e.code, "JOB_CANCELLED");
        let cancel = Arc::new(AtomicBool::new(false));
        let ok = first_frame(
            clip(),
            &Limits::default(),
            &session(DecodeBehaviour::Correct),
            cancel.clone(),
        );
        assert!(ok.unwrap().is_ok());
        assert!(!cancel.load(Ordering::SeqCst));
    }
}
