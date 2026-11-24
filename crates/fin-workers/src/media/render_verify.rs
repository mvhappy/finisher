//! An export's verification (6E plan Task 12, Decision 15; spec §9.1 item 5): after the muxer
//! finished, the worker reopens `out/<name>.mp4` and checks what it wrote.
//!
//! 1. **The bytes:** the file is read once through `fin-shm`'s no-follow opener for its size and
//!    BLAKE3 (the report's `bytes` and `blake3`, which `finisherd`'s commit checks, Decision 16),
//!    cancel checked and progress (`Bytes`) sent between 1 MiB chunks, and its top-level boxes:
//!    `ftyp` first, one `moov`, before the first `mdat`.
//! 2. **The structure**, demuxed with `fin-container`: exactly one video and one audio track and
//!    nothing else; the codecs; the coded size; `N` video frames presented (after the edit
//!    list) and `N` samples; `colr` BT.709/BT.709/BT.709, limited; the audio at 48 kHz stereo,
//!    its priming cut, and exactly the range's samples presented. **Presentation timing:** each
//!    track's `elst`, read from the boxes (`render_verify_edits.rs`) and checked exactly (the
//!    video from media time 0 with no edit before it, the audio in one edit from its priming
//!    spanning the range's samples: an empty edit delaying either track keeps every count), and
//!    video frame `n` presented at `n × tick` for one tick. Any difference is
//!    **`ENCODE_FAILED {reason: verify, what}`** (`what`: `container`, `boxes`, `tracks`,
//!    `videoCodec`, `audioCodec`, `size`, `frames`, `colr`, `audioFormat`, `editList`,
//!    `frameTiming`, `samples`, `decode`), never retried: the encoder or the muxer wrote
//!    something else than asked.
//! 3. **The first and last frames** are decoded and compared with the NV12 frames the pipeline
//!    sent (`render_pipeline::VideoOut`): PSNR over Y, U and V (`fin_media::quality::psnr_nv12`)
//!    and SSIM over the luma (`ssim_luma` on the Y plane as grey). Below T5 (PSNR 38 dB, SSIM
//!    0.97) is the **warning** `EXPORT_QUALITY_LOW {what: video, frame, psnr, ssim}`: content
//!    noisier than the template's bitrate holds, never a failure.
//! 4. **The whole audio track** is decoded (the edit list applied by `AudioReader`), counted
//!    (the range's samples exactly, else `what: samples`) and metered. Its integrated loudness
//!    minus pass 2's is `loudnessLu`; more than the encoder's A1 bound ([`a1_lu`]) off is the
//!    **warning** `EXPORT_QUALITY_LOW {what: loudness, lu}` (owner question 13 (a): A1 is a
//!    test tier, and a retry would repeat a deterministic miss). Cancel is checked and progress
//!    (`done / total` samples) sent between decoded packets, at most every 250 ms, and at the
//!    end.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use fin_audio::Stereo;
use fin_audio::loudness::Meter;
use fin_codecs::audio::{AudioLimits, AudioReader};
use fin_codecs::{DecodedFrame, FrameReader, ProbeResult};
use fin_compositor::Nv12Frame;
use fin_container::{Demuxer, Limits};
use fin_core::CoreError;
use fin_media::jobs::render::{FrameQuality, RENDER_AUDIO_RATE, ReportVerify};
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_media::{AudioCodec, ColourTags, PixelFormat, Size, VideoCodec};
use fin_shm::JobDir;
use serde_json::json;

use super::inputs;
use super::proxy_audio::Throttle;
use super::render_verify_edits::{self, Edit};

/// T5's floor for a frame (spec §13.2, owner answer 1): PSNR in dB.
pub const T5_PSNR: f64 = 38.0;
/// T5's floor for a frame: SSIM over the luma.
pub const T5_SSIM: f64 = 0.97;
/// A1's tolerance (spec §13.2): the decoded track's integrated loudness against pass 2's, LU.
pub const A1_LU: f64 = 0.1;
/// A1's tolerance for Microsoft's Media Foundation AAC encoder (owner decision, 2026-11-17).
/// On Windows 11 it decodes the band-limited programme 0.115 LU quiet at 192 kb/s, 0.105 at
/// 256 and 0.085 at 320, while tones from 8 to 18 kHz come back flat: the encoder's own
/// behaviour, not the export's gain stage, so its bound is wider and no other encoder's is.
pub const A1_LU_MEDIAFOUNDATION_AAC: f64 = 0.15;

/// A1's loudness bound for an export whose `audio` codec the encoder named `encoder` (the
/// report's `audio.encoder`) wrote: [`A1_LU_MEDIAFOUNDATION_AAC`] for Media Foundation's AAC,
/// [`A1_LU`] for every other encoder (vo-aacenc, libopus, AudioToolbox, …).
pub fn a1_lu(audio: AudioCodec, encoder: &str) -> f64 {
    match (audio, encoder) {
        (AudioCodec::Aac, "mediafoundation") => A1_LU_MEDIAFOUNDATION_AAC,
        _ => A1_LU,
    }
}

const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// What the render expects of the file it wrote.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub video: VideoCodec,
    pub audio: AudioCodec,
    /// The audio encoder's name (the report's `audio.encoder`), which sets A1's bound.
    pub encoder: &'a str,
    /// `N`.
    pub frames: u64,
    /// The template's frame.
    pub size: Size,
    /// The video track's timescale and ticks per frame.
    pub timescale: u32,
    pub tick: u32,
    /// The range's samples, presented after the priming.
    pub samples: u64,
    /// The audio encoder's priming, which the edit list cuts.
    pub priming: u32,
    /// Frames 0 and `N − 1` as sent to the encoder.
    pub first: &'a Nv12Frame,
    pub last: &'a Nv12Frame,
    /// Pass 2's integrated loudness (`None`: silence).
    pub loudness: Option<f64>,
}

/// What a verify progress report counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyUnit {
    /// Bytes of the file hashed.
    Bytes,
    /// Samples of the audio decoded.
    Samples,
}

/// Cancel and progress while the file is hashed and the audio decoded.
pub trait VerifyCtl {
    fn cancelled(&mut self) -> bool;
    /// The job's cancel for the decoder (`FrameReader::set_cancel`, #555); none by default.
    fn decoder_cancel(&self) -> Option<Arc<AtomicBool>> {
        None
    }
    /// `done` of `total` (`unit`).
    fn progress(&mut self, unit: VerifyUnit, done: u64, total: u64);
}

/// The verification's answer.
#[derive(Debug)]
pub struct Verified {
    pub report: ReportVerify,
    /// `EXPORT_QUALITY_LOW`, if any.
    pub warnings: Vec<CoreError>,
    pub bytes: u64,
    pub blake3: String,
}

/// `ENCODE_FAILED {reason: verify, what}`.
fn mismatch(what: &str, message: String, details: serde_json::Value) -> CoreError {
    let mut d = details;
    d["reason"] = json!("verify");
    d["what"] = json!(what);
    CoreError::new(
        "ENCODE_FAILED",
        format!("the export does not verify ({what}): {message}"),
    )
    .with_details(d)
}

/// `ENCODE_FAILED` for a file the checks cannot read as an MP4.
fn unreadable(what: &str, e: &CoreError) -> CoreError {
    mismatch(
        what,
        e.message.clone(),
        json!({ "code": e.code, "cause": e.details }),
    )
}

fn cancelled() -> CoreError {
    CoreError::new("JOB_CANCELLED", "the export was cancelled")
}

/// Verifies `path` (in `job`'s `out/`) against `e` (module docs).
pub fn verify(
    path: &Path,
    job: &JobDir,
    e: &Expected<'_>,
    probe: &ProbeResult,
    ctl: &mut dyn VerifyCtl,
) -> Result<Verified, CoreError> {
    let open = || fin_shm::checked_open(path, u64::MAX).map_err(|x| inputs::relative(job, x));
    let (bytes, blake3) = digest(&mut open()?, ctl)?;
    boxes(&mut open()?)?;
    let demux =
        Demuxer::open(open()?, &Limits::default()).map_err(|x| unreadable("container", &x))?;
    structure(&demux, e)?;
    edit_lists(&mut open()?, e)?;
    frame_timing(&demux, e)?;
    let mut warnings = Vec::new();
    // The checked demuxer moves into the reader: one sample table, not two (#650).
    let mut reader =
        FrameReader::from_demuxer(demux, probe).map_err(|x| unreadable("decode", &x))?;
    if let Some(cancel) = ctl.decoder_cancel() {
        reader.set_cancel(cancel);
    }
    let mut quality = |n: u64, sent: &Nv12Frame| -> Result<FrameQuality, CoreError> {
        let f = reader
            .frame(usize::try_from(n).unwrap_or(usize::MAX))
            .map_err(|x| unreadable("decode", &x))?;
        let q = compare(&nv12_of(f)?, sent)?;
        if q.psnr.is_some_and(|p| p < T5_PSNR) || q.ssim < T5_SSIM {
            warnings.push(quality_low(n, &q));
        }
        Ok(q)
    };
    let first = quality(0, e.first)?;
    let last = quality(e.frames - 1, e.last)?;
    if ctl.cancelled() {
        return Err(cancelled());
    }
    let decoded = audio(open()?, e, ctl)?;
    let loudness_lu = match (decoded, e.loudness) {
        (Some(d), Some(p)) => Some(d - p),
        _ => None,
    };
    let bound = a1_lu(e.audio, e.encoder);
    if let Some(lu) = loudness_lu.filter(|lu| lu.abs() > bound) {
        warnings.push(
            CoreError::new(
                "EXPORT_QUALITY_LOW",
                format!(
                    "the exported audio measures {lu:+.2} LU from the mix (more than {bound} LU)"
                ),
            )
            .with_details(json!({ "what": "loudness", "lu": lu })),
        );
    }
    Ok(Verified {
        report: ReportVerify {
            frames: e.frames,
            samples: e.samples,
            first,
            last,
            loudness_lu,
        },
        warnings,
        bytes,
        blake3,
    })
}

/// The file's size and BLAKE3, read in 1 MiB chunks with cancel checked before each and
/// progress (`Bytes`) sent at most every 250 ms and at the end: hashing a long export takes
/// seconds, so it neither outlasts a cancel nor trips the stall timer.
fn digest(f: &mut std::fs::File, ctl: &mut dyn VerifyCtl) -> Result<(u64, String), CoreError> {
    let total = f.metadata().map_err(|x| io("read", &x))?.len();
    let mut h = blake3::Hasher::new();
    let mut throttle = Throttle::new(PROGRESS_EVERY);
    let mut buf = vec![0u8; 1 << 20];
    let mut n = 0u64;
    loop {
        if ctl.cancelled() {
            return Err(cancelled());
        }
        if throttle.due(Instant::now()) {
            ctl.progress(VerifyUnit::Bytes, n.min(total), total);
        }
        let k = f.read(&mut buf).map_err(|x| io("read", &x))?;
        if k == 0 {
            ctl.progress(VerifyUnit::Bytes, n, n.max(total));
            return Ok((n, h.finalize().to_hex().to_string()));
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
}

/// `ticks` at `from` per second in `to` per second, halves up (the muxer's rounding).
fn rescale(ticks: u64, from: u32, to: u32) -> u64 {
    ((u128::from(ticks) * u128::from(to) + u128::from(from) / 2) / u128::from(from.max(1))) as u64
}

/// Each track's edit list exactly (module docs, step 2): the video presented from media time 0
/// with no edit before it (no `edts`, or one edit from 0 spanning the `N` frames), the audio in
/// one edit from its priming spanning exactly the range's samples. An empty edit anywhere (a
/// track started late) or any other shape is `editList`.
fn edit_lists(f: &mut std::fs::File, e: &Expected<'_>) -> Result<(), CoreError> {
    let movie = render_verify_edits::read(f).ok_or_else(|| {
        mismatch(
            "boxes",
            "the moov's track boxes cannot be read".into(),
            json!({}),
        )
    })?;
    let track = |h: &[u8; 4]| movie.tracks.iter().find(|t| &t.handler == h);
    let one = |at: i64, d: u64| Edit {
        duration: d,
        media_time: Some(at),
        rate_one: true,
    };
    let frames = e.frames.saturating_mul(u64::from(e.tick));
    let video_ok = track(b"vide").is_some_and(|t| {
        t.edits.is_empty() || t.edits == [one(0, rescale(frames, e.timescale, movie.timescale))]
    });
    let shown = rescale(e.samples, RENDER_AUDIO_RATE as u32, movie.timescale);
    let audio_ok = track(b"soun").is_some_and(|t| {
        let edit = one(i64::from(e.priming), shown);
        let closed = Edit {
            duration: 0,
            media_time: None,
            rate_one: true,
        };
        // Nothing presented: the muxer closes the edit with an empty one (ISO/IEC 14496-12).
        t.edits == [edit] || (e.samples == 0 && t.edits == [edit, closed])
    });
    if video_ok && audio_ok {
        return Ok(());
    }
    let show = |h: &[u8; 4]| track(h).map(|t| format!("{:?}", t.edits));
    Err(mismatch(
        "editList",
        format!(
            "the edit lists are video {:?}, audio {:?}; the video starts at 0 and the audio's one \
             edit starts at its priming ({}) and spans {} samples",
            show(b"vide"),
            show(b"soun"),
            e.priming,
            e.samples
        ),
        json!({
            "movieTimescale": movie.timescale,
            "video": show(b"vide"),
            "audio": show(b"soun"),
        }),
    ))
}

/// Video frame `n` is presented at `n × tick` for one tick, in the track's timescale.
fn frame_timing<R: Read + Seek>(d: &Demuxer<R>, e: &Expected<'_>) -> Result<(), CoreError> {
    let Some(v) = d.video() else {
        return Ok(()); // `structure` refused it
    };
    let table = &v.table;
    let tick = i64::from(e.tick);
    let bad = (table.timescale() != e.timescale).then_some(0).or_else(|| {
        table
            .frames()
            .iter()
            .enumerate()
            .position(|(n, f)| f.pts != n as i64 * tick || f.duration != e.tick)
    });
    let Some(n) = bad else {
        return Ok(());
    };
    let f = table.frames().get(n);
    Err(mismatch(
        "frameTiming",
        format!(
            "frame {n} is presented at {:?} for {:?} ticks of {}; {} for {} of {} was written",
            f.map(|f| f.pts),
            f.map(|f| f.duration),
            table.timescale(),
            n as i64 * tick,
            e.tick,
            e.timescale
        ),
        json!({ "frame": n, "pts": f.map(|f| f.pts), "duration": f.map(|f| f.duration),
                "timescale": table.timescale() }),
    ))
}

fn io(what: &str, e: &std::io::Error) -> CoreError {
    CoreError::new(
        "ENCODE_FAILED",
        format!("the export could not be {what} back: {e}"),
    )
    .with_details(json!({ "reason": "io", "what": "verify" }))
}

/// `ftyp` first, one `moov`, before the first `mdat` (module docs, step 1).
fn boxes(f: &mut std::fs::File) -> Result<(), CoreError> {
    let len = f.seek(SeekFrom::End(0)).map_err(|x| io("read", &x))?;
    let (mut at, mut top) = (0u64, Vec::new());
    while at + 8 <= len && top.len() < 64 {
        let mut h = [0u8; 16];
        f.seek(SeekFrom::Start(at)).map_err(|x| io("read", &x))?;
        f.read_exact(&mut h[..8]).map_err(|x| io("read", &x))?;
        let mut size = u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
        if size == 1 {
            f.read_exact(&mut h[8..]).map_err(|x| io("read", &x))?;
            size = u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]]);
        } else if size == 0 {
            size = len - at;
        }
        top.push([h[4], h[5], h[6], h[7]]);
        if size < 8 {
            break;
        }
        at += size;
    }
    let pos = |k: &[u8; 4]| top.iter().position(|b| b == k);
    let moovs = top.iter().filter(|b| *b == b"moov").count();
    let ok = top.first() == Some(b"ftyp")
        && moovs == 1
        && matches!((pos(b"moov"), pos(b"mdat")), (Some(m), Some(d)) if m < d);
    if ok {
        return Ok(());
    }
    let names: Vec<String> = top
        .iter()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect();
    Err(mismatch(
        "boxes",
        format!("the top-level boxes are {names:?}, not ftyp, moov, …, mdat"),
        json!({ "boxes": names }),
    ))
}

/// The tracks, codecs, size, counts, `colr` and the audio's edit list (module docs, step 2).
fn structure<R: Read + Seek>(d: &Demuxer<R>, e: &Expected<'_>) -> Result<(), CoreError> {
    let info = d.info();
    let (Some(v), Some(a), Some(vt), Some(at)) = (&info.video, &info.audio, d.video(), d.audio())
    else {
        return Err(mismatch(
            "tracks",
            "the file needs one video and one audio track".into(),
            json!({ "video": info.video.is_some(), "audio": info.audio.is_some() }),
        ));
    };
    if !info.ignored.is_empty() {
        return Err(mismatch(
            "tracks",
            format!("{} other tracks", info.ignored.len()),
            json!({ "ignored": info.ignored.len() }),
        ));
    }
    let want = |what: &str, ok: bool, got: serde_json::Value, want: serde_json::Value| {
        if ok {
            Ok(())
        } else {
            Err(mismatch(
                what,
                format!("{got} where {want} was written"),
                json!({ "got": got, "want": want }),
            ))
        }
    };
    want(
        "videoCodec",
        v.codec == e.video,
        json!(v.codec),
        json!(e.video),
    )?;
    want(
        "audioCodec",
        a.codec == e.audio,
        json!(a.codec),
        json!(e.audio),
    )?;
    want("size", v.coded == e.size, json!(v.coded), json!(e.size))?;
    let presented = v.frames;
    let samples = vt.sample_count() as u64;
    want(
        "frames",
        presented == e.frames && samples == e.frames,
        json!({ "presented": presented, "samples": samples }),
        json!(e.frames),
    )?;
    let c = v.colour;
    let bt709 = ColourTags::BT709;
    want(
        "colr",
        (c.primaries, c.transfer, c.matrix, c.range)
            == (bt709.primaries, bt709.transfer, bt709.matrix, bt709.range),
        json!(c),
        json!(bt709),
    )?;
    want(
        "audioFormat",
        a.sample_rate == RENDER_AUDIO_RATE as u32 && a.channels == 2,
        json!({ "rate": a.sample_rate, "channels": a.channels }),
        json!({ "rate": RENDER_AUDIO_RATE, "channels": 2 }),
    )?;
    want(
        "editList",
        a.priming == e.priming,
        json!(a.priming),
        json!(e.priming),
    )?;
    let total: u64 = (0..at.sample_count())
        .filter_map(|i| at.sample(i))
        .map(|s| u64::from(s.duration))
        .sum();
    let shown = total.saturating_sub(u64::from(a.priming) + u64::from(a.padding));
    want(
        "samples",
        shown == e.samples,
        json!(shown),
        json!(e.samples),
    )
}

/// A decoded 8-bit 4:2:0 picture as tight NV12 planes.
pub fn nv12_of(f: &DecodedFrame) -> Result<Nv12Frame, CoreError> {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let rows = |p: &fin_codecs::Plane, width: usize, height: usize| -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(width * height);
        for r in 0..height {
            out.extend_from_slice(p.data.get(r * p.stride..r * p.stride + width)?);
        }
        Some(out)
    };
    let planes = match f.format {
        PixelFormat::I420 => rows(&f.planes[0], w, h).zip(
            rows(&f.planes[1], cw, ch)
                .zip(rows(&f.planes[2], cw, ch))
                .map(|(u, v)| u.iter().zip(&v).flat_map(|(u, v)| [*u, *v]).collect()),
        ),
        PixelFormat::Nv12 => rows(&f.planes[0], w, h).zip(rows(&f.planes[1], 2 * cw, ch)),
        _ => None,
    };
    let (y, uv) = planes.ok_or_else(|| {
        mismatch(
            "decode",
            format!("a decoded {:?} picture is not 8-bit 4:2:0", f.format),
            json!({ "format": f.format }),
        )
    })?;
    Ok(Nv12Frame {
        size: f.size,
        y,
        uv,
    })
}

/// PSNR over the planes and SSIM over the luma of `got` against `sent`.
fn compare(got: &Nv12Frame, sent: &Nv12Frame) -> Result<FrameQuality, CoreError> {
    if got.size != sent.size {
        return Err(mismatch(
            "size",
            format!("a decoded frame of {:?} for {:?}", got.size, sent.size),
            json!({ "got": got.size, "want": sent.size }),
        ));
    }
    let psnr = psnr_nv12(got.size, &got.y, &got.uv, &sent.y, &sent.uv);
    // The Y plane as grey RGBA: the luma weights sum to 1, so `ssim_luma` sees Y itself.
    let grey = |y: &[u8]| -> Vec<u8> { y.iter().flat_map(|v| [*v, *v, *v, 255]).collect() };
    let ssim = ssim_luma(&grey(&got.y), &grey(&sent.y), got.size.width);
    Ok(FrameQuality::new(psnr, ssim))
}

fn quality_low(n: u64, q: &FrameQuality) -> CoreError {
    let psnr = q
        .psnr
        .map_or_else(|| "∞".to_string(), |p| format!("{p:.1}"));
    CoreError::new(
        "EXPORT_QUALITY_LOW",
        format!(
            "frame {n} decodes at {psnr} dB PSNR, SSIM {:.3} (T5: {T5_PSNR} dB, {T5_SSIM}): the \
             content is noisier than the template's bitrate holds",
            q.ssim
        ),
    )
    .with_details(json!({ "what": "video", "frame": n, "psnr": q.psnr, "ssim": q.ssim }))
}

/// Decodes and meters the whole audio track (module docs, step 4): its integrated loudness.
fn audio(
    f: std::fs::File,
    e: &Expected<'_>,
    ctl: &mut dyn VerifyCtl,
) -> Result<Option<f64>, CoreError> {
    let mut rd =
        AudioReader::open(f, &AudioLimits::default()).map_err(|x| unreadable("decode", &x))?;
    let mut meter = Meter::new(2);
    let mut throttle = Throttle::new(PROGRESS_EVERY);
    let mut st = Stereo::default();
    let mut done = 0u64;
    loop {
        if ctl.cancelled() {
            return Err(cancelled());
        }
        if throttle.due(Instant::now()) {
            ctl.progress(VerifyUnit::Samples, done.min(e.samples), e.samples);
        }
        let Some(d) = rd.next().map_err(|x| unreadable("decode", &x))? else {
            break;
        };
        if d.layout.channels() != 2 || d.rate != RENDER_AUDIO_RATE as u32 {
            return Err(mismatch(
                "audioFormat",
                format!("{} channels at {} Hz decoded", d.layout.channels(), d.rate),
                json!({ "channels": d.layout.channels(), "rate": d.rate }),
            ));
        }
        st.l.clear();
        st.r.clear();
        for [l, r] in d.interleaved.as_chunks::<2>().0 {
            st.l.push(*l);
            st.r.push(*r);
        }
        done += st.l.len() as u64;
        meter.push(&st);
    }
    if done != e.samples {
        return Err(mismatch(
            "samples",
            format!("{done} samples decoded for a range of {}", e.samples),
            json!({ "got": done, "want": e.samples }),
        ));
    }
    ctl.progress(VerifyUnit::Samples, done, e.samples);
    Ok(meter.measured().integrated)
}

#[cfg(test)]
#[path = "render_verify_test.rs"]
mod tests;
