//! `media.frames` v1 (plan 6B-2 Task 16, Decisions 13–17; sub-project 6 spec §3.3, §7.2
//! `frames`): an analysis frame feed of an original, as one cache entry `out/<key>/`; cold, a
//! batch whose items are the entry's chunks (`fin_media::frames`).
//!
//! 1. **The source** is the original only (OD5, Decision 15): through the manifest and 6A's
//!    no-follow opener (`ORIGINALS_MISSING {reason}`); a proxy is never read, so the host lists
//!    none. Decoded by the planned class's first decoder (`ProbeResult::preferring`).
//! 2. **The GPU and the key** (Decisions 14, 17; review O1): the worker's own compositor's
//!    identity (`Gpu::feed_gpu`) must be the one the host keyed the feed for, else every item
//!    fails `GPU_UNAVAILABLE {reason: adapterChanged, actual}` before anything is written (the
//!    host re-keys once with `actual`). The key is then recomputed from that identity and the
//!    decoder class opened: another key is `PLAN_MISMATCH {reason: cacheKey}`. The display
//!    size the host planned from must be the source's (`reason: display`).
//! 3. **The frames** ([`fin_media::frames::sample_frames`]): the planned count for times and
//!    strides, at most it for a rate, which ends at the video's end (the chunks past the last
//!    frame are empty items: no file). Each chunk item in order: `begin`, its frames decoded,
//!    `Compositor::scale_feed` (tone-mapped, upright), `frames-<k>.bin`, then `item`
//!    (`{chunk, frames, bytes}`). A cancel is seen between items. Items a retry has no work
//!    for (`only`) keep the files an earlier attempt made.
//! 4. **The entry:** once every chunk file is there, `index.bin`, `feed.json` and `meta.json`
//!    (the source's `MediaInfo`), after the index is checked against the feed's facts and the
//!    chunk files (`fin_media::frames::check_entry`, review O3); a run that leaves chunks to
//!    make writes none of them.

use std::path::PathBuf;
use std::time::Instant;

use fin_core::CoreError;
use fin_core::events::payloads::{JobMedia, RenderPhase};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, StartJob};
use fin_media::cache::{EntryFile, EntryMeta, META_FILE};
use fin_media::frames::index_bin::{self, FeedIndexEntry};
use fin_media::frames::{
    ChunkLayout, FEED_FILE, FEED_VERSION, FeedSample, INDEX_FILE, check_entry, chunk_name,
    out_of_range, sample_frames,
};
use fin_media::jobs::{
    DecoderUsed, FeedColour, FeedGpu, FeedMeta, FramesParams, ToneMapped, frames_key,
};
use fin_media::{Size, backend::VendorClass};
use fin_shm::JobDir;
use serde_json::{Value, json};

use super::diag::{self, RunFacts};
use super::proxy::{Fail, entry_file, item, now_ms, open_asset, write_file};
use super::sources::micros_since;
use super::thumbs_source::Source;
use super::{Warm, inputs, job_error, look, scale};

pub fn run(job: &StartJob, ctx: &mut JobCtx<'_>, warm: &mut Warm) -> Result<Value, JobError> {
    let p: FramesParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.check().map_err(job_error)?;
    let todo = p.todo();
    match make(&p, &todo, ctx, warm) {
        Ok(v) => Ok(v),
        // The content (or the adapter) is at fault before any item: every item fails with it.
        Err(Fail::Item(e)) => {
            for i in &todo {
                ctx.begin(i);
                ctx.item_failed(i, e.clone());
            }
            Ok(json!({ "made": 0, "complete": false }))
        }
        Err(Fail::Job(e)) => Err(e),
    }
}

fn mismatch(reason: &str, details: Value) -> Fail {
    let mut d = json!({ "reason": reason });
    if let (Value::Object(m), Value::Object(extra)) = (&mut d, details) {
        m.extend(extra);
    }
    item(
        "PLAN_MISMATCH",
        format!("the request does not match the source this worker opened ({reason})"),
        d,
    )
}

fn gpu_error(e: JobError) -> CoreError {
    CoreError {
        code: e.code,
        message: e.message,
        details: e.details,
        fix: None,
    }
}

/// What this run needs to make the chunks.
struct Maker<'a> {
    p: &'a FramesParams,
    src: Source,
    dir: &'a JobDir,
    out: PathBuf,
    size: Size,
    samples: Vec<FeedSample>,
    layout: ChunkLayout,
    gpu: FeedGpu,
    diagnostics: bool,
    decode_hw: Option<bool>,
    gpu_api: Option<String>,
}

fn make(
    p: &FramesParams,
    todo: &[String],
    ctx: &mut JobCtx<'_>,
    warm: &mut Warm,
) -> Result<Value, Fail> {
    let dir = inputs::job_dir(ctx).map_err(Fail::Job)?;
    inputs::out_dir(ctx, &dir).map_err(Fail::Job)?;
    // The GPU before any decoder, so a platform decoder binds to the compositor's adapter.
    super::thumbs::bind_gpu(warm);
    let file = open_asset(ctx, &dir, warm, &p.source.asset, &p.source.fingerprint)?;
    let src = Source::original(file, warm, p.decoder_class)?;
    test_crash(&p.source.fingerprint);
    let actual = look::gpu(warm).map_err(gpu_error)?.gpu.feed_gpu();
    if actual != p.gpu {
        return Err(item(
            "GPU_UNAVAILABLE",
            "this worker's GPU is not the one the feed was keyed for".into(),
            json!({ "reason": "adapterChanged", "expected": p.gpu, "actual": actual }),
        ));
    }
    let key = frames_key(
        &p.source.fingerprint,
        p.max_side,
        p.format,
        &p.sample,
        p.range.as_ref(),
        &actual,
        src.decoder_class,
    );
    if key.as_str() != p.key {
        return Err(mismatch(
            "cacheKey",
            json!({ "expected": p.key, "decoderClass": src.decoder_class }),
        ));
    }
    if src.video.display != p.display {
        return Err(mismatch(
            "display",
            json!({ "expected": p.display, "found": src.video.display }),
        ));
    }
    let samples = sample_frames(&src.table, &p.sample, p.range.as_ref(), p.frames)?;
    let size = p.size()?;
    let layout = ChunkLayout::of(size, p.format, samples.len() as u32)?;
    let out = dir.output().join(key.as_str());
    fin_shm::create_output_dir(&out)
        .map_err(|e| inputs::relative_refusal(&dir, e))
        .map_err(Fail::Job)?;
    let mut m = Maker {
        p,
        src,
        dir: &dir,
        out,
        size,
        samples,
        layout,
        gpu: actual,
        diagnostics: ctx.diagnostics(),
        decode_hw: None,
        gpu_api: None,
    };
    let mut made = 0u32;
    let mut frames = 0u32;
    for id in todo {
        if ctx.cancelled().is_some() {
            return Err(Fail::Job(JobError::cancelled()));
        }
        ctx.begin(id);
        let k: u16 = id.parse().unwrap_or(u16::MAX);
        match m.chunk(k, warm) {
            Ok((n, bytes)) => {
                ctx.item(id, Some(json!({ "chunk": k, "frames": n, "bytes": bytes })));
                made += 1;
                frames += n;
                test_crash_after(&p.source.fingerprint, p.only.is_none(), made);
            }
            Err(Fail::Item(e)) => {
                ctx.item_failed(id, e);
                return Ok(m.run(made, frames, false));
            }
            Err(f) => return Err(f),
        }
    }
    // Every item is acknowledged: a failure now is the job's, never the items' again (#254).
    let complete = m.finish(warm).map_err(|f| match f {
        Fail::Item(e) => Fail::Job(e),
        f => f,
    })?;
    Ok(m.run(made, frames, complete))
}

impl Maker<'_> {
    /// The run's answer: what it made and whether the entry is complete (`media`: diagnostics).
    fn run(&self, made: u32, frames: u32, complete: bool) -> Value {
        let mut v = json!({ "made": made, "complete": complete });
        if let Some(media) = self.media(frames) {
            v["media"] = json!(media);
        }
        v
    }

    fn media(&self, frames: u32) -> Option<JobMedia> {
        let codec = self.src.video.codec;
        self.diagnostics.then(|| {
            diag::run_media(&RunFacts {
                decode: self.decode_hw.map(|_| (codec, self.src.reader.backend().0)),
                hw: self.decode_hw.unwrap_or(false),
                largest: Some((self.size.width, self.size.height)),
                frames,
                rt_factor_milli: 0,
            })
        })
    }

    /// Original frame `index` as a feed frame (upright, `p.format`, tight rows).
    fn frame(&mut self, index: usize, warm: &mut Warm) -> Result<Vec<u8>, CoreError> {
        let decoder = self.src.reader.backend().0;
        let started = Instant::now();
        let f = self.src.reader.frame(index)?;
        if self.diagnostics {
            warm.render_stats
                .record(RenderPhase::Decode, decoder, micros_since(started));
        }
        self.decode_hw.get_or_insert(f.hw);
        if let Some(t) = scale::tone_mapped(f, &self.src.ingest) {
            self.src.tone_mapped = Some(t);
        }
        let g = look::gpu(warm).map_err(gpu_error)?;
        let started = Instant::now();
        let px = g.compositor.scale_feed(
            &g.gpu,
            &scale::source_of(f, &self.src.ingest),
            self.size,
            self.p.format,
        );
        if self.diagnostics {
            let api = self.gpu_api.get_or_insert_with(|| g.gpu.info().backend);
            warm.render_stats
                .record(RenderPhase::Composite, api, micros_since(started));
        }
        px.inspect_err(|e| {
            // A device that failed is not kept for the next job.
            if e.code.starts_with("GPU_") {
                warm.gpu = None;
            }
        })
    }

    /// Chunk `k`: its frames and bytes (none past the feed's last frame).
    fn chunk(&mut self, k: u16, warm: &mut Warm) -> Result<(u32, u64), Fail> {
        let range = self.layout.chunk_range(k);
        if range.is_empty() {
            return Ok((0, 0));
        }
        let mut bytes = Vec::with_capacity(self.layout.frame_bytes as usize * range.len());
        for i in range.clone() {
            let index = self.samples[i as usize].index;
            bytes.extend_from_slice(&self.frame(index, warm)?);
        }
        write_file(self.dir, &self.out.join(chunk_name(k)), &bytes)?;
        Ok((range.len() as u32, bytes.len() as u64))
    }

    /// How the source was brought to SDR: what a decoded frame said, else (a retry that
    /// decoded nothing) the first feed frame's.
    fn tone_mapped(&mut self) -> Result<Option<ToneMapped>, CoreError> {
        if self.src.tone_mapped.is_none() && self.decode_hw.is_none() {
            let f = self.src.reader.frame(self.samples[0].index)?;
            self.src.tone_mapped = scale::tone_mapped(f, &self.src.ingest);
        }
        Ok(self.src.tone_mapped)
    }

    /// Writes `index.bin`, `feed.json` and `meta.json` when every chunk file exists.
    fn finish(&mut self, _warm: &Warm) -> Result<bool, Fail> {
        let chunks: Vec<String> = (0..self.layout.chunks).map(chunk_name).collect();
        let mut files = Vec::with_capacity(chunks.len() + 2);
        for name in &chunks {
            match self.exists(name)? {
                Some(f) => files.push(f),
                None => return Ok(false),
            }
        }
        let entries: Vec<FeedIndexEntry> = self
            .samples
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let (chunk, offset) = self.layout.place(i as u32);
                FeedIndexEntry {
                    original_index: s.index as u32,
                    pts: s.pts,
                    chunk,
                    offset,
                }
            })
            .collect();
        let meta = FeedMeta {
            version: FEED_VERSION,
            width: self.size.width as u16,
            height: self.size.height as u16,
            format: self.p.format,
            colour: FeedColour::FEED,
            frames: self.samples.len() as u32,
            chunk_frames: self.layout.per_chunk,
            out_of_range: out_of_range(self.p.frames, &self.samples),
            rotation_applied: self.src.video.rotation,
            tone_mapped: self.tone_mapped()?,
            decoder: DecoderUsed {
                backend: self.src.reader.backend().0.to_string(),
                class: self.src.decoder_class,
            },
            gpu: self.gpu.clone(),
        };
        let sizes: Vec<u64> = files.iter().map(|f| f.bytes).collect();
        check_entry(&entries, &meta, &sizes)?;
        write_file(
            self.dir,
            &self.out.join(INDEX_FILE),
            &index_bin::encode(&entries),
        )?;
        let text = serde_json::to_vec_pretty(&meta)
            .map_err(|e| CoreError::new("INTERNAL", e.to_string()))?;
        write_file(self.dir, &self.out.join(FEED_FILE), &text)?;
        for name in [INDEX_FILE, FEED_FILE] {
            files.push(entry_file(self.dir, &self.out, name)?);
        }
        self.write_meta(files, self.src.decoder_class)?;
        Ok(true)
    }

    fn write_meta(&self, files: Vec<EntryFile>, class: VendorClass) -> Result<(), Fail> {
        let input = self.p.key_input(class, &self.gpu);
        let meta = EntryMeta {
            key: self.p.key.clone(),
            fingerprint: input.fingerprint,
            recipe: input.recipe,
            recipe_version: input.recipe_version,
            params: input.params,
            render_version: input.render_version,
            decoder_class: class,
            encoder: None,
            files,
            media: Some(self.src.info.clone()),
            tone_mapped: self.src.tone_mapped,
            created_at: now_ms(),
        };
        let text = serde_json::to_vec_pretty(&meta)
            .map_err(|e| CoreError::new("INTERNAL", e.to_string()))?;
        write_file(self.dir, &self.out.join(META_FILE), &text)?;
        Ok(())
    }

    /// `out/<key>/<name>`'s size and digest when it was made (by this run or an earlier one).
    fn exists(&self, name: &str) -> Result<Option<EntryFile>, Fail> {
        match fin_shm::checked_open(&self.out.join(name), u64::MAX) {
            Ok(_) => Ok(Some(entry_file(self.dir, &self.out, name)?)),
            Err(e) if e.details.get("reason").and_then(Value::as_str) == Some("missing") => {
                Ok(None)
            }
            Err(e) => Err(Fail::Job(inputs::relative_refusal(self.dir, e))),
        }
    }
}

/// Test builds only: a fingerprint starting `test-crash-` aborts the worker when it opens the
/// source (the engine's isolation then poisons the item).
#[cfg(feature = "test-hooks")]
fn test_crash(fp: &str) {
    if fp.starts_with("test-crash-") && !fp.starts_with("test-crash-after-") {
        std::process::abort();
    }
}

#[cfg(not(feature = "test-hooks"))]
fn test_crash(_: &str) {}

/// Test builds only: `test-crash-after-<n>-…` aborts the worker once `n` items of a run that
/// makes every item are acknowledged (what a retry must not repeat).
#[cfg(feature = "test-hooks")]
fn test_crash_after(fp: &str, first_run: bool, made: u32) {
    let n = fp
        .strip_prefix("test-crash-after-")
        .and_then(|r| r.split('-').next())
        .and_then(|n| n.parse::<u32>().ok());
    if first_run && n == Some(made) {
        std::process::abort();
    }
}

#[cfg(not(feature = "test-hooks"))]
fn test_crash_after(_: &str, _: bool, _: u32) {}
