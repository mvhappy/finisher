//! The `media` worker family (sub-project 6 spec §3; plan 6A Tasks 11 and 13): `media.look` v1
//! and `media.capabilities` v2 (the capability probe's report, plan 6B-1 Task 8);
//! `media.probeDeep` v1 (plan 6B-1 Task 11, cold).
//!
//! - **Backends** (plan 6B-1 Task 8): every kind opens its decoders and encoders from
//!   `fin_codecs::probe::backends()` (VideoToolbox before dav1d and SVT-AV1 on macOS; the
//!   software pair on Linux and, until its Media Foundation probe lands, Windows), the set the
//!   capability report is made of, less the backends that report left out (`extra.avoid`,
//!   `backends.rs`), so a key the host plans from the report names the decoder class the
//!   worker opens and no job opens a decoder or encoder the probe dropped.
//!
//! - **Inputs** come from the job directory only (`start.files`, opened with `fin-shm`'s
//!   no-follow [`checked_open`](fin_shm::checked_open) below the [`JobDir`](fin_shm::JobDir)),
//!   and originals and font asset files through `fin-library`'s no-follow opener, checked
//!   against the size and mtime the manifest recorded. The clippy `disallowed-methods` gate
//!   (`clippy.toml`) keeps every other path-based read out of this crate.
//! - **Warm reuse** (spec §3.2 item 1, cp §6.3): the GPU device and compiled pipelines, the
//!   open sources (keyed by fingerprint, path, size and mtime: plan 6A Decision 6) and the
//!   measurer's font systems (keyed by the faces' SHA-256) live across the jobs of one warm
//!   worker. They are caches keyed by content: a reused worker writes the same bytes as a
//!   fresh one. Between jobs nothing under the job directory stays open.
//! - **Workers never start processes** (spec §2.9); `tests/media_look.rs` checks it.
//! - `fin-workers media --replay <jobdir>` runs a job directory without a host (`replay.rs`).
//! - `media.proxy` v1 (plan 6B-1 Task 14, cold): a proxy into `out/<key>/` (`proxy.rs`, the
//!   GPU scale in `scale.rs`, the encoder and muxer in `encode_pipeline.rs`).
//! - `media.thumbs` v1 (plan 6B-1 Task 15, cold): thumbnails and filmstrips into `out/<key>/`
//!   (`thumbs.rs`, the frames' source in `thumbs_source.rs`, upright pixels in `pixels.rs`).
//! - `media.frames` v1 (plan 6B-2 Task 16, cold): an analysis frame feed of an original into
//!   `out/<key>/` (`frames.rs`, the GPU pass `Compositor::scale_feed`).
//! - `media.pcm` v1 (plan 6C Task 18, cold): a `pcm48` or `pcm16m` feed into `out/<key>/`
//!   (`pcm.rs`; decoded audio meets `fin-audio` only in `audio_src.rs`).
//! - `media.waveform` v1 (plan 6C Task 19, cold): the `wave` peaks of an asset into `out/<key>/`
//!   (`wave.rs`), from its `pcm48` entry or the decode.
//! - `media.listen` v1 (plan 6C Task 21, cold): loudness, peaks, clipping and silences of a
//!   range per track and for the mix (`listen.rs`), from `pcm48` entries or decoded originals.
//! - `media.shaderCache` v1 (sp6 §26.7 answer 8, cold): draws every compositor pipeline once on
//!   a fresh adapter, so the driver's shader cache `finisherd` points at `out/` fills
//!   (`shader_cache.rs`).
//! - `media.render` v1 (6E Tasks 9–12, cold): an export or QA render into `out/<outName>`
//!   (`render.rs`): the audio mixed twice and encoded (`render_audio.rs`), the frames from the
//!   originals only through [`SourceMode::Render`](sources::SourceMode) (`render_video.rs`),
//!   encoded and muxed on two threads (`render_pipeline.rs`, `render_encode.rs`), the file
//!   verified (`render_verify.rs`) and answered as the export report. `media.testRenderVideo`
//!   (`render_probe.rs`, `test-hooks` builds only, never listed by `hello`) runs the frames
//!   alone for `tests/media_render_video.rs`; `test_faults.rs` (`test-hooks` only) injects a
//!   render's faults.
//! - `media.svgCheck` v2 (6D Decisions 13 and 29, cold and single-use): an SVG converted and drawn once
//!   at its largest raster under the host's time and memory limits, so a look may draw it
//!   (`svg_check.rs`; the conversion is `svgs::draw`, the look's own).
//! - `media.probe` v1 (readiness audit MEDIAIO-2 part 2, cold and single-use): the shallow probe
//!   of a file whose tables are over `finisherd`'s in-process limit, under an address-space
//!   limit and the worker's sample limit (`media_probe.rs`); `media.exportCheck` v1 (#778), its
//!   sibling, checks an export over that limit against its report at the same worker limit
//!   (`media_probe::run_export_check`).
//! - `media.templateCheck` v2 (6D Decisions 17, 27 and 29, cold and single-use): a Lottie template
//!   loaded by thorvg and four frames drawn at 256 px under the same limits, before `asset.probe`
//!   or a client's commit accepts it (`template_check.rs`); `media.templateSizeCheck` v1 (#238)
//!   draws it at a size class a look meets first (`template_check::run_sized`).
//! - `media.encoderQuality` v1 (6E Task 30, cold): the per-machine quality check of each
//!   hardware video encoder the probe lists (`encoder_quality.rs`), whose answer `finisherd`
//!   keeps in its server data for the export's encoder choice.
//! - `media.matteEncode` v1 (6D Task 17, cold and single-use): a producer's alpha chunks encoded
//!   as a full-range luma AV1 at the source's sample table (`matte_encode.rs`); test-hooks
//!   builds add `media.testMatteProducer`, the producer that writes such chunks
//!   (`test_family/matte_producer.rs`).
//! - `media.previewFrames` v1 (6F Task 19, warm): the look pipeline at a preview size, each frame a
//!   lossless WebP in its own `preview` cache entry (`preview_frames.rs`).

use fin_codecs::ProbeResult;
use fin_codecs::probe::Report;
use fin_compositor::{Compositor, Gpu};
use fin_jobs::worker::{Family, JobCtx};
use fin_jobs::{JobError, KindVersion, Retry, StartJob};
use fin_media::jobs::BackendAvoid;
use fin_media::jobs::kinds as k;
use serde_json::Value;

#[cfg(all(test, windows))]
mod adapter_tests;
mod audio_src;
mod backends;
mod bound;
mod caps;
mod captions_src;
mod codec_plugin;
mod diag;
mod encode_pipeline;
mod encoder_quality;
#[cfg(feature = "test-hooks")]
mod escape;
mod fonts;
#[cfg(feature = "test-hooks")]
mod fp_faults;
mod frames;
mod images;
mod inputs;
mod job_sources;
mod listen;
mod look;
mod lottie_sizes;
mod lotties;
mod luts;
mod matte_encode;
mod mattes;
pub(crate) mod media_probe;
mod mix_sources;
mod mux_audio;
mod open_cache;
mod pairs;
mod pcm;
mod pictures;
mod pixels;
mod png_out;
mod preview_frames;
mod probe_deep;
mod proxy;
mod proxy_audio;
mod proxy_source;
mod render;
mod render_audio;
mod render_encode;
mod render_encoders;
mod render_level;
mod render_pipeline;
#[cfg(feature = "test-hooks")]
mod render_probe;
mod render_verify;
mod render_verify_edits;
mod render_video;
mod render_video_checks;
pub mod replay;
mod scale;
pub(crate) mod shader_cache;
mod sources;
pub(crate) mod svg_check;
mod svgs;
mod template_check;
#[cfg(feature = "test-hooks")]
pub(crate) use svg_check::limit_address_space;
#[cfg(feature = "test-hooks")]
mod test_faults;
mod thumbs;
mod thumbs_source;
mod wave;

/// The kinds `hello` lists, by their descriptors (`fin_media::jobs::kinds`);
/// `scripts/registries/media-kinds.mjs` checks that every descriptor is listed here and
/// dispatched below. The `test-hooks` probes (the escape suite's `media.testEscape`,
/// `escape.rs`, and the export frames' `media.testRenderVideo`, `render_probe.rs`) are not
/// among them: they are no fin-core kinds and no host ever submits them.
static KINDS: &[KindVersion] = &[
    KindVersion::new(k::look::NAME, k::look::VERSION),
    KindVersion::new(k::capabilities::NAME, k::capabilities::VERSION),
    KindVersion::new(k::probe_deep::NAME, k::probe_deep::VERSION),
    KindVersion::new(k::probe::NAME, k::probe::VERSION),
    KindVersion::new(k::export_check::NAME, k::export_check::VERSION),
    KindVersion::new(k::proxy::NAME, k::proxy::VERSION),
    KindVersion::new(k::thumbs::NAME, k::thumbs::VERSION),
    KindVersion::new(k::frames::NAME, k::frames::VERSION),
    KindVersion::new(k::pcm::NAME, k::pcm::VERSION),
    KindVersion::new(k::waveform::NAME, k::waveform::VERSION),
    KindVersion::new(k::listen::NAME, k::listen::VERSION),
    KindVersion::new(k::shader_cache::NAME, k::shader_cache::VERSION),
    KindVersion::new(k::svg_check::NAME, k::svg_check::VERSION),
    KindVersion::new(k::template_check::NAME, k::template_check::VERSION),
    KindVersion::new(
        k::template_size_check::NAME,
        k::template_size_check::VERSION,
    ),
    KindVersion::new(k::matte_encode::NAME, k::matte_encode::VERSION),
    #[cfg(feature = "test-hooks")]
    KindVersion::new(
        k::test_matte_producer::NAME,
        k::test_matte_producer::VERSION,
    ),
    KindVersion::new(k::render::NAME, k::render::VERSION),
    KindVersion::new(k::encoder_quality::NAME, k::encoder_quality::VERSION),
    KindVersion::new(k::preview_frames::NAME, k::preview_frames::VERSION),
];

/// The GPU state a warm worker keeps.
pub(crate) struct GpuState {
    /// Before `gpu`: what was made on a device drops before its `Gpu` (fields drop in order).
    pub compositor: Compositor,
    pub gpu: Gpu,
}

/// Everything a worker keeps between jobs.
pub(crate) struct Warm {
    pub gpu: Option<GpuState>,
    pub sources: open_cache::OpenCache,
    pub fonts: fonts::Fonts,
    /// The picture sources' own states (6D Decision 23: one per source module).
    pub pictures: pictures::States,
    /// The backends this machine has (`fin_codecs::probe::backends`, 6B-1 Task 8): what
    /// `media.capabilities` probes. Its `decoder_hangs` is the worker's record of hung decoders,
    /// shared by [`Self::backends`].
    pub probe: ProbeResult,
    /// What the job running opens from: [`Self::probe`] less its `extra.avoid` (`backends.rs`).
    pub backends: ProbeResult,
    /// The avoid set of the last job: a new one closes the open sources (opened from others).
    pub avoid: BackendAvoid,
    /// The capability probe's report, once `media.capabilities` ran on this worker.
    pub report: Option<Report>,
    /// Jobs started on this worker.
    pub jobs: u32,
    /// Stage timings since the last flush (`render.stats`; filled only with diagnostics on).
    pub render_stats: diag::RenderBook,
    /// `--replay`: outputs are never replaced (a leftover is refused).
    pub replay: bool,
    /// How each job's inputs are bound: the host's binding, or `--replay`'s job directory.
    pub binding: bound::Binding,
    /// `--replay --reference`: a look draws its frames with the CPU reference compositor over
    /// the same pictures, and opens no GPU (the e2e `layers` scenario's oracle, 6D Task 25).
    pub reference: bool,
}

impl Warm {
    /// The job's backends: [`Self::probe`] less `avoid`. A warm worker's sources opened under
    /// another avoid set are closed (their decoder may be one this job must not use).
    fn use_avoid(&mut self, avoid: BackendAvoid) {
        if avoid != self.avoid {
            self.sources.close_all();
            self.avoid = avoid;
        }
        self.backends = self
            .probe
            .avoiding(&self.avoid)
            .on_adapter(self.backends.adapter());
        self.bind_adapter();
    }

    /// Binds every decoder and encoder session the job opens to the compositor's adapter, once
    /// the worker's GPU is open (plan 6B-1 Task 6, arch §27.3: a Media Foundation decoder makes
    /// its D3D11 device on it); before that, the OS's default adapter. Sources opened on another
    /// adapter are closed (their decoder's device is there).
    pub(crate) fn bind_adapter(&mut self) {
        let want = self.gpu.as_ref().map(|g| adapter_binding(&g.gpu));
        if want != self.backends.adapter() {
            self.sources.close_all();
            // Windows: the backends themselves are the adapter's (its hardware encoder MFT), so
            // they are made again and a report probed on another adapter is dropped.
            if cfg!(windows) {
                // The worker's record of hung decoders stays (6B-2 Decision 9).
                let hangs = self.probe.decoder_hangs().clone();
                self.probe = backends::machine_on(want).with_decoder_hangs(hangs);
                self.report = None;
            }
            self.backends = self.probe.avoiding(&self.avoid).on_adapter(want);
        }
    }
}

/// The compositor's adapter as a codec session names it: PCI ids and, on Windows' D3D12, its
/// LUID.
pub(crate) fn adapter_binding(gpu: &fin_compositor::Gpu) -> fin_codecs::AdapterBinding {
    fin_codecs::AdapterBinding {
        id: gpu.adapter_id(),
        luid: gpu.luid(),
    }
}

/// The `media` family.
pub struct MediaFamily {
    warm: bool,
    state: Warm,
}

impl MediaFamily {
    pub fn new(warm: bool) -> Self {
        let probe = backends::machine();
        Self {
            warm,
            state: Warm {
                gpu: None,
                sources: open_cache::OpenCache::default(),
                fonts: fonts::Fonts::new(),
                pictures: pictures::States::default(),
                backends: probe.clone(),
                probe,
                avoid: BackendAvoid::default(),
                report: None,
                jobs: 0,
                render_stats: diag::RenderBook::default(),
                replay: false,
                binding: bound::Binding::Local,
                reference: false,
            },
        }
    }

    /// The family as `--replay` runs it: outputs are never replaced, and inputs are bound from
    /// the job directory (`bound.rs`) unless `anywhere` (`--originals-anywhere`: the directory's
    /// own `in/inputs.local.json`); with `reference`, a look draws with the CPU reference
    /// (`--reference`).
    pub fn replaying(anywhere: bool, reference: bool) -> Self {
        let mut family = Self::new(false);
        family.state.replay = true;
        family.state.reference = reference;
        if !anywhere {
            family.state.binding = bound::Binding::Replay;
        }
        family
    }
}

impl Family for MediaFamily {
    fn name(&self) -> &'static str {
        "media"
    }

    fn kinds(&self) -> &'static [KindVersion] {
        KINDS
    }

    fn warm(&self) -> bool {
        self.warm
    }

    /// A decoder hung in one of this worker's sessions (6B-2 Decision 9): the job was served by
    /// a fallback, and the worker goes rather than keep a device that may be wedged.
    fn retire_after_job(&mut self) -> bool {
        self.state.probe.decoder_hangs().any()
    }

    fn run(&mut self, job: &StartJob, ctx: &mut JobCtx<'_>) -> Result<Value, JobError> {
        self.state.jobs += 1;
        // A job reaches only its own inputs by name (#327): the last job's are dropped here.
        self.state.sources.set_inputs(bound::Inputs::default());
        // Every reader the job decodes with carries its cancel (#555): a cancel ends a wait on
        // a hardware decoder's session within 2 s rather than at the hang deadline.
        self.state
            .sources
            .set_cancel(ctx.cancel_token().cancel_flag());
        // `media.capabilities` probes the full set and opens no source: it leaves a warm look
        // worker's sources (and their avoid set) as they are.
        let avoid = backends::avoid_of(job)?;
        if job.kind != k::capabilities::NAME {
            self.state.use_avoid(avoid);
        }
        let out = match (job.kind.as_str(), job.kind_version) {
            (k::look::NAME, k::look::VERSION) => look::run(job, ctx, &mut self.state),
            (k::capabilities::NAME, k::capabilities::VERSION) => {
                caps::run(job, ctx, &mut self.state)
            }
            (k::probe_deep::NAME, k::probe_deep::VERSION) => {
                probe_deep::run(job, ctx, &mut self.state)
            }
            (k::probe::NAME, k::probe::VERSION) => {
                media_probe::run(job, ctx, &self.state, self.warm)
            }
            (k::export_check::NAME, k::export_check::VERSION) => {
                media_probe::run_export_check(job, ctx, &self.state, self.warm)
            }
            (k::proxy::NAME, k::proxy::VERSION) => proxy::run(job, ctx, &mut self.state),
            (k::thumbs::NAME, k::thumbs::VERSION) => thumbs::run(job, ctx, &mut self.state),
            (k::frames::NAME, k::frames::VERSION) => frames::run(job, ctx, &mut self.state),
            #[cfg(feature = "test-hooks")]
            (escape::KIND, 1) => escape::run(job),
            #[cfg(feature = "test-hooks")]
            (render_probe::KIND, 1) => render_probe::run(job, ctx, &mut self.state),
            (k::pcm::NAME, k::pcm::VERSION) => pcm::run(job, ctx, &mut self.state),
            (k::waveform::NAME, k::waveform::VERSION) => wave::run(job, ctx, &mut self.state),
            (k::listen::NAME, k::listen::VERSION) => listen::run(job, ctx, &mut self.state),
            (k::shader_cache::NAME, k::shader_cache::VERSION) => shader_cache::run(job),
            (k::svg_check::NAME, k::svg_check::VERSION) => svg_check::run(job, ctx, self.warm),
            (k::template_check::NAME, k::template_check::VERSION) => {
                template_check::run(job, ctx, self.warm)
            }
            (k::template_size_check::NAME, k::template_size_check::VERSION) => {
                template_check::run_sized(job, ctx, self.warm)
            }
            (k::matte_encode::NAME, k::matte_encode::VERSION) => {
                matte_encode::run(job, ctx, self.warm, &mut self.state)
            }
            #[cfg(feature = "test-hooks")]
            (k::test_matte_producer::NAME, k::test_matte_producer::VERSION) => {
                crate::test_family::matte_producer::run(job, ctx, self.warm)
            }
            (k::render::NAME, k::render::VERSION) => render::run(job, ctx, &mut self.state),
            (k::encoder_quality::NAME, k::encoder_quality::VERSION) => {
                encoder_quality::run(job, ctx, &mut self.state)
            }
            (k::preview_frames::NAME, k::preview_frames::VERSION) => {
                preview_frames::run(job, ctx, &mut self.state)
            }
            (kind, version) => Err(JobError::new(
                "JOB_KIND_UNKNOWN",
                format!("family media has no kind {kind} v{version}"),
            )),
        };
        // The timings of a failed job count too (the stages that ran).
        diag::flush(&mut self.state.render_stats, ctx);
        self.state.sources.end_job();
        out
    }
}

/// A `GPU_UNAVAILABLE` that the capability answer reports as `gpu: null`: no adapter, no device
/// on an adapter nobody pinned, or an unknown `FIN_GPU` (the machine has no usable GPU; the
/// answer still arrives, so the media pools start). A **pin** that fails is the job's error
/// instead (codex-o review of 6B-1 Task 8): missing, malformed or outside `FIN_GPU`'s backends,
/// and a pinned adapter that gave no device (retried fresh, review O1).
pub(crate) fn no_adapter(e: &JobError) -> bool {
    let reason = e.details["reason"].as_str();
    let pin_failed = matches!(
        reason,
        Some("adapterMissing" | "badAdapterPin" | "pinOutsideChoice")
    ) || (reason == Some("noDevice") && e.details["pinned"] == true);
    e.code == "GPU_UNAVAILABLE" && !pin_failed
}

/// A `CoreError` as the job's error: `GPU_DEVICE_LOST` is retried once on a fresh worker
/// (Decision 31), and so is a pinned adapter missing from every enumeration (6D: the next
/// process enumerates anew; wgpu-hal drops an adapter whose device creation failed), and a
/// pinned adapter that gave no device (review O1: no other adapter may be drawn on);
/// `GPU_OUT_OF_MEMORY` with backoff, everything else never.
pub(crate) fn job_error(e: fin_core::CoreError) -> JobError {
    let retry = match e.code.as_str() {
        "GPU_DEVICE_LOST" => Retry::Fresh,
        "GPU_UNAVAILABLE" if e.details["reason"] == "adapterMissing" => Retry::Fresh,
        "GPU_UNAVAILABLE" if e.details["reason"] == "noDevice" && e.details["pinned"] == true => {
            Retry::Fresh
        }
        "GPU_OUT_OF_MEMORY" => Retry::Backoff,
        _ => Retry::Never,
    };
    let mut details = e.details;
    if let Some(fix) = e.fix
        && let Value::Object(m) = &mut details
    {
        m.insert("fix".into(), Value::String(fix));
    }
    JobError::new(e.code, e.message)
        .with_details(details)
        .with_retry(retry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A pinned adapter missing from every enumeration is retried on a fresh worker, as a lost
    /// device is (Decision 31): the next process enumerates anew. A bad pin is not.
    #[test]
    fn a_missing_pinned_adapter_is_retried_like_a_lost_device() {
        let lost = fin_core::CoreError::new("GPU_DEVICE_LOST", "gone");
        let missing = fin_core::CoreError::new("GPU_UNAVAILABLE", "missing")
            .with_details(json!({ "reason": "adapterMissing", "wanted": "dx12:1002:7550" }));
        assert_eq!(job_error(lost).retry, Retry::Fresh);
        assert_eq!(job_error(missing).retry, Retry::Fresh);
        for reason in ["noAdapter", "badAdapterPin", "pinOutsideChoice"] {
            let e = fin_core::CoreError::new("GPU_UNAVAILABLE", "x")
                .with_details(json!({ "reason": reason }));
            assert_eq!(job_error(e).retry, Retry::Never, "{reason}");
        }
    }

    /// 6D review O1: a pinned adapter that gave no device is retried on a fresh worker (no other
    /// adapter may be drawn on); an unpinned one is not (its process chose what it could).
    #[test]
    fn a_pinned_adapter_without_a_device_is_retried_fresh() {
        let no_device = |pinned: bool| {
            fin_core::CoreError::new("GPU_UNAVAILABLE", "no device")
                .with_details(json!({ "reason": "noDevice", "pinned": pinned }))
        };
        assert_eq!(job_error(no_device(true)).retry, Retry::Fresh);
        assert_eq!(job_error(no_device(false)).retry, Retry::Never);
        let unmarked = fin_core::CoreError::new("GPU_UNAVAILABLE", "no device")
            .with_details(json!({ "reason": "noDevice" }));
        assert_eq!(job_error(unmarked).retry, Retry::Never);
    }
}
