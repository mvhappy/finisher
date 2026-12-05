//! The CPU reference render of a `media.look` job directory (the e2e `look` scenario's oracle,
//! spec §13): `cargo run -p fin-workers --example reference_render -- <jobdir> [--png <file>]…`.
//!
//! Reads `in/params.json`, `in/snapshot.json`, `in/manifest.json` and the binding
//! (`in/inputs.local.json`) as `fin-workers media --replay --originals-anywhere` does, evaluates each time's plan (no measurer: captions are not drawn in 6A),
//! decodes the same source pictures (`FrameReader`, `frame_at`) and draws them with the CPU
//! reference. Prints one JSON line: `{"frames": [{"at", "blake3", "t1"?}]}`, `blake3` being the
//! T0 hash of the reference's RGBA8 (identical on every machine given the same decoded
//! pixels). With `--png` (one per time, in order) each frame is also compared with that PNG
//! under tolerance T1: `t1 = {psnr, maxAbs, over2, pass}` (`psnr` is `null` when infinite).
//! The reference never reads fonts, the GPU or the network.
//!
//! `reference_render <jobdir> --export <file.mp4> [--audio-out <file.f32>]` reads a
//! `media.render` job directory instead and compares every frame of the file it exported with
//! the reference (T5; [`export`]).
//!
//! With a job directory, `--decoders platform` opens the originals and the export with this
//! machine's decoders rather than the software ones (an iPhone's HEVC original, a platform AV1
//! decoder; [`decoders`]).
//!
//! `reference_render --pairs <reference.png> <frame.png> […]` compares PNGs the reference drew
//! elsewhere (`fin-workers media --replay <jobdir> --reference`, which draws every layer kind
//! through the worker's own pictures; the e2e `layers` scenario, 6D Task 25) with frames:
//! `{"frames": [{"blake3", "t1"}]}`, `blake3` the T0 hash of each reference PNG's RGBA8.
//!
//! `reference_render --t5-pngs <file.mp4> <n> <reference.png> […]` decodes an export and holds
//! each listed frame `n` at T5 against a reference PNG of the timeline's picture (6E Task 19: the
//! `layers` scenario's export against `--replay --reference` frames; [`pngs`]).
// A developer tool: it reads the job directory and the originals by path.
#![allow(clippy::disallowed_methods)]

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use fin_codecs::FrameReader;
use fin_compositor::{LayerIssue, SourceFrame, SourceProvider, compare, reference};
use fin_core::eval::{Layer, eval_frame};
use fin_media::jobs::{Bound, InputBinding, JobSnapshot, LookParams, RenderManifest};
use fin_media::{Size, frame_at};
use serde_json::{Value, json};

mod decoders;
mod export;
mod pngs;

use decoders::Decoders;

/// Decoded pictures for the reference, read with the worker's `FrameReader` and `frame_at`.
struct Decoded<'a> {
    manifest: &'a RenderManifest,
    /// The job directory's binding (`in/inputs.local.json`): where each input is here.
    binding: &'a InputBinding,
    decoders: Decoders,
    readers: HashMap<String, FrameReader<File>>,
}

pub(crate) fn issue(code: &str, details: Value) -> LayerIssue {
    LayerIssue {
        code: code.into(),
        details,
    }
}

impl SourceProvider for Decoded<'_> {
    fn frame(&mut self, l: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
        let s = l
            .source
            .as_ref()
            .ok_or_else(|| issue("LAYER_UNAVAILABLE", json!({ "reason": "noSource" })))?;
        if !self.readers.contains_key(&s.asset) {
            let original = (self.manifest.asset(&s.asset))
                .and_then(|a| match self.binding.inputs.get(&a.input) {
                    Some(Bound::Present(f)) => Some(f),
                    _ => None,
                })
                .ok_or_else(|| issue("ORIGINALS_MISSING", json!({ "asset": s.asset })))?;
            let file = File::open(&original.path).map_err(|e| {
                issue(
                    "ORIGINALS_MISSING",
                    json!({ "asset": s.asset, "io": e.to_string() }),
                )
            })?;
            let reader = (self.decoders)
                .original(file, &format!("asset {}", s.asset))
                .map_err(|e| issue(&e.code, json!({ "asset": s.asset })))?;
            self.readers.insert(s.asset.clone(), reader);
        }
        let reader = self.readers.get_mut(&s.asset).expect("just inserted");
        let video = reader
            .info()
            .video
            .clone()
            .ok_or_else(|| issue("ORIGINALS_MISSING", json!({ "reason": "noVideo" })))?;
        let index = frame_at(reader.table(), s.time).index;
        let f = reader
            .frame(index)
            .map_err(|e| issue(&e.code, json!({ "asset": s.asset })))?;
        let (colour, hdr) = decoders::colour_of(f, &video);
        Ok(SourceFrame {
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
}

pub(crate) fn fail(msg: &str) -> ! {
    eprintln!("reference_render: {msg}");
    eprintln!(
        "usage: reference_render <jobdir> [--png <file>]… [--decoders software|platform] | <jobdir> --export <mp4> [--audio-out <file>] [--decoders software|platform] | --pairs <reference.png> <frame.png>… | --t5-pngs <mp4> <frame> <reference.png>… | --regions <mp4> <frame>:<x>,<y>,<w>,<h>…"
    );
    std::process::exit(2)
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    let bytes = std::fs::read(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())))
}

/// T1 of `frame` against `reference` (sizes must match): the `t1` object of the output.
fn t1_of(reference: (Size, &[u8]), frame: (Size, &[u8])) -> Value {
    let pass = reference.0 == frame.0;
    let t1 = compare::t1(frame.1, reference.1);
    json!({
        "psnr": t1.psnr.is_finite().then_some(t1.psnr),
        "maxAbs": t1.max_abs,
        "over2": t1.over_2,
        "sizeMatches": pass,
        "pass": pass && compare::passes(&t1),
    })
}

/// `--pairs`: each reference PNG's T0 hash and the frame's T1 against it.
fn pairs(files: &[PathBuf]) {
    if files.is_empty() || !files.len().is_multiple_of(2) {
        fail("--pairs needs <reference.png> <frame.png> pairs");
    }
    let frames: Vec<Value> = files
        .chunks(2)
        .map(|pair| {
            let (rs, reference) = read_png(&pair[0]);
            let (fs, frame) = read_png(&pair[1]);
            json!({
                "blake3": blake3::hash(&reference).to_hex().to_string(),
                "t1": t1_of((rs, &reference), (fs, &frame)),
            })
        })
        .collect();
    println!("{}", json!({ "frames": frames }));
}

/// The RGBA8 pixels of a PNG (an RGB one expanded, alpha 255) and its size.
pub(crate) fn read_png(path: &Path) -> (Size, Vec<u8>) {
    let file = File::open(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    if info.bit_depth != png::BitDepth::Eight {
        fail(&format!("{}: not an 8-bit PNG", path.display()));
    }
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        // The worker writes an opaque frame as RGB (#362): the same pixels, alpha 255.
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Rgba => buf,
        _ => fail(&format!("{}: not an 8-bit RGB or RGBA PNG", path.display())),
    };
    (Size::new(info.width, info.height), rgba)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--pairs") {
        return pairs(&args[1..].iter().map(PathBuf::from).collect::<Vec<_>>());
    }
    if args.first().is_some_and(|a| a == "--t5-pngs") {
        return pngs::run(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "--regions") {
        return pngs::regions(&args[1..]);
    }
    let mut dir = None;
    let mut pngs: Vec<PathBuf> = Vec::new();
    let (mut exported, mut audio_out): (Option<PathBuf>, Option<PathBuf>) = (None, None);
    let mut decoders = Decoders::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--export" => {
                exported = Some(
                    args.next()
                        .unwrap_or_else(|| fail("--export needs a file"))
                        .into(),
                )
            }
            "--audio-out" => {
                audio_out = Some(
                    args.next()
                        .unwrap_or_else(|| fail("--audio-out needs a file"))
                        .into(),
                )
            }
            "--decoders" => decoders = Decoders::parse(args.next()),
            "--png" => pngs.push(
                args.next()
                    .unwrap_or_else(|| fail("--png needs a file"))
                    .into(),
            ),
            other if dir.is_none() && !other.starts_with("--") => dir = Some(PathBuf::from(other)),
            other => fail(&format!("unknown argument {other:?}")),
        }
    }
    let dir = dir.unwrap_or_else(|| fail("a job directory is required"));
    if let Some(file) = exported {
        if !pngs.is_empty() {
            fail("--export and --png are two modes");
        }
        return export::run(&dir, &file, audio_out.as_deref(), decoders);
    }
    let params: LookParams = read_json(&dir.join("in/params.json"));
    let snapshot: JobSnapshot = read_json(&dir.join("in/snapshot.json"));
    let manifest: RenderManifest = read_json(&dir.join("in/manifest.json"));
    let binding: InputBinding = read_json(&dir.join("in/inputs.local.json"));
    if !pngs.is_empty() && pngs.len() != params.at.len() {
        fail(&format!(
            "{} PNGs for {} times",
            pngs.len(),
            params.at.len()
        ));
    }
    let mut src = Decoded {
        manifest: &manifest,
        binding: &binding,
        decoders,
        readers: HashMap::new(),
    };
    let mut frames = Vec::new();
    for (i, &t) in params.at.iter().enumerate() {
        let plan = eval_frame(&snapshot.project, &params.timeline, t, None)
            .unwrap_or_else(|e| fail(&format!("eval at {t}: {e}")));
        let size = params
            .effective_size(Size::new(plan.resolution.width, plan.resolution.height))
            .unwrap_or_else(|e| fail(&format!("size: {e}")));
        let rendered = reference::render(&plan, &mut src, size);
        let mut frame = json!({
            "at": t,
            "blake3": blake3::hash(&rendered.rgba8).to_hex().to_string(),
        });
        if let Some(path) = pngs.get(i) {
            let (got_size, rgba) = read_png(path);
            frame["t1"] = t1_of((size, &rendered.rgba8), (got_size, &rgba));
        }
        frames.push(frame);
    }
    println!("{}", json!({ "frames": frames }));
}
