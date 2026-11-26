//! `media.matteEncode` v1 (6D Task 17, Decision 22; spec §11.3): a matte producer's alpha
//! frames, copied by the host into `in/alpha-NNNNNN.bin` chunks, encoded as `out/matte.mp4` at
//! the source's sample table (`in/table.bin`).
//!
//! - **Cold and single-use:** the chunks are another process's bytes (a producer's, a plugin's
//!   in sub-project 8), so a worker started for this kind serves this one job and exits (a warm
//!   worker refuses it, as `media.svgCheck`); the host's memory rule and time limit apply.
//! - **Chunks one at a time** ([`Chunks`]): each is read through `fin-shm`'s checked open (no
//!   link, a regular file with one link, at most the size its header must give) into one
//!   buffer, which the next chunk replaces, so memory is bounded by one chunk (at most 256 MiB)
//!   whatever the frame count. Its header must be the one the shape gives
//!   (`fin_media::jobs::chunk_header`: `JOB_INPUT_INVALID {file, reason: header}`), and its
//!   size exactly the header's: shorter is `SHM_REFUSED {file, reason: truncated}`, longer
//!   `SHM_REFUSED {reason: overCap}`, missing `SHM_REFUSED {reason: missing}`.
//! - **The table** may not present fewer frames than the chunks hold (`JOB_INPUT_INVALID
//!   {reason: framesOverSource}`); fewer alpha frames than the source's cover its first frames.
//! - **Frames** are 8-bit 4:2:0 with the alpha as luma (full range) and chroma 128, encoded by
//!   [`encode_pipeline`] under `EncodePurpose::Matte` (AV1, SVT-AV1 preset 6, CRF 12, a keyframe
//!   about every second; the policy refuses a `gpu` encoder: `CODEC_UNAVAILABLE {reason:
//!   gpuForDistributed}` when nothing else encodes AV1) and muxed by `fin-container` with frame
//!   `i` at the table's frame `i` (VFR kept; a first frame after 0 is an empty edit).
//! - Progress every 1 % of frames; cancel between frames and in the encoder's waits (#113).

use fin_codecs::{EncoderConfig, Gop, RateControl, RawFrame};
use fin_core::{CoreError, Rational};
use fin_jobs::worker::JobCtx;
use fin_jobs::{JobError, ProgressUnit, StartJob};
use fin_media::backend::EncodePurpose;
use fin_media::colour::Range;
use fin_media::jobs::{
    ALPHA_HEADER_BYTES, AlphaChunkHeader, MATTE_CRF, MATTE_OUTPUT, MATTE_PRESET, MATTE_TABLE_INPUT,
    MatteEncodeParams, MatteEncodeResult, chunk_frames, chunk_header,
};
use fin_media::{ColourTags, SampleTable, Size, VideoCodec, table_bin};
use fin_shm::JobDir;
use serde_json::{Value, json};

use super::encode_pipeline::{self, Frames, Track};
use super::{Warm, inputs, job_error};

/// The largest `in/table.bin` read (1.7 million frames).
const TABLE_CAP: u64 = 64 << 20;

/// What a matte's stream is tagged: BT.709, **full range** (luma is the alpha's own codes).
pub const MATTE_COLOUR: ColourTags = ColourTags {
    range: Range::Full,
    ..ColourTags::BT709
};

pub fn run(
    job: &StartJob,
    ctx: &mut JobCtx<'_>,
    warm_worker: bool,
    warm: &mut Warm,
) -> Result<Value, JobError> {
    if warm_worker {
        return Err(JobError::new(
            "JOB_KIND_UNKNOWN",
            "media.matteEncode runs only in a cold, single-use worker",
        ));
    }
    let p: MatteEncodeParams = serde_json::from_value(job.params.clone())
        .map_err(|e| JobError::new("JOB_PARAMS_INVALID", format!("params: {e}")))?;
    p.check().map_err(job_error)?;
    let dir = inputs::job_dir(ctx)?;
    inputs::out_dir(ctx, &dir)?;
    let table = read_table(ctx, &dir)?;
    if p.frames as usize > table.len() {
        return Err(JobError::new(
            "JOB_INPUT_INVALID",
            format!(
                "{} alpha frames for a source of {} frames",
                p.frames,
                table.len()
            ),
        )
        .with_details(json!({
            "file": MATTE_TABLE_INPUT, "reason": "framesOverSource",
            "frames": p.frames, "sourceFrames": table.len(),
        })));
    }
    let cfg = matte_config(p.size(), nominal_rate(&table));
    let track = Track {
        timescale: table.timescale(),
        tick: 0,
        colour: MATTE_COLOUR,
        table: Some(&table),
    };
    let names = p.chunk_names();
    let mut src = Source {
        chunks: Chunks::new(p.size(), p.frames),
        names: &names,
        ctx,
        dir: &dir,
        frames: u64::from(p.frames),
        step: (u64::from(p.frames) / 100).max(1),
    };
    let caps = warm.probe.clone();
    let encoded = encode_pipeline::encode(&caps, &cfg, &track, u64::from(p.frames), &mut src)
        .map_err(job_error)?;
    let result = MatteEncodeResult {
        frames: p.frames,
        width: p.width,
        height: p.height,
        codec: VideoCodec::Av1,
        backend: encoded.entry.name.to_string(),
    };
    serde_json::to_value(result).map_err(|e| JobError::new("INTERNAL", e.to_string()))
}

/// The encode of a matte of `size` at about `rate` frames a second (module docs).
pub(super) fn matte_config(size: Size, rate: Rational) -> EncoderConfig {
    let per_second = (rate.num() + rate.den() - 1) / rate.den().max(1);
    EncoderConfig {
        codec: VideoCodec::Av1,
        profile: None,
        size,
        rate,
        gop: Gop {
            key_every_frames: per_second.clamp(1, 240) as u32,
            closed: true,
            intra_only: false,
            b_frames: false,
        },
        rc: RateControl::Crf(MATTE_CRF),
        purpose: EncodePurpose::Matte,
        adapter: None,
        preset: Some(MATTE_PRESET),
        // A matte need not be bit-reproducible: SVT-AV1 may use several threads.
        threads: std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) as u32,
        colour: MATTE_COLOUR,
    }
}

/// The table's average rate (frames over its span), in terms an encoder takes; 30 fps for a
/// table whose span is not positive.
pub(super) fn nominal_rate(table: &SampleTable) -> Rational {
    let frames = table.frames();
    let span = table.end_ticks() - frames[0].pts;
    let n = frames.len() as i64 * i64::from(table.timescale());
    if span <= 0 {
        return Rational::from_int(30);
    }
    let r = Rational::new(n, span).unwrap_or_else(|_| Rational::from_int(30));
    if r.num() <= 1 << 30 && r.den() <= 1 << 30 {
        return r;
    }
    let milli = (i128::from(n) * 1000 / i128::from(span)).clamp(1, 1 << 30) as i64;
    Rational::new(milli, 1000).unwrap_or_else(|_| Rational::from_int(30))
}

fn read_table(ctx: &JobCtx<'_>, dir: &JobDir) -> Result<SampleTable, JobError> {
    let bytes = inputs::read_bytes(ctx, dir, MATTE_TABLE_INPUT, TABLE_CAP)?;
    table_bin::decode(&bytes).map_err(|e| {
        JobError::new(
            "JOB_INPUT_INVALID",
            format!("{MATTE_TABLE_INPUT}: {}", e.message),
        )
        .with_details(json!({ "file": MATTE_TABLE_INPUT, "reason": "table" }))
    })
}

/// The chunk being read: the frames of one chunk at a time (module docs).
pub(super) struct Chunks {
    size: Size,
    frames: u32,
    per: u32,
    /// The chunk held: its index and bytes (header included).
    current: Option<(u32, Vec<u8>)>,
    /// The most chunk bytes held at once, the chunk just read included (tests).
    #[cfg(test)]
    pub peak: usize,
}

impl Chunks {
    pub fn new(size: Size, frames: u32) -> Chunks {
        Chunks {
            size,
            frames,
            per: chunk_frames(size),
            current: None,
            #[cfg(test)]
            peak: 0,
        }
    }

    /// Frame `i`'s alpha; `read(k, cap)` reads chunk `k`'s file of at most `cap` bytes (the
    /// checked open's refusals are its own).
    pub fn frame(
        &mut self,
        i: u32,
        read: &mut dyn FnMut(u32, u64) -> Result<Vec<u8>, CoreError>,
        name: &dyn Fn(u32) -> String,
    ) -> Result<&[u8], CoreError> {
        let k = i / self.per;
        if self.current.as_ref().is_none_or(|(at, _)| *at != k) {
            // The old chunk goes first: one chunk in memory, never two.
            self.current = None;
            let want = chunk_header(k, self.frames, self.size);
            let bytes = read(k, want.file_bytes())?;
            check_chunk(&bytes, &want, &name(k))?;
            #[cfg(test)]
            {
                // What is held once the new chunk is in: the old one too, had it not gone first.
                let held = self.current.as_ref().map_or(0, |(_, b)| b.len());
                self.peak = self.peak.max(held + bytes.len());
            }
            self.current = Some((k, bytes));
        }
        let (_, bytes) = self.current.as_ref().expect("loaded above");
        let frame = self.size.width as usize * self.size.height as usize;
        let at = ALPHA_HEADER_BYTES + (i - k * self.per) as usize * frame;
        Ok(&bytes[at..at + frame])
    }
}

/// `bytes` must be the whole chunk `want` describes.
fn check_chunk(bytes: &[u8], want: &AlphaChunkHeader, name: &str) -> Result<(), CoreError> {
    let header = AlphaChunkHeader::decode(bytes);
    if bytes.len() >= ALPHA_HEADER_BYTES && header != Some(*want) {
        return Err(CoreError::new(
            "JOB_INPUT_INVALID",
            format!("{name}: not the chunk of frames {}…", want.first),
        )
        .with_details(json!({
            "file": name, "reason": "header", "first": want.first, "count": want.count,
        })));
    }
    if (bytes.len() as u64) < want.file_bytes() {
        return Err(CoreError::new(
            fin_shm::SHM_REFUSED,
            format!(
                "{name}: {} bytes where its header gives {}",
                bytes.len(),
                want.file_bytes()
            ),
        )
        .with_details(json!({ "file": name, "reason": "truncated" })));
    }
    Ok(())
}

/// The frames for the encode pipeline: alpha as luma, chroma 128.
struct Source<'a, 'c> {
    chunks: Chunks,
    names: &'a [String],
    ctx: &'a mut JobCtx<'c>,
    dir: &'a JobDir,
    frames: u64,
    step: u64,
}

impl Frames for Source<'_, '_> {
    fn frame(&mut self, i: u64) -> Result<RawFrame, CoreError> {
        let (ctx, dir, names) = (&*self.ctx, self.dir, self.names);
        let mut read = |k: u32, cap: u64| {
            inputs::read_bytes(ctx, dir, &names[k as usize], cap).map_err(|e| CoreError {
                code: e.code,
                message: e.message,
                details: e.details,
                fix: None,
                class: None,
            })
        };
        let name = |k: u32| names[k as usize].clone();
        let size = self.chunks.size;
        let y = self.chunks.frame(i as u32, &mut read, &name)?.to_vec();
        let chroma = (size.width.div_ceil(2) * size.height.div_ceil(2)) as usize;
        Ok(RawFrame::i420(
            size,
            y,
            vec![128; chroma],
            vec![128; chroma],
        ))
    }

    fn cancel(&self) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        Some(self.ctx.cancel_token().cancel_flag())
    }

    fn between(&mut self, done: u64) -> Result<(), CoreError> {
        if self.ctx.cancelled().is_some() {
            return Err(CoreError::new("JOB_CANCELLED", "the matte was cancelled"));
        }
        if done.is_multiple_of(self.step) || done == self.frames {
            let mut pr = fin_jobs::Progress::new(done as f64, ProgressUnit::Frames);
            pr.total = Some(self.frames as f64);
            pr.phase = Some("encode".into());
            self.ctx.progress(pr);
        }
        Ok(())
    }

    fn output(&mut self) -> Result<std::fs::File, CoreError> {
        let path = self.dir.root.join(MATTE_OUTPUT);
        fin_shm::create_output(&path).map_err(|e| inputs::relative(self.dir, e))
    }
}

#[cfg(test)]
#[path = "matte_encode_tests.rs"]
mod tests;
