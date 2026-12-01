//! `media.capabilities` v2 (plan 6B-1 Task 8; its journal event is `kv` 4 since 6C Tasks 15 and 17): the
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
//! answers `gpu: null`, and so does an unpinned adapter that gave no device or an unknown
//! `FIN_GPU`; a failed **pin** (missing, malformed, outside `FIN_GPU`'s backends, or a pinned
//! adapter that gave no device, retried on a fresh worker, review O1) is the job's error.

use fin_codecs::probe::{self, Report};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, Progress, ProgressUnit, StartJob};
use fin_media::RENDER_VERSION;
use fin_media::backend::VendorClass;
use fin_media::jobs::{
    CapabilitiesParams, GpuAdapter, MediaCapabilities, WorkerInfo, WorkerSandbox,
};
use serde_json::Value;

use super::diag;
use super::look::{adapter, open_gpu};
use super::no_adapter;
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
            quality_check: Some(fin_media::jobs::QUALITY_CHECK_VERSION),
        },
    }
}

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    serde_json::from_value::<CapabilitiesParams>(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    // The probe's GPU (6D): the best of up to three enumerations, the identity `finisherd`
    // pins. No usable GPU is `gpu: null`; a failed pin is the job's error (`no_adapter`), never a
    // null the host would keep as final.
    let gpu = probe_gpu(warm)?;
    // The probe runs once per worker (the server asks once per run, again after a provisional
    // answer): its encoders' test clips and session counts take a few hundred milliseconds.
    // Each backend tested is progress (#1018 review B1): a probe slowed by a busy host, its
    // retries within `probe::RETRY_BUDGET`, is not ended as stalled while it still moves.
    let report = kept_live(
        &mut warm.report,
        &warm.probe,
        || {
            let mut tested = |n: u32| ctx.progress(Progress::new(n.into(), ProgressUnit::Items));
            probe::probe_with(&warm.probe, probe::Deadlines::default(), &mut tested)
        },
        fin_codecs::quality_env,
    );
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

/// The capability probe's GPU, opened (and the job's backends bound to it, `Warm::bind_adapter`:
/// on Windows `warm.probe` is remade on that adapter): the answer's `gpu`, `None` when no usable
/// GPU is here and nothing is pinned, the job's error for a failed pin. `media.encoderQuality`
/// opens it the same way before it probes, so it checks the encoders of the GPU this answer
/// names (6E Task 30).
pub(crate) fn probe_gpu(warm: &mut Warm) -> Result<Option<GpuAdapter>, JobError> {
    gpu_of(open_gpu(warm, true).map(|state| adapter(state.gpu.info())))
}

/// The answer's `gpu` from opening the probe's GPU.
fn gpu_of(opened: Result<GpuAdapter, JobError>) -> Result<Option<GpuAdapter>, JobError> {
    match opened {
        Ok(gpu) => Ok(Some(gpu)),
        Err(e) if no_adapter(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The report `slot` holds, else a fresh one from `probe`, kept in `slot` unless it is
/// provisional ([`Report::provisional`]).
pub(crate) fn kept(slot: &mut Option<Report>, probe: impl FnOnce() -> Report) -> Report {
    if let Some(r) = slot {
        return r.clone();
    }
    let r = probe();
    if !r.provisional {
        *slot = Some(r.clone());
    }
    r
}

/// [`kept`]'s report with each tested row's `envId` read now (#285): `env` of the adapter of the
/// row's backend in `backends` (none without that backend; software rows carry none). The report
/// is kept for the worker's life, the environment never is: a driver or OS update while the
/// worker is warm reaches its next answer and its next quality check.
pub(crate) fn kept_live(
    slot: &mut Option<Report>,
    backends: &fin_codecs::ProbeResult,
    probe: impl FnOnce() -> Report,
    env: impl Fn(Option<fin_codecs::AdapterBinding>) -> Option<String>,
) -> Report {
    let mut r = kept(slot, probe);
    for row in r.encoders.iter_mut() {
        // By backend name alone: a worker binds one GPU (dual-GPU design, 2026-11-20), so a
        // name names one adapter here. A worker over several GPUs must match `row.adapter` too.
        let backend = (backends.encoders().iter())
            .filter(|_| row.class != VendorClass::Software)
            .find(|e| e.entry().name == row.backend && e.encodes(row.codec, None));
        row.env_id = backend.and_then(|b| env(b.adapter()));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_codecs::ProbeResult;
    use fin_media::jobs::{Guidance, GuidanceCode};

    /// 6D review O1 through the capability handler (codex-o review of 6B-1 Task 8): a failed pin
    /// is the job's error (a pinned adapter that gave no device retried on a fresh worker), never
    /// a final answer without a GPU; no usable GPU and nothing pinned answers `gpu: null`.
    #[test]
    fn only_a_failed_pin_is_the_jobs_error() {
        use fin_jobs::Retry;
        let unavailable = |details: Value| {
            super::super::job_error(
                fin_core::CoreError::new("GPU_UNAVAILABLE", "x").with_details(details),
            )
        };
        // No usable GPU, and nothing pinned: the answer still arrives, with `gpu: null`.
        for details in [
            serde_json::json!({ "reason": "noAdapter" }),
            serde_json::json!({ "reason": "noSoftwareAdapter" }),
            serde_json::json!({ "reason": "noDevice", "pinned": false }),
            serde_json::json!({ "env": "FIN_GPU", "value": "nope", "reason": "unknownChoice" }),
        ] {
            let got = gpu_of(Err(unavailable(details.clone())));
            assert!(matches!(got, Ok(None)), "{details}");
        }
        let pinned = gpu_of(Err(unavailable(
            serde_json::json!({ "choice": "Auto", "reason": "noDevice", "pinned": true }),
        )));
        let e = pinned.expect_err("a pinned device failure is the job's");
        assert_eq!(e.details["reason"], "noDevice");
        assert_eq!(e.retry, Retry::Fresh);
        for details in [
            serde_json::json!({ "reason": "adapterMissing", "wanted": "dx12:1002:7550" }),
            serde_json::json!({ "reason": "badAdapterPin" }),
            serde_json::json!({ "reason": "pinOutsideChoice" }),
        ] {
            assert!(
                gpu_of(Err(unavailable(details.clone()))).is_err(),
                "{details}"
            );
        }
        let lost = super::super::job_error(fin_core::CoreError::new("GPU_DEVICE_LOST", "gone"));
        assert_eq!(gpu_of(Err(lost)).expect_err("lost").retry, Retry::Fresh);
    }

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

    /// #285 review: a warm worker keeps its probe report, but never its rows' `envId`: each
    /// answer reads the environment again (a driver or OS update while the worker lives
    /// reaches the next answer and the next check), from the row's backend as the worker has
    /// it now (a row without its backend has none).
    #[test]
    fn the_environment_is_read_per_answer_not_kept() {
        use fin_codecs::testing::fake::FakeEncoderBackend;
        use fin_media::VideoCodec;
        use fin_media::jobs::EncoderCaps;
        use std::cell::{Cell, RefCell};
        use std::sync::Arc;
        let row = |backend: &str, class| EncoderCaps {
            backend: backend.into(),
            class,
            codec: VideoCodec::H264,
            hw: true,
            intra_only: false,
            intra_fps: None,
            session_limit: None,
            adapter: None,
            env_id: Some("probed".into()),
            export_quality: None,
        };
        let backends = ProbeResult::new(
            Vec::<Arc<dyn fin_codecs::DecoderBackend>>::new(),
            vec![FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc()],
        );
        let probes = Cell::new(0);
        let fresh = || {
            probes.set(probes.get() + 1);
            let mut r = probe::probe(&ProbeResult::software_only());
            r.provisional = false;
            r.encoders = vec![
                row("mf-hw", VendorClass::Gpu),
                row("videotoolbox", VendorClass::Os),
                row("svt-av1", VendorClass::Software),
            ];
            r
        };
        let now = RefCell::new("before".to_string());
        let env = |_: Option<fin_codecs::AdapterBinding>| Some(now.borrow().clone());
        let mut slot = None;
        let first = kept_live(&mut slot, &backends, fresh, env);
        assert_eq!(first.encoders[0].env_id.as_deref(), Some("before"));
        // No such backend in this worker: no environment to vouch for.
        assert_eq!(first.encoders[1].env_id, None);
        // A driver update while the worker is warm.
        *now.borrow_mut() = "after".into();
        let second = kept_live(&mut slot, &backends, fresh, env);
        assert_eq!(probes.get(), 1, "the report itself is kept");
        assert_eq!(second.encoders[0].env_id.as_deref(), Some("after"));
        // Software rows carry none.
        assert_eq!(second.encoders[2].env_id, None);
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
        // The fixture's deadline and its retry's (#1018), shortened: the fake hangs for good.
        let second = std::time::Duration::from_secs(1);
        let d = probe::Deadlines {
            decode: second,
            retry: second,
            ..probe::Deadlines::default()
        };
        let report = probe::probe_within(&backends, d);
        assert!(report.provisional && report.excluded.is_empty());
        let wire = serde_json::to_value(answer(&report, None, WorkerSandbox::None)).unwrap();
        let fixture: Value = serde_json::from_str(DECODER_HUNG).unwrap();
        for key in ["provisional", "dropped", "excluded", "encoders"] {
            assert_eq!(wire.get(key), fixture.get(key), "{key}: {wire}");
        }
        // The fixture is a whole answer, as the host keeps it.
        serde_json::from_value::<MediaCapabilities>(fixture).unwrap();
    }

    /// 6B-2 Task 10: Linux's own answer (the worker's platform backends): the VP9 row decodes in
    /// software through libvpx, H.264 and HEVC decode only through the codec plugin, and no
    /// line waits on a later batch for 6B-2. Linux x86_64 and aarch64, where libvpx is built.
    #[test]
    #[cfg_attr(
        not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )),
        ignore = "the Linux answer"
    )]
    fn linux_answer_with_libvpx_serialises() {
        use serde_json::json;
        let report = probe::probe(&probe::backends());
        let wire = serde_json::to_value(answer(&report, None, WorkerSandbox::None)).unwrap();
        let rows = wire["codecs"].as_array().unwrap();
        let vp9 = rows.iter().find(|c| c["codec"] == "vp9").unwrap();
        assert_eq!(
            (&vp9["decode"], &vp9["encode"]),
            (&json!("sw"), &json!("none"))
        );
        assert_eq!(
            vp9["backends"],
            json!([{ "name": "libvpx", "class": "software", "direction": "decode", "hw": false }])
        );
        // No guidance: an empty list is left off the wire.
        assert!(vp9.get("guidance").is_none(), "{vp9}");
        for codec in ["h264", "hevc"] {
            let row = rows.iter().find(|c| c["codec"] == codec).unwrap();
            assert_eq!(row["decode"], "none", "{row}");
            let lines = row["guidance"].as_array().unwrap();
            assert!(
                lines
                    .iter()
                    .any(|g| g["code"] == "codecPlugin" && g["direction"] == "decode"),
                "{row}"
            );
        }
        let text = wire.to_string();
        assert!(
            !text.contains("laterBatch") && !text.contains("6B-2"),
            "{text}"
        );
        // The host reads it back whole.
        serde_json::from_value::<MediaCapabilities>(wire).unwrap();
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
        // A hardware row's quality environment (#285): a digest the server keys by, never
        // journaled.
        r.encoders[0].env_id = Some("feedfacecafe0123".into());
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
            "feedfacecafe0123",
            "envId",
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
