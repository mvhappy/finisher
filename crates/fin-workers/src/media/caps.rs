//! `media.capabilities` v2 (plan 6B-1 Task 8; its journal event is `kv` 3 since 6D): the
//! capability probe's report (`fin_codecs::probe`: per codec, profile and bit depth what this
//! machine decodes and encodes and through which backend, with guidance for every gap; the
//! encoders that passed their test clip, with intra-only speed and session limit; those left
//! out, and the decoders it dropped), the GPU a render would use and the worker's versions and
//! confinement. A warm worker probes once and answers from what it holds, unless the report is
//! provisional (a timeout left something out, perhaps for the machine's load: it probes again
//! next time, and the answer says `provisional`); the server keeps the answer for its run,
//! asking again after a provisional one (`caps.ts`);
//! the GPU is the probe's (6D: the best of up to three enumerations, kept for the next job; one a
//! look opened without a pin is replaced). A machine with no adapter, not even a software one,
//! answers `gpu: null`; any other GPU error, a missing pinned adapter included, is the job's.

use fin_codecs::probe::{self, Report};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::RENDER_VERSION;
use fin_media::jobs::{
    CapabilitiesParams, GpuAdapter, MediaCapabilities, WorkerInfo, WorkerSandbox,
};
use serde_json::Value;

use super::diag;
use super::look::{adapter, open_gpu};
use super::pin_failure;
use super::{Warm, job_error};

/// The sandbox in force (sp6 §3.5.1, §15): `landlock` once the worker profile's Landlock phase
/// restricted this process (Linux, no seccomp yet; Windows after the AppContainer token check),
/// `worker` once the full profile did (macOS Seatbelt: files, no network, no process creation),
/// else `none` (Landlock disabled, or the profile not ready).
pub(crate) fn sandbox() -> WorkerSandbox {
    if !fin_sandbox::self_apply::applied() {
        WorkerSandbox::None
    } else if cfg!(target_os = "macos") {
        WorkerSandbox::Worker
    } else {
        WorkerSandbox::Landlock
    }
}

/// The answer of `report` with `gpu` and `sandbox` (the worker's own facts).
pub(crate) fn answer(
    report: &Report,
    gpu: Option<GpuAdapter>,
    sandbox: WorkerSandbox,
) -> MediaCapabilities {
    MediaCapabilities {
        codecs: report.codecs.clone(),
        audio: report.audio.clone(),
        encoders: report.encoders.clone(),
        excluded: report.excluded.clone(),
        dropped: report.dropped.clone(),
        // The host re-probes on it (`caps.ts`): a decoder's timeout has no `hung` exclusion.
        provisional: report.provisional,
        gpu,
        worker: WorkerInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            render_version: RENDER_VERSION,
            sandbox,
            shader_digest: Some(fin_compositor::shader_digest().to_string()),
        },
    }
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    serde_json::from_value::<CapabilitiesParams>(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    // The probe's GPU (6D): the best of up to three enumerations, the identity `finisherd`
    // pins. No adapter at all is `gpu: null`; a pin that is missing or malformed is the job's
    // error, never a null that would hide it.
    let gpu = match open_gpu(warm, true) {
        Ok(state) => Some(adapter(state.gpu.info())),
        Err(e) if e.code == "GPU_UNAVAILABLE" && !pin_failure(&e) => None,
        Err(e) => return Err(e),
    };
    // The probe runs once per worker (the server asks once per run, again after a provisional
    // answer): its encoders' test clips and session counts take a few hundred milliseconds.
    let report = kept(&mut warm.report, || probe::probe(&warm.probe));
    let result = answer(&report, gpu, sandbox());
    // Built only when diagnostics are on (journal kind v2, Task 19).
    if ctx.diagnostics() {
        let event = diag::capabilities_event(&result);
        ctx.diag(
            "media.capabilities",
            serde_json::to_value(event).expect("capabilities serialise"),
        );
    }
    serde_json::to_value(result)
        .map_err(|e| job_error(fin_core::CoreError::new("INTERNAL", e.to_string())))
}

/// The report `slot` holds, else a fresh one from `probe`, kept in `slot` unless it is
/// provisional ([`Report::provisional`]).
fn kept(slot: &mut Option<Report>, probe: impl FnOnce() -> Report) -> Report {
    if let Some(r) = slot {
        return r.clone();
    }
    let r = probe();
    if !r.provisional {
        *slot = Some(r.clone());
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_codecs::ProbeResult;
    use fin_media::jobs::{Guidance, GuidanceCode};

    #[test]
    fn a_provisional_report_is_probed_again() {
        let fresh = |provisional| {
            let mut r = probe::probe(&ProbeResult::software_only());
            r.provisional = provisional;
            r
        };
        let mut slot = None;
        let mut probes = 0;
        for _ in 0..2 {
            let r = kept(&mut slot, || {
                probes += 1;
                fresh(true)
            });
            assert!(r.provisional);
        }
        assert_eq!(probes, 2, "a provisional report is not kept");
        assert!(slot.is_none());
        for _ in 0..2 {
            kept(&mut slot, || {
                probes += 1;
                fresh(false)
            });
        }
        assert_eq!(probes, 3, "a final report is kept");
        assert!(slot.is_some());
    }

    /// The wire form of a decoder timeout's answer, as the host reads it
    /// (`apps/finisherd/test/media-pools.test.ts` feeds the same file to the host's re-probe).
    const DECODER_HUNG: &str = include_str!("../../tests/fixtures/caps-decoder-hung.json");

    #[test]
    fn a_decoder_timeout_answers_provisional() {
        use fin_codecs::testing::fake::{DecodeBehaviour, FakeDecoderBackend};
        use std::sync::Arc;
        // VideoToolbox's AV1 decoder times out on its fixture; dav1d and SVT-AV1 pass; no
        // encoder is left out. Only the answer's own flag says the answer is provisional.
        let vt = (FakeDecoderBackend::new("videotoolbox", true, &[fin_media::VideoCodec::Av1]))
            .behaving(DecodeBehaviour::Hang);
        let backends = ProbeResult::new(
            vec![vt.arc(), Arc::new(fin_codecs::av1::Dav1dBackend)],
            vec![Arc::new(fin_codecs::av1::SvtBackend)],
        );
        let report = probe::probe(&backends);
        assert!(report.provisional && report.excluded.is_empty());
        let wire = serde_json::to_value(answer(&report, None, WorkerSandbox::None)).unwrap();
        let fixture: Value = serde_json::from_str(DECODER_HUNG).unwrap();
        for key in ["provisional", "dropped", "excluded", "encoders"] {
            assert_eq!(wire.get(key), fixture.get(key), "{key}: {wire}");
        }
        // The fixture is a whole answer, as the host keeps it.
        serde_json::from_value::<MediaCapabilities>(fixture).unwrap();
    }

    #[test]
    fn the_event_holds_no_name_or_path_of_the_report() {
        use crate::media::diag::capabilities_event;
        let gpu = GpuAdapter {
            backend: "vulkan".into(),
            device_type: "Cpu".into(),
            name: "llvmpipe (/home/someone/.local/lib/libvulkan_lvp.so)".into(),
            vendor: 0x10005,
            device: 0,
            driver_major: Some(25),
            software: true,
            adapters_seen: 3,
            pick: fin_core::events::payloads::AdapterPick::Software,
            pinned: false,
            pin_source: fin_core::events::payloads::AdapterPinSource::None,
            driver_id: Some("0123456789abcdef".into()),
        };
        let report = probe::probe(&ProbeResult::software_only());
        let mut r = answer(&report, Some(gpu), WorkerSandbox::Landlock);
        // A future backend reporting its friendly name, and guidance text with a path in it.
        r.encoders[0].backend = "Intel® Quick Sync Video H.264 Encoder MFT".into();
        r.codecs[0].guidance.push(Guidance {
            code: GuidanceCode::GpuDriver,
            batch: None,
            direction: None,
            fix: "install C:\\Drivers\\gpu.inf".into(),
        });
        let text = serde_json::to_string(&capabilities_event(&r)).unwrap();
        for banned in [
            "someone",
            "llvmpipe",
            "Intel",
            "MFT",
            "Drivers",
            "install",
            env!("CARGO_PKG_VERSION"),
        ] {
            assert!(!text.contains(banned), "{banned}: {text}");
        }
        assert!(text.contains(r#""sandbox":"landlock""#), "{text}");
        assert!(text.contains(r#""code":"gpuDriver""#), "{text}");
        // How the adapter was chosen and pinned: a count, closed enums and a flag.
        assert!(
            text.contains(
                r#""adaptersSeen":3,"pick":"software","pinned":false,"pinSource":"none""#
            ),
            "{text}"
        );
    }
}
