//! The bodies of the stateless decoders' fuzz targets (6B-2 Task 8; feature `testing`), and
//! their seeds. `crates/fin-codecs/fuzz/` wraps [`run_vp9`], [`run_av1`] and [`run_dxva`] (the
//! DXVA buffer filling of Task 12 behind either machine) in `cargo fuzz` targets;
//! `tests/stateless_fuzz.rs` replays the seeds, the committed regressions and a deterministic
//! mutation pass through the same bodies on every test run.
//!
//! Each body runs what the worker runs on a hostile packet: the framing checks and limits
//! (`guard.rs`), the trimmed parser behind its `catch_unwind`, and the codec's state machine,
//! over a [`RecordingBackend`]. A finding is a panic (libFuzzer aborts on one even when the
//! decoder catches it; the replay sees it as `MEDIA_CORRUPT {check: panic}`), an untyped error,
//! a picture begun twice or left open, or more surfaces held than the pool's bound.
//!
//! An input is one options byte, then units, each a little-endian `u32` length and that many
//! bytes (a length past the end takes what is left). Options: bit 0 turns VP9 reference
//! scaling on; bit 1 flushes the decoder before unit `options >> 4`; bit 2 makes [`run_dxva`]
//! decode AV1 (else VP9).

use std::path::Path;
use std::time::Duration;

use fin_core::CoreError;

use crate::LocalDecoder;
use crate::stateless::av1::Av1Machine;
use crate::stateless::vp9::{Vp9Machine, Vp9Options};
use crate::stateless::{
    Call, CodecMachine, Limits, MAX_SURFACES, RecordingBackend, StatelessBackend,
    StatelessDecoder,
};
use crate::testing::dxva::{DxvaRecorder, check_assembled};

/// The most units one input feeds.
pub const MAX_UNITS: usize = 64;

/// The error codes a decoder may answer a hostile packet with.
pub const TYPED: [&str; 4] = [
    "MEDIA_CORRUPT",
    "DECODE_FAILED",
    "CODEC_UNAVAILABLE",
    "MEDIA_LIMIT",
];

/// An input's options byte and its units.
pub fn split(data: &[u8]) -> (u8, Vec<&[u8]>) {
    let Some((&opts, mut rest)) = data.split_first() else {
        return (0, Vec::new());
    };
    let mut units = Vec::new();
    while rest.len() >= 4 && units.len() < MAX_UNITS {
        let len = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let body = &rest[4..];
        let (unit, tail) = body.split_at(len.min(body.len()));
        units.push(unit);
        rest = tail;
    }
    (opts, units)
}

/// The input [`split`] reads back as `opts` and `units`.
pub fn join<U: AsRef<[u8]>>(opts: u8, units: &[U]) -> Vec<u8> {
    let mut out = vec![opts];
    for u in units {
        let u = u.as_ref();
        out.extend_from_slice(&(u.len() as u32).to_le_bytes());
        out.extend_from_slice(u);
    }
    out
}

/// The VP9 target: the VP9 machine over `data`'s units. Returns the frames output.
pub fn run_vp9(data: &[u8]) -> usize {
    let ref_scaling = data.first().is_some_and(|o| o & 1 != 0);
    let make = move || Vp9Machine::new(Vp9Options { ref_scaling });
    run(make, RecordingBackend::default(), data, recorded)
}

/// The AV1 target: the AV1 machine over `data`'s units. Returns the frames output.
pub fn run_av1(data: &[u8]) -> usize {
    run(Av1Machine::new, RecordingBackend::default(), data, recorded)
}

/// The DXVA filling target (6B-2 Task 12): the VP9 machine (AV1 with options bit 2) over a
/// [`DxvaRecorder`], every assembled picture checked ([`check_assembled`]). Returns the
/// frames output.
pub fn run_dxva(data: &[u8]) -> usize {
    let opts = data.first().copied().unwrap_or(0);
    if opts & 4 != 0 {
        return run(Av1Machine::new, DxvaRecorder::default(), data, dxva_calls);
    }
    let ref_scaling = opts & 1 != 0;
    let make = move || Vp9Machine::new(Vp9Options { ref_scaling });
    run(make, DxvaRecorder::default(), data, dxva_calls)
}

/// A [`DxvaRecorder`]'s calls, after every picture it assembled is checked.
fn dxva_calls(b: &DxvaRecorder) -> &[Call] {
    b.pictures.iter().for_each(check_assembled);
    &b.rec.calls
}

fn recorded(b: &RecordingBackend) -> &[Call] {
    &b.calls
}

/// Pictures of at most this many pixels (1920 × 1088): the recording backend's downloads are
/// real buffers, and a larger picture says nothing the limit check does not.
const MAX_PIXELS: u32 = 1920 * 1088;

fn run<M: CodecMachine + 'static, B: StatelessBackend>(
    make: impl FnMut() -> M + 'static,
    backend: B,
    data: &[u8],
    calls: fn(&B) -> &[Call],
) -> usize {
    let (opts, units) = split(data);
    let limits = Limits {
        max_unit_bytes: 1 << 20,
        max_obus: 256,
        max_pixels: MAX_PIXELS,
    };
    let mut d = StatelessDecoder::new(make, backend, limits, Duration::from_secs(1));
    let flush_at = (opts & 2 != 0).then_some(usize::from(opts >> 4));
    let mut frames = 0;
    for (k, unit) in units.iter().enumerate() {
        if flush_at == Some(k) {
            d.flush().unwrap();
        }
        if let Err(e) = d.send(unit, k as i64) {
            typed(&e);
        }
        frames += drain(&mut d);
        assert!(
            d.surfaces_in_use() <= MAX_SURFACES,
            "{} surfaces held",
            d.surfaces_in_use()
        );
    }
    d.finish().unwrap();
    frames += drain(&mut d);
    balanced(calls(d.backend_ref()));
    frames
}

/// The frames `d` has ready.
fn drain<M: CodecMachine, B: StatelessBackend>(d: &mut StatelessDecoder<M, B>) -> usize {
    let mut n = 0;
    loop {
        match d.receive() {
            Ok(Some(_)) => n += 1,
            Ok(None) => return n,
            Err(e) => {
                typed(&e);
                return n;
            }
        }
    }
}

/// A typed error, and not a caught parser panic.
fn typed(e: &CoreError) {
    assert!(TYPED.contains(&e.code.as_str()), "untyped error {e:?}");
    assert!(e.details["check"] != "panic", "a parser panicked: {e:?}");
}

/// Every picture begun is ended before the next begins.
fn balanced(calls: &[Call]) {
    let mut open = false;
    for c in calls {
        match c {
            Call::Begin { .. } => {
                assert!(!open, "a picture begun inside another");
                open = true;
            }
            Call::End => {
                assert!(open, "a picture ended twice");
                open = false;
            }
            _ => {}
        }
    }
    assert!(!open, "a picture left open");
}

/// The seeds of the VP9 target: the first packets (at most 48 KiB, at least one) of each libvpx
/// vector under `vectors` (`tests/data/vp9`), with reference scaling on for the resize vectors.
pub fn vp9_seeds(vectors: &Path) -> Result<Vec<(String, Vec<u8>)>, CoreError> {
    use fin_container::{Demuxer, Limits as DemuxLimits};
    let io = |e: std::io::Error| CoreError::new("IO_ERROR", e.to_string());
    let mut names: Vec<String> = std::fs::read_dir(vectors)
        .map_err(io)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".webm").map(str::to_string))
        .collect();
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let file = std::fs::read(vectors.join(format!("{name}.webm"))).map_err(io)?;
        let mut demux = Demuxer::open(std::io::Cursor::new(file), &DemuxLimits::default())?;
        let video = demux
            .video()
            .ok_or_else(|| CoreError::new("IO_ERROR", "no video"))?;
        let (track, n) = (video.track, video.sample_count());
        let mut units: Vec<Vec<u8>> = Vec::new();
        let mut total = 0;
        for i in 0..n {
            let mut buf = Vec::new();
            demux.read_sample(track, i as u32, &mut buf)?;
            total += buf.len();
            if !units.is_empty() && total > 48 << 10 {
                break;
            }
            units.push(buf);
            if units.len() == MAX_UNITS {
                break;
            }
        }
        let opts = u8::from(name.contains("resize"));
        out.push((name, join(opts, &units)));
    }
    Ok(out)
}

/// The seeds of the AV1 target: every structural stream of [`super::av1_streams`], and short
/// SVT-AV1 clips (8-bit, 10-bit, film grain).
pub fn av1_seeds() -> Result<Vec<(String, Vec<u8>)>, CoreError> {
    use crate::fixture::{ClipSpec, SvtKnobs, av1_packets};
    let mut out: Vec<(String, Vec<u8>)> = super::av1_streams::all()
        .into_iter()
        .map(|s| (s.name.to_string(), join(0, &s.units)))
        .collect();
    // Unique names for the two `tile_groups` streams.
    for (i, (name, _)) in out.iter_mut().enumerate() {
        *name = format!("{i:02}-{name}");
    }
    let spec = ClipSpec {
        frames: 6,
        size: fin_media::Size::new(128, 96),
        keyint: 4,
        ..ClipSpec::default()
    };
    for (name, knobs) in [
        ("svt-8bit", SvtKnobs::default()),
        (
            "svt-10bit",
            SvtKnobs {
                ten_bit: true,
                film_grain: 0,
                quant_matrix: false,
            },
        ),
        (
            "svt-grain",
            SvtKnobs {
                ten_bit: false,
                film_grain: 8,
                quant_matrix: false,
            },
        ),
    ] {
        let units: Vec<Vec<u8>> = av1_packets(&spec, knobs)?
            .into_iter()
            .map(|p| p.data)
            .collect();
        out.push((name.to_string(), join(0, &units)));
    }
    Ok(out)
}

/// The seeds of the DXVA filling target: the VP9 target's (options bit 2 clear) and the AV1
/// target's with bit 2 set.
pub fn dxva_seeds(vectors: &Path) -> Result<Vec<(String, Vec<u8>)>, CoreError> {
    let mut out: Vec<_> = (vp9_seeds(vectors)?.into_iter())
        .map(|(n, d)| (format!("vp9-{n}"), d))
        .collect();
    for (n, mut d) in av1_seeds()? {
        if let Some(o) = d.first_mut() {
            *o |= 4;
        }
        out.push((format!("av1-{n}"), d));
    }
    Ok(out)
}
