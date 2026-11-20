//! The stateless decoder frame (6B-2 Task 5): a scripted fake [`CodecMachine`] over the
//! [`RecordingBackend`]: output order, flush, finish, the surface pool's bounds, size changes,
//! parser panics and poisoning, and the framing checks before any parser call (on fake units
//! and on every committed VP9 vector and an SVT-AV1 clip).

use std::cell::Cell;
use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use cros_codecs::codec::vp9::parser::Header as Vp9Header;
use fin_codecs::LocalDecoder;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::stateless::{
    Call, Codec, CodecMachine, CodecPicture, Cx, Limits, OUTPUT_DEPTH, PictureDesc, REF_SLOTS,
    RecordingBackend, StatelessDecoder, SurfaceFormat, SurfaceId, Unit, check_unit,
};
use fin_container::{Demuxer, Limits as DemuxLimits};
use fin_core::CoreError;

const DEADLINE: Duration = Duration::from_secs(1);

/// The fake machine's packets: an op byte, its arguments, and a trailing 0 (never a VP9
/// superframe marker).
mod op {
    pub const KEY: u8 = b'K';
    pub const INTER: u8 = b'I';
    pub const HIDDEN: u8 = b'H';
    pub const SHOW: u8 = b'S';
    pub const PANIC: u8 = b'P';
    /// `Z w/16 h/16`: an inter frame at another size, references still held.
    pub const RESIZE_INTER: u8 = b'Z';
    /// `E`: begins a picture, then fails (a backend error mid-picture).
    pub const FAIL_MID: u8 = b'E';
    /// `O`: begins a picture and returns without ending it (a machine bug).
    pub const LEAVE_OPEN: u8 = b'O';
}

/// `K w/16 h/16 extra`.
fn key(w16: u8, h16: u8) -> Vec<u8> {
    vec![op::KEY, w16, h16, 0, 0]
}

fn key_extra(w16: u8, h16: u8, extra: u8) -> Vec<u8> {
    vec![op::KEY, w16, h16, extra, 0]
}

/// `I refresh-mask`.
fn inter(mask: u8) -> Vec<u8> {
    vec![op::INTER, mask, 0]
}

fn hidden(mask: u8) -> Vec<u8> {
    vec![op::HIDDEN, mask, 0]
}

fn show(slot: u8) -> Vec<u8> {
    vec![op::SHOW, slot, 0]
}

/// A scripted machine: eight slots, every picture shown unless hidden.
struct Fake {
    codec: Codec,
    slots: [Option<SurfaceId>; REF_SLOTS],
    header: Vp9Header,
    /// The frame size now (`None`: the pool's).
    size: Option<(u32, u32)>,
    /// Packets the machine was handed (shared with the test).
    seen: Rc<Cell<u32>>,
}

impl Fake {
    fn picture(&mut self, data: &[u8], cx: &mut Cx<'_>) -> Result<SurfaceId, CoreError> {
        let t = self.begin(data, cx)?;
        cx.submit(&Unit::Vp9 { frame: data })?;
        cx.end()?;
        Ok(t)
    }

    /// A target, begun at the frame's size (the pool's until a smaller frame).
    fn begin(&mut self, data: &[u8], cx: &mut Cx<'_>) -> Result<SurfaceId, CoreError> {
        let t = cx.target()?;
        let coded = self
            .size
            .unwrap_or_else(|| cx.surfaces().expect("allocated").1);
        let pic = PictureDesc {
            target: t,
            coded,
            bit_depth: 8,
            codec: CodecPicture::Vp9 {
                header: &self.header,
                frame: data,
                refs: self.slots,
                ref_sizes: [coded; REF_SLOTS],
                use_prev_frame_mvs: false,
            },
        };
        cx.begin(&pic)?;
        Ok(t)
    }

    fn refresh(&mut self, t: SurfaceId, mask: u8, cx: &mut Cx<'_>) {
        for i in 0..REF_SLOTS {
            if mask & (1 << i) != 0 {
                if let Some(old) = self.slots[i].replace(t) {
                    cx.release(old);
                }
                cx.retain(t);
            }
        }
    }
}

impl CodecMachine for Fake {
    fn codec(&self) -> Codec {
        self.codec
    }

    fn is_keyframe(&mut self, data: &[u8]) -> bool {
        data.first() == Some(&op::KEY)
    }

    fn decode(&mut self, data: &[u8], pts: i64, cx: &mut Cx<'_>) -> Result<(), CoreError> {
        self.seen.set(self.seen.get() + 1);
        match data[0] {
            op::KEY => {
                for s in self.slots.iter_mut().filter_map(Option::take) {
                    cx.release(s);
                }
                let size = (u32::from(data[1]) * 16, u32::from(data[2]) * 16);
                cx.alloc(SurfaceFormat::Nv12, size, usize::from(data[3]))?;
                self.size = Some(size);
                let t = self.picture(data, cx)?;
                self.refresh(t, 0xff, cx);
                cx.output(t, pts)?;
                cx.release(t);
            }
            op::INTER | op::HIDDEN => {
                let t = self.picture(data, cx)?;
                self.refresh(t, data[1], cx);
                if data[0] == op::INTER {
                    cx.output(t, pts)?;
                }
                cx.release(t);
            }
            op::SHOW => {
                let s = self.slots[usize::from(data[1])].expect("slot holds a frame");
                cx.output(s, pts)?;
            }
            op::RESIZE_INTER => {
                let size = (u32::from(data[1]) * 16, u32::from(data[2]) * 16);
                cx.alloc(SurfaceFormat::Nv12, size, 0)?;
                self.size = Some(size);
                let t = self.picture(data, cx)?;
                self.refresh(t, 0b1, cx);
                cx.output(t, pts)?;
                cx.release(t);
            }
            op::FAIL_MID => {
                self.begin(data, cx)?;
                return Err(CoreError::new(
                    "DECODE_FAILED",
                    "the backend refused a buffer",
                ));
            }
            op::LEAVE_OPEN => {
                let t = self.begin(data, cx)?;
                cx.release(t);
            }
            op::PANIC => {
                // Mid-picture: begun, never ended.
                self.begin(data, cx)?;
                panic!("a parser's unwrap on hostile input")
            }
            other => panic!("no op {other}"),
        }
        Ok(())
    }
}

struct Rig {
    dec: StatelessDecoder<Fake, RecordingBackend>,
    seen: Rc<Cell<u32>>,
}

fn rig_with(codec: Codec, limits: Limits) -> Rig {
    let seen = Rc::new(Cell::new(0));
    let s = seen.clone();
    let make = move || Fake {
        codec,
        slots: [None; REF_SLOTS],
        header: Vp9Header::default(),
        size: None,
        seen: s.clone(),
    };
    Rig {
        dec: StatelessDecoder::new(make, RecordingBackend::new(), limits, DEADLINE),
        seen,
    }
}

fn rig() -> Rig {
    rig_with(Codec::Vp9, Limits::default())
}

impl Rig {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        self.dec.send(data, pts)
    }

    /// Every frame ready now: (pts, the picture decoded into it).
    fn drain(&mut self) -> Vec<(i64, u8)> {
        let mut v = Vec::new();
        while let Some(f) = self.dec.receive().unwrap() {
            v.push((f.pts, f.planes[0].data[0]));
        }
        v
    }

    fn allocs(&self) -> Vec<(u32, u32)> {
        (self.dec.backend_ref().calls.iter())
            .filter_map(|c| match c {
                Call::Alloc { size, .. } => Some(*size),
                _ => None,
            })
            .collect()
    }
}

fn reason(e: &CoreError) -> Option<&str> {
    e.details.get("reason").and_then(|r| r.as_str())
}

#[test]
fn output_in_presentation_order() {
    let mut r = rig();
    let mut out = Vec::new();
    // Picture 0 key; 1 hidden into slot 1; 2 shown; slot 1 (picture 1) shown later.
    for (pts, p) in [key(4, 4), hidden(0b10), inter(0), show(1), inter(0b1)]
        .iter()
        .enumerate()
    {
        r.send(p, pts as i64 * 10).unwrap();
        out.extend(r.drain());
    }
    assert_eq!(out, [(0, 0), (20, 2), (30, 1), (40, 3)]);
}

#[test]
fn flush_drops_references() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    r.send(&inter(0b1), 1).unwrap();
    r.send(&inter(0), 2).unwrap();
    assert!(r.dec.surfaces_in_use() > 0);
    r.dec.flush().unwrap();
    assert_eq!(
        r.dec.surfaces_in_use(),
        0,
        "every slot and queued frame dropped"
    );
    assert_eq!(r.drain(), [], "queued frames dropped");
    // A fresh machine: the next picture references nothing.
    r.send(&inter(0), 3).unwrap();
    let (_, refs) = r.dec.backend_ref().begun().last().cloned().unwrap();
    assert!(refs.iter().all(Option::is_none), "{refs:?}");
}

#[test]
fn finish_drains_everything() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    for pts in 1..10 {
        r.send(&inter(0b1), pts).unwrap();
        assert!(r.dec.surfaces_in_use() <= REF_SLOTS + OUTPUT_DEPTH + 1);
    }
    r.dec.finish().unwrap();
    let out: Vec<i64> = r.drain().into_iter().map(|(pts, _)| pts).collect();
    assert_eq!(out, (0..10).collect::<Vec<_>>());
    assert_eq!(r.dec.receive().unwrap(), None);
    // Only the slots hold surfaces once everything came out: slot 0 the last picture, the
    // others the key frame.
    assert_eq!(r.dec.surfaces_in_use(), 2);
}

#[test]
fn surfaces_bounded() {
    // Decision 8: at most 24 surfaces at or below 4096 × 2304, 16 above.
    let mut r = rig();
    let e = r.send(&key_extra(4, 4, 20), 0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["limit"].as_str()),
        ("MEDIA_LIMIT", Some("surfaces"))
    );
    let mut r = rig_with(
        Codec::Vp9,
        Limits {
            max_pixels: u32::MAX,
            ..Limits::default()
        },
    );
    r.send(&key_extra(255, 144, 3), 0).unwrap();
    let e = r.send(&key_extra(255, 145, 3), 1).unwrap_err();
    assert_eq!(e.details["limit"], "surfaces", "{e:?}");
    // A long stream reuses one allocation and holds no more than slots, queue and the target.
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    for pts in 1..60 {
        r.send(&inter((pts % 255) as u8), pts).unwrap();
        assert!(
            r.dec.surfaces_in_use() <= REF_SLOTS + OUTPUT_DEPTH,
            "{}",
            r.dec.surfaces_in_use()
        );
    }
    assert_eq!(r.allocs().len(), 1);
}

#[test]
fn resolution_change_reallocates() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    r.send(&inter(0b1), 1).unwrap();
    // A key frame at another size: the queue drains first, then one new allocation.
    r.send(&key(8, 4), 2).unwrap();
    assert_eq!(r.allocs(), [(64, 64), (128, 64)]);
    let mut sizes = Vec::new();
    while let Some(f) = r.dec.receive().unwrap() {
        sizes.push((f.pts, f.size.width, f.size.height));
    }
    assert_eq!(sizes, [(0, 64, 64), (1, 64, 64), (2, 128, 64)]);
    // A larger frame while references are held: the machine's case for reference scaling.
    let e = r.send(&[op::RESIZE_INTER, 9, 4, 0], 3).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("CODEC_UNAVAILABLE", Some("refScaling"))
    );
    // Past the config's pixel limit before any allocation.
    let mut r = rig_with(
        Codec::Vp9,
        Limits {
            max_pixels: 64 * 64,
            ..Limits::default()
        },
    );
    let e = r.send(&key(8, 8), 0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("DECODE_FAILED", Some("size"))
    );
    assert!(r.allocs().is_empty());
}

/// Decision 8 (revision 5): a smaller frame decodes into the pool it has, references kept.
#[test]
fn resolution_decrease_keeps_the_pool() {
    let mut r = rig();
    r.send(&key(8, 4), 0).unwrap();
    r.send(&inter(0b1), 1).unwrap();
    r.send(&[op::RESIZE_INTER, 4, 2, 0], 2).unwrap();
    r.send(&inter(0b1), 3).unwrap();
    // A key frame no larger than the pool keeps it too.
    r.send(&key(4, 4), 4).unwrap();
    assert_eq!(r.allocs(), [(128, 64)], "one allocation");
    let mut sizes = Vec::new();
    while let Some(f) = r.dec.receive().unwrap() {
        sizes.push((f.pts, f.size.width, f.size.height));
    }
    assert_eq!(
        sizes,
        [
            (0, 128, 64),
            (1, 128, 64),
            (2, 64, 32),
            (3, 64, 32),
            (4, 64, 64)
        ]
    );
    // The smaller picture still referenced the larger key frame.
    let (_, refs) = r.dec.backend_ref().begun()[2].clone();
    assert!(refs.iter().all(Option::is_some), "{refs:?}");
    // Larger again: a key frame reallocates.
    r.send(&key(16, 8), 5).unwrap();
    assert_eq!(r.allocs(), [(128, 64), (256, 128)]);
}

/// An error after `begin_picture` ends the picture and gives the target back; the machine is
/// rebuilt at the next keyframe, as after a panic.
#[test]
fn error_mid_picture_ends_it_and_frees_the_target() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    assert_eq!(r.drain().len(), 1);
    let held = r.dec.surfaces_in_use();
    let e = r.send(&[op::FAIL_MID, 0], 1).unwrap_err();
    assert_eq!(e.code, "DECODE_FAILED");
    assert_eq!(r.dec.backend_ref().calls.last(), Some(&Call::End));
    let b = r.dec.backend_ref();
    assert_eq!(
        b.count(|c| matches!(c, Call::Begin { .. })),
        b.count(|c| matches!(c, Call::End))
    );
    assert!(r.dec.surfaces_in_use() <= held, "the target is free again");
    assert!(r.dec.poisoned());
    r.send(&key(4, 4), 2).unwrap();
    assert_eq!(r.drain(), [(2, 2)]);
}

/// A picture a machine left open is ended by `flush`.
#[test]
fn flush_ends_an_open_picture() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    r.send(&[op::LEAVE_OPEN, 0], 1).unwrap();
    assert_ne!(r.dec.backend_ref().calls.last(), Some(&Call::End));
    r.dec.flush().unwrap();
    assert_eq!(r.dec.backend_ref().calls.last(), Some(&Call::End));
    assert_eq!(r.dec.surfaces_in_use(), 0);
}

#[test]
fn parser_panic_is_media_corrupt() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    let e = r.send(&[op::PANIC, 0], 1).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("MEDIA_CORRUPT", Some("bitstream"))
    );
    assert_eq!(e.details["backend"], "d3d11va");
    assert!(r.dec.poisoned());
}

#[test]
fn panic_poisons_until_next_keyframe() {
    let mut r = rig();
    r.send(&key(4, 4), 0).unwrap();
    r.send(&inter(0b1), 1).unwrap();
    // A panic after `begin`: the open picture is ended before the machine is dropped.
    assert_eq!(
        r.send(&[op::PANIC, 0], 2).unwrap_err().code,
        "MEDIA_CORRUPT"
    );
    assert_eq!(
        r.dec.surfaces_in_use(),
        2,
        "only the two queued frames hold surfaces"
    );
    assert_eq!(
        r.dec.backend_ref().calls.last(),
        Some(&Call::End),
        "the open picture ended"
    );
    let seen = r.seen.get();
    for pts in 3..5 {
        let e = r.send(&inter(0), pts).unwrap_err();
        assert_eq!(
            (e.code.as_str(), reason(&e)),
            ("DECODE_FAILED", Some("afterCorrupt"))
        );
    }
    assert_eq!(r.seen.get(), seen, "no packet reaches a poisoned machine");
    r.send(&key(4, 4), 5).unwrap();
    r.send(&inter(0), 6).unwrap();
    assert!(!r.dec.poisoned());
    let out: Vec<i64> = r.drain().into_iter().map(|(pts, _)| pts).collect();
    assert_eq!(
        out,
        [0, 1, 5, 6],
        "frames shown before the panic still come out"
    );
}

#[test]
fn oversized_unit_refused_before_parse() {
    let mut r = rig_with(
        Codec::Vp9,
        Limits {
            max_unit_bytes: 64,
            ..Limits::default()
        },
    );
    r.send(&key(4, 4), 0).unwrap();
    let mut big = inter(0);
    big.resize(65, 0);
    let e = r.send(&big, 1).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("MEDIA_CORRUPT", Some("bitstream"))
    );
    assert_eq!(e.details["check"], "unitSize");
    assert_eq!(r.seen.get(), 1, "the machine never saw it");
    assert!(!r.dec.poisoned(), "a refused unit does not poison");
}

fn check(codec: Codec, data: &[u8]) -> Result<(), String> {
    check_unit(codec, data, &Limits::default())
        .map_err(|e| e.details["check"].as_str().unwrap_or("?").to_owned())
}

#[test]
fn vp9_framing_refused() {
    assert_eq!(check(Codec::Vp9, &[]), Err("empty".into()));
    // A superframe marker (0b110, 1-byte sizes, 8 frames) whose index runs past the chunk.
    assert_eq!(check(Codec::Vp9, &[0xc7]), Err("superframeIndex".into()));
    // Frames of 4 and 20 bytes do not fit in the 10 bytes before the index.
    let idx = [0xc1, 4, 20, 0xc1];
    let mut chunk = vec![0u8; 10];
    chunk.extend(idx);
    assert_eq!(check(Codec::Vp9, &chunk), Err("superframeSizes".into()));
    // A zero-size frame in the index.
    let mut chunk = vec![0u8; 4];
    chunk.extend([0xc1, 4, 0, 0xc1]);
    assert_eq!(check(Codec::Vp9, &chunk), Err("superframeSizes".into()));
    // A well-formed superframe of 4 + 3 bytes passes.
    let mut chunk = vec![0u8; 7];
    chunk.extend([0xc1, 4, 3, 0xc1]);
    assert_eq!(check(Codec::Vp9, &chunk), Ok(()));
}

#[test]
fn av1_framing_refused() {
    // A temporal delimiter: type 2, has_size_field, size 0.
    let td = [0x12, 0x00];
    assert_eq!(check(Codec::Av1, &td), Ok(()));
    assert_eq!(check(Codec::Av1, &[]), Err("empty".into()));
    assert_eq!(check(Codec::Av1, &[0x92, 0x00]), Err("forbiddenBit".into()));
    assert_eq!(
        check(Codec::Av1, &[0x10]),
        Err("sizeField".into()),
        "Annex B or no size"
    );
    assert_eq!(check(Codec::Av1, &[0x13, 0x00]), Err("reservedBit".into()));
    // An OBU of 5 bytes with 2 left; a leb128 that never ends.
    assert_eq!(
        check(Codec::Av1, &[0x32, 0x05, 1, 2]),
        Err("obuSize".into())
    );
    assert_eq!(
        check(Codec::Av1, &[0x32, 0x80, 0x80]),
        Err("obuSize".into())
    );
    // An extension header needs its byte.
    assert_eq!(check(Codec::Av1, &[0x16]), Err("obuHeader".into()));
    assert_eq!(check(Codec::Av1, &[0x16, 0x00, 0x00]), Ok(()));
    let many: Vec<u8> = td.iter().copied().cycle().take(2 * 1025).collect();
    assert_eq!(check(Codec::Av1, &many), Err("obuCount".into()));
}

fn samples(file: Vec<u8>) -> Vec<Vec<u8>> {
    let mut demux = Demuxer::open(Cursor::new(file), &DemuxLimits::default()).unwrap();
    let track = demux.video().unwrap().track;
    let n = demux.video().unwrap().sample_count();
    (0..n)
        .map(|i| {
            let mut buf = Vec::new();
            demux.read_sample(track, i as u32, &mut buf).unwrap();
            buf
        })
        .collect()
}

#[test]
fn real_streams_pass_framing() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9");
    let mut vectors = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("webm") {
            continue;
        }
        vectors += 1;
        for (i, s) in samples(std::fs::read(&path).unwrap()).iter().enumerate() {
            assert_eq!(
                check(Codec::Vp9, s),
                Ok(()),
                "{} packet {i}",
                path.display()
            );
        }
    }
    assert!(vectors >= 16, "{vectors} vectors");
    let clip = pattern_clip(&ClipSpec {
        frames: 12,
        ..Default::default()
    })
    .unwrap();
    for (i, s) in samples(clip).iter().enumerate() {
        assert_eq!(check(Codec::Av1, s), Ok(()), "temporal unit {i}");
    }
}

#[test]
fn av1_machine_sees_only_checked_units() {
    // The fake's key packet is no AV1 OBU (its reserved bit is set): refused before the machine.
    let mut r = rig_with(Codec::Av1, Limits::default());
    let e = r.send(&key(4, 4), 0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("MEDIA_CORRUPT", Some("bitstream"))
    );
    assert_eq!(r.seen.get(), 0);
}
