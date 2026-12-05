//! `--export`: T5 over a `media.render` job directory and the file it exported (the e2e
//! `render` scenario's oracle, 6E plan Task 18; the suite's rule is `tests/media_render_t5.rs`).
//!
//! Every frame of the export is decoded with dav1d (the software decoders; an H.264 export,
//! which none of ours reads, with this machine's platform decoders: 6E Tasks 20–21; every
//! stream with this machine's under `--decoders platform`, [`crate::decoders`]) and compared
//! with the CPU reference render of the same plan (`eval_frame` at the range's frame time), fed the
//! originals' frames (the nearest frame by `frame_at`, a `frameBlend: blend` clip's pair by
//! `frame_pair_at` inside the clip's source range) and placed in the template's frame by
//! `letterbox::frame_nv12`. Per frame: PSNR over Y, U and V pooled and SSIM over Y (as the
//! worker's verification measures), the mean luma (the flash detector's input), and the
//! frame-id code read from the frame as it is (`id`) and after turning it back by a 90°
//! display rotation (`idTurned`: a portrait-coded clip tagged 90° that fills a landscape frame).
//! With `--audio-out` the decoded audio's left channel is written there as little-endian `f32`
//! (the beep detector's input). The ids, the flashes and the beeps are judged by the scenario.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::Path;

use fin_codecs::audio::{AudioLimits, AudioReader};
use fin_codecs::{DecodedFrame, FrameReader};
use fin_compositor::{
    FramePair, LayerIssue, Nv12Frame, Picture, PictureProvider, SourceFrame, letterbox, reference,
};
use fin_core::eval::{Layer, eval_frame};
use fin_media::export::fit::{fit_inside, output_size};
use fin_media::jobs::{
    Bound, InputBinding, JobSnapshot, RenderManifest, RenderParams, RenderRange,
};
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_media::testing::read_id_y;
use fin_media::testing::sync::mean_luma;
use fin_media::{PixelFormat, Size, VideoTrackInfo, frame_at, frame_pair_at};
use serde_json::{Value, json};

use crate::decoders::Decoders;
use crate::{fail, issue, read_json};

/// The originals by asset, each read by its own `FrameReader`; a pair's frames are copied out.
struct Originals<'a> {
    manifest: &'a RenderManifest,
    /// The job directory's binding (`in/inputs.local.json`): where each input is here.
    binding: &'a InputBinding,
    decoders: Decoders,
    readers: HashMap<String, FrameReader<File>>,
    /// The decoder that opened each asset's original.
    opened: BTreeMap<String, &'static str>,
    held: [Option<DecodedFrame>; 2],
}

impl Originals<'_> {
    fn reader(&mut self, asset: &str) -> Result<&mut FrameReader<File>, LayerIssue> {
        if !self.readers.contains_key(asset) {
            let original = (self.manifest.asset(asset))
                .and_then(|a| match self.binding.inputs.get(&a.input) {
                    Some(Bound::Present(f)) => Some(f),
                    _ => None,
                })
                .ok_or_else(|| issue("ORIGINALS_MISSING", json!({ "asset": asset })))?;
            let file = File::open(&original.path).map_err(|e| {
                issue(
                    "ORIGINALS_MISSING",
                    json!({ "asset": asset, "io": e.to_string() }),
                )
            })?;
            let reader = (self.decoders)
                .original(file, &format!("asset {asset}"))
                .map_err(|e| issue(&e.code, json!({ "asset": asset })))?;
            self.opened.insert(asset.to_owned(), reader.backend().0);
            self.readers.insert(asset.to_owned(), reader);
        }
        Ok(self.readers.get_mut(asset).expect("just inserted"))
    }
}

/// `f` as the stream `video` describes it ([`crate::decoders::colour_of`]).
fn source<'f>(f: &'f DecodedFrame, video: &VideoTrackInfo) -> Picture<'f> {
    let (colour, hdr) = crate::decoders::colour_of(f, video);
    Picture::Yuv(SourceFrame {
        format: f.format,
        size: f.size,
        planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
        strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
        colour,
        hdr,
        rotation: video.rotation,
        pixel_aspect: video.pixel_aspect,
        display: None,
    })
}

fn video_of(r: &FrameReader<File>) -> Result<VideoTrackInfo, LayerIssue> {
    (r.info().video.clone())
        .ok_or_else(|| issue("ORIGINALS_MISSING", json!({ "reason": "noVideo" })))
}

impl PictureProvider for Originals<'_> {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let s = (l.source.as_ref())
            .ok_or_else(|| issue("LAYER_UNAVAILABLE", json!({ "reason": "noSource" })))?;
        let reader = self.reader(&s.asset)?;
        let video = video_of(reader)?;
        let index = frame_at(reader.table(), s.time).index;
        let f = reader
            .frame(index)
            .map_err(|e| issue(&e.code, json!({ "asset": s.asset })))?;
        Ok(source(f, &video))
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let s = (l.source.as_ref())
            .ok_or_else(|| issue("LAYER_UNAVAILABLE", json!({ "reason": "noSource" })))?;
        let reader = self.reader(&s.asset)?;
        let video = video_of(reader)?;
        let p = frame_pair_at(reader.table(), s.time, s.range());
        let mut held = [None, None];
        for (slot, i) in held.iter_mut().zip([p.a, p.b]) {
            let f = reader
                .frame(i)
                .map_err(|e| issue(&e.code, json!({ "asset": s.asset })))?;
            *slot = Some(f.clone());
        }
        self.held = held;
        let [Some(a), Some(b)] = &self.held else {
            unreachable!("both decoded above")
        };
        Ok(FramePair {
            a: source(a, &video),
            b: source(b, &video),
            w: p.weight(),
        })
    }
}

/// A decoded 8-bit 4:2:0 picture as tight NV12 planes (the worker's `nv12_of`).
pub(crate) fn nv12_of(f: &DecodedFrame) -> Nv12Frame {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let rows = |p: &fin_codecs::Plane, width: usize, height: usize| -> Vec<u8> {
        (0..height)
            .flat_map(|r| p.data[r * p.stride..r * p.stride + width].to_vec())
            .collect()
    };
    let y = rows(&f.planes[0], w, h);
    let uv = match f.format {
        PixelFormat::I420 => {
            let (u, v) = (rows(&f.planes[1], cw, ch), rows(&f.planes[2], cw, ch));
            u.iter().zip(&v).flat_map(|(u, v)| [*u, *v]).collect()
        }
        PixelFormat::Nv12 => rows(&f.planes[1], 2 * cw, ch),
        other => fail(&format!("a decoded {other:?} picture is not 8-bit 4:2:0")),
    };
    Nv12Frame {
        size: f.size,
        y,
        uv,
    }
}

/// A Y plane as grey RGBA: the luma weights sum to 1, so `ssim_luma` sees Y itself.
pub(crate) fn grey(y: &[u8]) -> Vec<u8> {
    y.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}

/// The coded picture of a clip tagged for a 90° clockwise display rotation, from the `w × h`
/// frame it fills: coded `(cx, cy)` is shown at `(w − 1 − cy, cx)`, so the coded picture is
/// `h` wide and `w` tall.
fn turned_back(y: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for cy in 0..w {
        for cx in 0..h {
            out[cy * h + cx] = y[cx * w + (w - 1 - cy)];
        }
    }
    out
}

/// The decoded audio's left channel, written to `path` as little-endian `f32`; answers its length.
fn write_audio(export: &Path, path: &Path) -> usize {
    let file = File::open(export).unwrap_or_else(|e| fail(&format!("{}: {e}", export.display())));
    let mut rd = AudioReader::open(file, &AudioLimits::default())
        .unwrap_or_else(|e| fail(&format!("{}: {e:?}", export.display())));
    let mut bytes = Vec::new();
    let mut n = 0;
    while let Some(d) = rd.next().unwrap_or_else(|e| fail(&format!("audio: {e:?}"))) {
        let ch = d.layout.channels().max(1);
        for c in d.interleaved.chunks(ch) {
            bytes.extend_from_slice(&c[0].to_le_bytes());
            n += 1;
        }
    }
    std::fs::write(path, bytes).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    n
}

/// Prints `{"export": {size, frames: [{n, psnr, ssim, meanY, id, idTurned}], samples?, skipped,
/// decoders: {export, originals: {<asset>: <backend>}}}}`.
pub fn run(dir: &Path, export: &Path, audio_out: Option<&Path>, decoders: Decoders) {
    let params: RenderParams = read_json(&dir.join("in/params.json"));
    let snapshot: JobSnapshot = read_json(&dir.join("in/snapshot.json"));
    let manifest: RenderManifest = read_json(&dir.join("in/manifest.json"));
    let binding: InputBinding = read_json(&dir.join("in/inputs.local.json"));
    let p = &snapshot.project;
    let tl = (p.timelines.iter().find(|t| t.id == params.timeline))
        .unwrap_or_else(|| fail(&format!("no timeline {}", params.timeline)));
    let end = fin_core::view::timeline_end(tl).unwrap_or_else(|e| fail(&format!("end: {e}")));
    let range = RenderRange::of(params.from, params.to, tl.rate, end)
        .unwrap_or_else(|e| fail(&format!("range: {e}")));
    let timeline = Size::new(tl.resolution.width, tl.resolution.height);
    let out =
        output_size(&params.template, timeline).unwrap_or_else(|e| fail(&format!("size: {e}")));
    let vp = fit_inside(timeline, out);
    let mut src = Originals {
        manifest: &manifest,
        binding: &binding,
        decoders,
        readers: HashMap::new(),
        opened: BTreeMap::new(),
        held: [None, None],
    };
    let mut decoded = decoders.export(export);
    let n = decoded.table().len();
    let mut frames = Vec::with_capacity(n);
    let mut skipped: Vec<Value> = Vec::new();
    for i in 0..n {
        let got = nv12_of(
            decoded
                .frame(i)
                .unwrap_or_else(|e| fail(&format!("frame {i}: {}", e.code))),
        );
        let t = range
            .frame_time(i as u64)
            .unwrap_or_else(|e| fail(&format!("frame {i}: {e}")));
        let plan = eval_frame(p, &params.timeline, t, None)
            .unwrap_or_else(|e| fail(&format!("eval at {t}: {e}")));
        let rendered = reference::render(&plan, &mut src, vp.picture());
        for s in &rendered.skipped {
            skipped.push(json!({ "n": i, "skipped": format!("{s:?}") }));
        }
        let want = letterbox::frame_nv12(&rendered.rgba8, vp.picture(), &vp);
        if got.size != want.size {
            fail(&format!(
                "frame {i} is {:?}, the reference {:?}",
                got.size, want.size
            ));
        }
        let psnr = psnr_nv12(got.size, &got.y, &got.uv, &want.y, &want.uv);
        let ssim = ssim_luma(&grey(&got.y), &grey(&want.y), got.size.width);
        let (w, h) = (got.size.width, got.size.height);
        let turned = turned_back(&got.y, w as usize, h as usize);
        frames.push(json!({
            "n": i,
            "psnr": psnr.is_finite().then_some(psnr),
            "ssim": ssim,
            "meanY": mean_luma(&got.y),
            "id": read_id_y(&got.y, w, h),
            "idTurned": read_id_y(&turned, h, w),
        }));
    }
    let mut doc = json!({
        "size": [vp.frame.width, vp.frame.height],
        "rangeFrames": range.frames,
        "frames": frames,
        "skipped": skipped,
        "decoders": { "export": decoded.backend().0, "originals": src.opened },
    });
    if let Some(path) = audio_out {
        doc["samples"] = json!(write_audio(export, path));
    }
    println!("{}", json!({ "export": doc }));
}
