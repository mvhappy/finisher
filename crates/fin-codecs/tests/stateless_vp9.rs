//! The VP9 state machine (6B-2 Task 6) over libvpx's test vectors (`tests/data/vp9/`) and a
//! capturing [`RecordingBackend`]: output order and count against each vector's `.md5` (libvpx's
//! own decode), `show_existing_frame`, superframes' hidden frames, intra-only frames and resync,
//! reference scaling and size decreases, profiles, `refresh_frame_flags` and
//! `use_prev_frame_mvs`.
//!
//! The expectations come from libvpx's `.md5` lines (one per shown frame, with its size) and
//! from a small model over the same parser's headers in this file, not from the machine.

use std::io::Cursor;
use std::path::PathBuf;
use std::time::Duration;

use cros_codecs::codec::vp9::parser::{FrameType, Header, Parser};
use fin_codecs::stateless::vp9::{Vp9Machine, Vp9Options};
use fin_codecs::stateless::{
    Call, CodecMachine, CodecPicture, Limits, PictureDesc, REF_SLOTS, RecordingBackend,
    StatelessBackend, StatelessDecoder, SurfaceFormat, SurfaceId, Unit,
};
use fin_codecs::{BackendId, DecodedFrame, LocalDecoder};
use fin_container::{Demuxer, Limits as DemuxLimits};
use fin_core::CoreError;
use fin_media::PixelFormat;

const DEADLINE: Duration = Duration::from_secs(1);
const SCALING: Vp9Options = Vp9Options { ref_scaling: true };
const NO_SCALING: Vp9Options = Vp9Options { ref_scaling: false };

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9")
}

/// Every committed vector's name, without `.webm`.
fn vectors() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .unwrap()
        .filter_map(|e| {
            let n = e.unwrap().file_name().into_string().unwrap();
            n.strip_suffix(".webm").map(str::to_string)
        })
        .collect();
    v.sort();
    assert!(v.len() >= 16, "{} vectors", v.len());
    v
}

/// The 4:2:0 vectors (all but profile 1's 4:4:4, which is refused).
fn decodable() -> Vec<String> {
    vectors()
        .into_iter()
        .filter(|n| !n.starts_with("vp91-"))
        .collect()
}

fn packets(name: &str) -> Vec<Vec<u8>> {
    let file = std::fs::read(dir().join(format!("{name}.webm"))).unwrap();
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

/// The size of each frame libvpx showed (`<md5>  <name>-<w>x<h>-<n>.i420`), in order.
fn md5_sizes(name: &str) -> Vec<(u32, u32)> {
    let text = std::fs::read_to_string(dir().join(format!("{name}.webm.md5"))).unwrap();
    text.lines()
        .map(|l| {
            let file = l.split_once("  ").unwrap().1;
            let mut parts = file.rsplit('-');
            let _n = parts.next().unwrap();
            let (w, h) = parts.next().unwrap().split_once('x').unwrap();
            (w.parse().unwrap(), h.parse().unwrap())
        })
        .collect()
}

/// One frame header in decode order, with the packet it came in.
struct Model {
    packet: usize,
    h: Header,
}

/// The vector's frame headers, from a parser of its own.
fn model(name: &str) -> Vec<Model> {
    let mut parser = Parser::default();
    let mut out = Vec::new();
    for (packet, data) in packets(name).iter().enumerate() {
        for f in parser.parse_chunk(data).unwrap() {
            out.push(Model {
                packet,
                h: f.header.clone(),
            });
        }
    }
    out
}

/// The frames libvpx's rules show, in order, as (packet, picture): a shown frame's own picture
/// number (decode order from 0, show-existing frames not counted) or, for a show-existing
/// frame, the number of the picture last put in its slot.
fn expected_shown(frames: &[Model]) -> Vec<(usize, u32)> {
    let mut slots = [None; REF_SLOTS];
    let (mut n, mut shown) = (0u32, Vec::new());
    for f in frames {
        if f.h.show_existing_frame {
            let s = slots[usize::from(f.h.frame_to_show_map_idx)].unwrap();
            shown.push((f.packet, s));
            continue;
        }
        for (i, s) in slots.iter_mut().enumerate() {
            if f.h.refresh_frame_flags & (1 << i) != 0 {
                *s = Some(n);
            }
        }
        if f.h.show_frame {
            shown.push((f.packet, n));
        }
        n += 1;
    }
    shown
}

/// The slots each picture should be given: the targets of the pictures that refreshed them,
/// where a key or intra-only frame first frees the slots it refreshes (all of them when
/// `resync_first` and it is the first picture: libvpx's reset).
fn slot_maps(pics: &[Pic], resync_first: bool) -> Vec<[Option<SurfaceId>; REF_SLOTS]> {
    let mut slots = [None; REF_SLOTS];
    let mut maps = Vec::new();
    for (k, p) in pics.iter().enumerate() {
        if p.key || p.intra_only {
            let mask = if k == 0 && resync_first {
                0xff
            } else {
                p.refresh
            };
            for (i, s) in slots.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    *s = None;
                }
            }
        }
        maps.push(slots);
        for (i, s) in slots.iter_mut().enumerate() {
            if p.refresh & (1 << i) != 0 {
                *s = Some(p.target);
            }
        }
    }
    maps
}

/// What a backend was given for one picture.
#[derive(Debug, Clone)]
struct Pic {
    target: SurfaceId,
    coded: (u32, u32),
    bit_depth: u8,
    refs: [Option<SurfaceId>; REF_SLOTS],
    ref_sizes: [(u32, u32); REF_SLOTS],
    use_prev: bool,
    refresh: u8,
    active: [u8; 3],
    key: bool,
    intra_only: bool,
    frame_bytes: usize,
}

/// A [`RecordingBackend`] that also keeps each picture's VP9 payload.
#[derive(Default)]
struct Capture {
    inner: RecordingBackend,
    pics: Vec<Pic>,
}

impl StatelessBackend for Capture {
    fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError> {
        self.inner.alloc_surfaces(format, size, count)
    }

    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        let CodecPicture::Vp9 {
            header,
            frame,
            refs,
            ref_sizes,
            use_prev_frame_mvs,
        } = pic.codec
        else {
            panic!("not a VP9 picture");
        };
        self.pics.push(Pic {
            target: pic.target,
            coded: pic.coded,
            bit_depth: pic.bit_depth,
            refs,
            ref_sizes,
            use_prev: use_prev_frame_mvs,
            refresh: header.refresh_frame_flags,
            active: header.ref_frame_idx,
            key: header.frame_type == FrameType::KeyFrame,
            intra_only: header.intra_only,
            frame_bytes: frame.len(),
        });
        self.inner.begin_picture(pic)
    }

    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        self.inner.submit(unit)
    }

    fn end_picture(&mut self) -> Result<(), CoreError> {
        self.inner.end_picture()
    }

    fn download(&mut self, s: SurfaceId, deadline: Duration) -> Result<DecodedFrame, CoreError> {
        self.inner.download(s, deadline)
    }

    fn backend(&self) -> BackendId {
        self.inner.backend()
    }
}

type Dec = StatelessDecoder<Vp9Machine, Capture>;

fn decoder(opts: Vp9Options) -> Dec {
    StatelessDecoder::new(
        move || Vp9Machine::new(opts),
        Capture::default(),
        Limits::default(),
        DEADLINE,
    )
}

/// A frame shown: the packet whose `send` produced it, the picture behind it (the recording
/// backend's first luma byte), its size and format.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Out {
    packet: usize,
    picture: u8,
    size: (u32, u32),
    format: PixelFormat,
    pts: i64,
}

struct Run {
    dec: Dec,
    outs: Vec<Out>,
    /// The first refused packet and its error (decoding stops there).
    error: Option<(usize, CoreError)>,
}

impl Run {
    fn pics(&self) -> &[Pic] {
        &self.dec.backend_ref().pics
    }

    fn calls(&self) -> &[Call] {
        &self.dec.backend_ref().inner.calls
    }

    fn allocs(&self) -> Vec<(SurfaceFormat, (u32, u32), usize)> {
        (self.calls().iter())
            .filter_map(|c| match c {
                Call::Alloc {
                    format,
                    size,
                    count,
                } => Some((*format, *size, *count)),
                _ => None,
            })
            .collect()
    }
}

/// Every frame `dec` has ready, as shown by `packet`.
fn drain(dec: &mut Dec, packet: usize, outs: &mut Vec<Out>) {
    while let Some(f) = dec.receive().unwrap() {
        outs.push(Out {
            packet,
            picture: f.planes[0].data[0],
            size: (f.size.width, f.size.height),
            format: f.format,
            pts: f.pts,
        });
    }
}

/// Decodes `packets` with pts = packet index, draining after each; stops at the first error.
fn run_packets(mut dec: Dec, packets: &[Vec<u8>]) -> Run {
    let mut outs = Vec::new();
    for (i, p) in packets.iter().enumerate() {
        if let Err(e) = dec.send(p, i as i64) {
            drain(&mut dec, i, &mut outs);
            return Run {
                dec,
                outs,
                error: Some((i, e)),
            };
        }
        drain(&mut dec, i, &mut outs);
    }
    dec.finish().unwrap();
    drain(&mut dec, packets.len(), &mut outs);
    Run {
        dec,
        outs,
        error: None,
    }
}

fn run(name: &str, opts: Vp9Options) -> Run {
    run_packets(decoder(opts), &packets(name))
}

fn reason(e: &CoreError) -> &str {
    e.details["reason"].as_str().unwrap_or("")
}

#[track_caller]
fn no_error(r: &Run, name: &str) {
    if let Some((i, e)) = &r.error {
        panic!("{name}: packet {i}: {} {}", e.code, e.details);
    }
}

#[test]
fn output_order_and_count_match_md5() {
    for name in decodable() {
        let r = run(&name, SCALING);
        no_error(&r, &name);
        let want = md5_sizes(&name);
        let got: Vec<(u32, u32)> = r.outs.iter().map(|o| o.size).collect();
        assert_eq!(got, want, "{name}: shown frames and sizes");
        let shown: Vec<(usize, u32)> = (r.outs.iter())
            .map(|o| (o.packet, u32::from(o.picture)))
            .collect();
        assert_eq!(shown, expected_shown(&model(&name)), "{name}");
        // Each frame takes its packet's pts, and none is held past its packet (no reordering).
        assert!(r.outs.iter().all(|o| o.pts == o.packet as i64), "{name}");
        assert_eq!(r.dec.surfaces_in_use() > 0, !r.pics().is_empty());
    }
}

#[test]
fn show_existing_frame_outputs_slot() {
    for name in [
        "vp90-2-10-show-existing-frame",
        "vp90-2-10-show-existing-frame2",
        "vp90-2-17-show-existing-frame",
    ] {
        let frames = model(name);
        let existing = frames.iter().filter(|f| f.h.show_existing_frame).count();
        assert!(existing > 0, "{name} has no show-existing frame");
        let r = run(name, SCALING);
        no_error(&r, name);
        // A show-existing frame decodes nothing: one picture per other frame.
        assert_eq!(r.pics().len(), frames.len() - existing, "{name}");
        // Its output is the picture last put in the slot it names (by the headers the backend
        // was given), shown by its own packet.
        let pics = r.pics();
        let mut decoded = 0;
        for f in &frames {
            if !f.h.show_existing_frame {
                decoded += 1;
                continue;
            }
            let slot = usize::from(f.h.frame_to_show_map_idx);
            let last = (0..decoded)
                .rev()
                .find(|&n| pics[n].refresh & (1 << slot) != 0)
                .unwrap();
            let out = r.outs.iter().find(|o| o.packet == f.packet).unwrap();
            assert_eq!(usize::from(out.picture), last, "{name} packet {}", f.packet);
        }
    }
}

#[test]
fn superframe_hidden_frame_not_output() {
    for name in ["vp90-2-20-big_superframe-01", "vp90-2-20-big_superframe-02"] {
        let frames = model(name);
        // Superframes whose hidden frames are decoded beside a shown one.
        let superframe_hidden = frames.iter().any(|f| {
            !f.h.show_existing_frame
                && !f.h.show_frame
                && frames.iter().filter(|g| g.packet == f.packet).count() > 1
        });
        assert!(
            superframe_hidden,
            "{name} has no hidden frame in a superframe"
        );
        let r = run(name, SCALING);
        no_error(&r, name);
        // Every frame of every superframe is decoded, each submitted on its own.
        let decoded = frames.iter().filter(|f| !f.h.show_existing_frame).count();
        assert_eq!(r.pics().len(), decoded, "{name}");
        let submits = r
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::Submit { .. }));
        assert_eq!(submits.count(), decoded, "{name}");
        let total: usize = r.pics().iter().map(|p| p.frame_bytes).sum();
        assert!(total > 0);
        // Each packet shows its shown frames, and a hidden frame is not shown by its packet.
        let got: Vec<(usize, u32)> = (r.outs.iter())
            .map(|o| (o.packet, u32::from(o.picture)))
            .collect();
        assert_eq!(got, expected_shown(&frames), "{name}");
        let decoded = frames.iter().filter(|f| !f.h.show_existing_frame);
        for (n, f) in (0u32..).zip(decoded) {
            if !f.h.show_frame {
                assert!(
                    !got.contains(&(f.packet, n)),
                    "{name}: hidden picture {n} shown"
                );
            }
        }
    }
}

#[test]
fn intra_only_resets_refs() {
    let name = "vp90-2-16-intra-only";
    let frames = model(name);
    // The vector starts at intra-only frames, with no key frame (libvpx's resync).
    assert!(frames[0].h.intra_only && frames[0].h.frame_type != FrameType::KeyFrame);
    assert!(
        frames
            .iter()
            .all(|f| f.h.frame_type != FrameType::KeyFrame || f.h.show_existing_frame)
    );
    let pk = packets(name);
    let r = run_packets(decoder(SCALING), &pk);
    no_error(&r, name);
    assert_eq!(r.outs.len(), md5_sizes(name).len());
    let mut dec = r.dec;
    let filled = dec.backend_ref().pics.last().unwrap().refs;
    assert!(
        filled.iter().filter(|s| s.is_some()).count() >= 5,
        "{filled:?}"
    );

    // A packet the parser refuses: the machine keeps its slots but resyncs (libvpx's rule).
    let e = dec.send(&[0x00, 0x00], 100).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("MEDIA_CORRUPT", "bitstream")
    );
    assert!(!dec.poisoned());
    // So an inter frame is refused although its slots hold pictures …
    // (a packet whose first frame is an inter frame)
    let inter = (0..pk.len())
        .find(|&i| {
            let f = frames.iter().find(|f| f.packet == i).unwrap();
            !f.h.show_existing_frame && !f.h.intra_only
        })
        .unwrap();
    let e = dec.send(&pk[inter], 101).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("DECODE_FAILED", "missingReference")
    );
    // … and the next intra-only frame empties every slot before it decodes: it and the frames
    // after it see only the slots refreshed since.
    let before = dec.backend_ref().pics.len();
    dec.send(&pk[0], 102).unwrap();
    let pics = &dec.backend_ref().pics[before..];
    assert!(pics[0].intra_only);
    assert_eq!(pics[0].refs, [None; REF_SLOTS], "refs at the resync");
    let maps: Vec<_> = pics.iter().map(|p| p.refs).collect();
    assert_eq!(maps, slot_maps(pics, true), "the slots after the resync");
    // Decoding goes on from there.
    let mut outs = Vec::new();
    drain(&mut dec, 102, &mut outs);
    dec.send(&pk[1], 103).unwrap();
    drain(&mut dec, 103, &mut outs);
    assert_eq!(outs.len(), 2);
}

#[test]
fn inter_frame_before_keyframe_refused() {
    let pk = packets("vp90-2-02-size-66x66");
    let mut dec = decoder(SCALING);
    let e = dec.send(&pk[1], 0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), reason(&e)),
        ("DECODE_FAILED", "missingReference")
    );
    assert!(dec.backend_ref().pics.is_empty());
    assert_eq!(dec.surfaces_in_use(), 0);
    // The machine starts at the key frame that follows.
    dec.send(&pk[0], 1).unwrap();
    dec.send(&pk[1], 2).unwrap();
    let mut outs = Vec::new();
    drain(&mut dec, 2, &mut outs);
    assert_eq!(outs.len(), 2);
}

#[test]
fn keyframes_found_on_the_first_byte() {
    let mut m = Vp9Machine::new(SCALING);
    for name in decodable() {
        let frames = model(&name);
        for (i, p) in packets(&name).iter().enumerate() {
            let first = frames.iter().find(|f| f.packet == i).unwrap();
            let key = !first.h.show_existing_frame && first.h.frame_type == FrameType::KeyFrame;
            assert_eq!(m.is_keyframe(p), key, "{name} packet {i}");
        }
    }
    let p1 = packets("vp91-2-04-yuv444");
    assert!(m.is_keyframe(&p1[0]) && !m.is_keyframe(&p1[1]));
    assert!(!m.is_keyframe(&[0x00]));
}

#[test]
fn resize_vector_refscaling_reported() {
    for (name, small) in [
        ("vp90-2-21-resize_inter_320x180_5_1-2", (160, 90)),
        ("vp90-2-21-resize_inter_320x180_7_3-4", (240, 135)),
    ] {
        // A backend that scales references: every frame decodes, and the first smaller frame
        // is told its references' larger sizes.
        let r = run(name, SCALING);
        no_error(&r, name);
        assert_eq!(r.outs.len(), md5_sizes(name).len(), "{name}");
        let k = r.pics().iter().position(|p| p.coded == small).unwrap();
        let p = &r.pics()[k];
        assert!(
            !p.key && !p.intra_only,
            "{name}: an inter frame changes the size"
        );
        for &i in &p.active {
            let i = usize::from(i);
            assert!(p.refs[i].is_some());
            assert_eq!(p.ref_sizes[i], (320, 180), "{name} slot {i}");
        }
        // Slot sizes follow each slot's picture.
        let mut sizes = [(0, 0); REF_SLOTS];
        for q in r.pics() {
            assert_eq!(q.ref_sizes, sizes, "{name}");
            for (i, s) in sizes.iter_mut().enumerate() {
                if q.refresh & (1 << i) != 0 {
                    *s = q.coded;
                }
            }
        }

        // A backend that cannot: refused before the frame begins, the frames before it shown.
        let r = run(name, NO_SCALING);
        let (at, e) = r.error.as_ref().unwrap();
        assert_eq!(
            (e.code.as_str(), reason(e)),
            ("CODEC_UNAVAILABLE", "refScaling")
        );
        assert_eq!(
            r.pics().len(),
            k,
            "{name}: nothing begun for the refused frame"
        );
        assert_eq!(r.outs.len(), k, "{name}");
        assert_eq!(*at, r.outs.len(), "{name}: one frame a packet before it");
        assert!(!r.dec.poisoned());
    }
}

#[test]
fn size_decrease_keeps_pool() {
    for name in [
        "vp90-2-21-resize_inter_320x180_5_1-2",
        "vp90-2-21-resize_inter_320x180_7_3-4",
    ] {
        let r = run(name, SCALING);
        no_error(&r, name);
        // One allocation at the first (largest) size; the smaller frames decode into it.
        let allocs = r.allocs();
        assert_eq!(allocs.len(), 1, "{name}: {allocs:?}");
        assert_eq!(
            (allocs[0].0, allocs[0].1),
            (SurfaceFormat::Nv12, (320, 180))
        );
        let n = allocs[0].2 as u32;
        assert!(r.pics().iter().all(|p| p.target.0 < n), "{name}");
        assert!(r.pics().iter().any(|p| p.coded != (320, 180)), "{name}");
        // And the frames come out at their own size.
        assert_eq!(
            r.outs.iter().map(|o| o.size).collect::<Vec<_>>(),
            md5_sizes(name)
        );
    }
}

#[test]
fn profile2_accepted() {
    let name = "vp92-2-20-10bit-yuv420";
    let r = run(name, SCALING);
    no_error(&r, name);
    assert_eq!(r.allocs()[0].0, SurfaceFormat::P010);
    assert!(r.pics().iter().all(|p| p.bit_depth == 10));
    assert_eq!(r.outs.len(), md5_sizes(name).len());
    assert!(r.outs.iter().all(|o| o.format == PixelFormat::P010));
    // And 8-bit streams are NV12 at depth 8.
    let r = run("vp90-2-02-size-08x08", SCALING);
    assert_eq!(r.allocs()[0].0, SurfaceFormat::Nv12);
    assert!(r.pics().iter().all(|p| p.bit_depth == 8));
}

#[test]
fn profile1_refused_chroma() {
    let r = run("vp91-2-04-yuv444", SCALING);
    let (at, e) = r.error.as_ref().unwrap();
    assert_eq!(*at, 0);
    assert_eq!(
        (e.code.as_str(), reason(e)),
        ("CODEC_UNAVAILABLE", "chroma")
    );
    assert_eq!(e.details["profile"], 1);
    assert!(r.allocs().is_empty() && r.pics().is_empty() && r.outs.is_empty());
    assert_eq!(r.dec.surfaces_in_use(), 0);
}

#[test]
fn refresh_flags_follow_header() {
    for name in decodable() {
        let frames = model(&name);
        let decoded: Vec<&Model> = frames.iter().filter(|f| !f.h.show_existing_frame).collect();
        let r = run(&name, SCALING);
        no_error(&r, &name);
        assert_eq!(r.pics().len(), decoded.len(), "{name}");
        // Each picture's slots hold the targets of the pictures whose header refreshed them.
        for (k, (p, f)) in r.pics().iter().zip(&decoded).enumerate() {
            assert_eq!(p.refresh, f.h.refresh_frame_flags, "{name} picture {k}");
            // A picture never decodes into a surface a slot still holds.
            assert!(!p.refs.contains(&Some(p.target)), "{name} picture {k}");
        }
        let maps: Vec<_> = r.pics().iter().map(|p| p.refs).collect();
        assert_eq!(maps, slot_maps(r.pics(), true), "{name}");
    }
}

#[test]
fn use_prev_frame_mvs_skips_show_existing() {
    // libvpx's rule on the previous decoded frame, show-existing frames skipped (revision 5) …
    let rule = |frames: &[Model], show_existing_counts: bool| -> Vec<bool> {
        let mut last: Option<((u32, u32), bool, bool)> = None;
        let mut out = Vec::new();
        for f in frames {
            if f.h.show_existing_frame {
                if show_existing_counts && let Some(l) = last.as_mut() {
                    l.1 = true;
                }
                continue;
            }
            let size = (f.h.width, f.h.height);
            out.push(last.is_some_and(|(s, shown, intra)| {
                !f.h.error_resilient_mode && s == size && shown && !intra
            }));
            last = Some((size, f.h.show_frame, f.h.intra_only));
        }
        out
    };
    let mut differs = 0;
    for name in decodable() {
        let frames = model(&name);
        let r = run(&name, SCALING);
        no_error(&r, &name);
        let got: Vec<bool> = r.pics().iter().map(|p| p.use_prev).collect();
        assert_eq!(got, rule(&frames, false), "{name}");
        differs += (got.iter().zip(rule(&frames, true)))
            .filter(|(a, b)| **a != *b)
            .count();
    }
    // … which the show-existing vectors tell apart from counting a show-existing frame as shown.
    assert!(differs > 0);
    let frames = model("vp90-2-10-show-existing-frame");
    assert_ne!(rule(&frames, false), rule(&frames, true));
}

/// MSB-first bits, the last byte padded with 0s.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    n: usize,
}

impl Bits {
    fn put(&mut self, v: u32, bits: usize) -> &mut Self {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if (v >> i) & 1 == 1 {
                *self.out.last_mut().unwrap() |= 0x80 >> (self.n % 8);
            }
            self.n += 1;
        }
        self
    }
}

/// A shown 64 × 64 profile 0 frame (VP9 §6.2): a key frame, or an inter frame refreshing
/// `refresh` whose size and references are slot 0's; its compressed header and tiles are the
/// writer's bytes (the parser reads the uncompressed header only).
fn vp9_frame(key: bool, refresh: u8) -> Vec<u8> {
    vp9_frame_sized(key, refresh, (64, 64))
}

/// [`vp9_frame`] with a key frame's `size` (an inter frame's is still slot 0's).
fn vp9_frame_sized(key: bool, refresh: u8, size: (u32, u32)) -> Vec<u8> {
    let mut b = Bits::default();
    b.put(2, 2).put(0, 2).put(0, 1); // frame_marker, profile 0, not show-existing
    b.put(u32::from(!key), 1).put(1, 1).put(0, 1); // frame_type, shown, not error resilient
    if key {
        b.put(0x49_83_42, 24).put(1, 3).put(0, 1); // frame_sync_code, BT.601, studio range
        b.put(size.0 - 1, 16).put(size.1 - 1, 16); // the frame size
    } else {
        b.put(0, 2).put(u32::from(refresh), 8); // reset_frame_context, refresh_frame_flags
        b.put(0, 4 * 3); // ref_frame_idx 0 and no sign bias, for LAST, GOLDEN and ALTREF
        b.put(1, 1); // found_ref: LAST's size
    }
    b.put(0, 1); // render_and_frame_size_different
    if !key {
        b.put(0, 1).put(1, 1); // allow_high_precision_mv, is_filter_switchable
    }
    b.put(0, 1).put(0, 1).put(0, 2); // refresh_frame_context, frame_parallel, frame_context_idx
    b.put(10, 6).put(0, 3).put(0, 1); // loop filter level, sharpness, no deltas
    b.put(60, 8).put(0, 3); // base_q_idx, no delta_q
    b.put(0, 1).put(0, 1); // no segmentation; tile_rows_log2 (one tile column: no bits)
    b.put(1, 16); // header_size_in_bytes
    let mut out = b.out;
    out.extend([0x40u8; 8]); // the compressed header and the tile; no superframe marker
    out
}

#[test]
fn previous_frame_surface_kept_until_the_next_picture_begins() {
    // `use_prev_frame_mvs` reads the previous decoded frame's motion vectors, which a hardware
    // decoder keeps with that frame's surface (FFmpeg keeps the frame for its hardware
    // decoders, `REF_FRAME_MVPAIR`). A shown frame refreshing no slot is free once its frame
    // is received; the next picture must not decode into it.
    let packets = [
        vp9_frame(true, 0xff),
        vp9_frame(false, 0),
        vp9_frame(false, 0),
        vp9_frame(false, 0b10),
        vp9_frame(false, 0),
    ];
    let r = run_packets(decoder(SCALING), &packets);
    no_error(&r, "synthetic");
    assert_eq!(r.outs.len(), packets.len());
    let pics = r.pics();
    assert!(pics[1..].iter().all(|p| !p.key && p.refs[0].is_some()));
    for k in 2..pics.len() {
        assert!(pics[k].use_prev, "picture {k}");
        assert_ne!(
            pics[k].target,
            pics[k - 1].target,
            "picture {k} decodes into the previous picture's surface"
        );
    }
    // The same over the vectors: a picture using the previous frame's motion vectors never
    // decodes into its surface.
    for name in decodable() {
        let r = run(&name, SCALING);
        no_error(&r, &name);
        for (k, w) in r.pics().windows(2).enumerate() {
            if w[1].use_prev {
                assert_ne!(w[1].target, w[0].target, "{name} picture {}", k + 1);
            }
        }
    }
}

#[test]
fn larger_key_frame_reallocates_the_pool() {
    // A key frame predicts from nothing and reads no previous motion vectors: a larger one
    // after a smaller stream frees every slot and the previous frame's surface, so the pool is
    // made again at the new size (no `refScaling`), with or without reference scaling.
    let packets = [
        vp9_frame_sized(true, 0xff, (64, 64)),
        vp9_frame(false, 0),
        vp9_frame_sized(true, 0xff, (128, 96)),
        vp9_frame(false, 0),
    ];
    for opts in [SCALING, NO_SCALING] {
        let r = run_packets(decoder(opts), &packets);
        no_error(&r, "synthetic");
        let sizes: Vec<(u32, u32)> = r.outs.iter().map(|o| o.size).collect();
        assert_eq!(sizes, [(64, 64), (64, 64), (128, 96), (128, 96)]);
        let allocs: Vec<(u32, u32)> = r.allocs().iter().map(|a| a.1).collect();
        assert_eq!(allocs, [(64, 64), (128, 96)]);
        assert!(!r.pics()[2].use_prev && r.pics()[3].use_prev);
    }
}
