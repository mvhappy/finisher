//! T5, the export's picture gate (6E plan Task 17; spec §13.2, owner answer 1 of 2026-11-14):
//! every frame of a `media.render` export, decoded with dav1d, against the CPU reference render
//! of the same plans (`fin_compositor::reference`) fed the same decoded source frames by a test
//! provider over the originals, placed in the template's frame by the one frame function the
//! worker uses (`letterbox::frame_nv12`). At the template's bitrate every frame holds **PSNR ≥
//! 38 dB** (Y, U and V pooled) and **SSIM ≥ 0.97** (luma), the frame count is exactly the
//! range's `N` and the frame ids decoded from the pattern clips are exactly the nearest-frame
//! rule's at `from + n / rate`.
//!
//! **What production code does not decide here:** which source frame is expected (the
//! nearest-frame rule of spec §10.2 written out in [`nearest`], over the timestamps the fixture
//! wrote, the source time from the fixture's own cut list), which frame the reference draws
//! (the same rule), where a letterboxed picture sits ([`PINNED`], the fixture's numbers) and
//! what a saturated colour's chroma is ([`bt709_limited`]): the reference shares
//! `frame_nv12` with the worker by design, so the bars, the picture's place and the chroma's
//! order are checked on the decoded file against these.
//!
//! The rows: two CFR cuts (`av1-web`), a VFR clip tagged 90° on a portrait timeline (its
//! exact-midpoint ties included), a 16:9 timeline letterboxed into `test-av1-aac`'s 1080 × 1920
//! frame (Linux: its AAC is vo-aacenc), a dissolve under a clip drawn in `screen` blend mode,
//! solid red and blue patches, and the ids of a 25 fps source across a 30 fps range that
//! starts between frames. Each prints its worst frame
//! (`T5 <row>: …`) so the margins are on record. GPU tests pick the adapter with `FIN_GPU` and
//! skip without one unless `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::render_support;

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use fin_codecs::FrameReader;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_compositor::{LayerIssue, Nv12Frame, SourceFrame, SourceProvider, letterbox, reference};
use fin_container::Limits;
use fin_core::eval::{Layer, eval_frame};
use fin_core::{
    BlendMode, Curve, ItemBody, Op, Project, Rational, Rotation, TrackAdd, TrackKind,
    TransitionKind, TransitionSet,
};
use fin_media::Size;
use fin_media::export::fit::{Viewport, fit_inside, output_size};
use fin_media::jobs::RenderParams;
use fin_media::jobs::render::ExportReport;
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_media::testing::{Yuv420, read_id_y};
use media_support::gpu_or_skip;
use render_support::{
    Media, asset_id, av1_clip, clip, each_frame, params, project, q, range, render,
};

/// T5's floors (spec §13.2).
const T5_PSNR: f64 = 38.0;
const T5_SSIM: f64 = 0.97;
const SIZE: Size = Size::new(320, 180);

/// The worst frame of a row.
#[derive(Debug)]
struct Margins {
    frames: usize,
    psnr: (f64, usize),
    ssim: (f64, usize),
}

/// The timestamps a fixture clip of `spec` was written with (`fin-codecs`' `pattern_clip`):
/// frame `i` at the sum of the earlier frames' durations, each one frame length, or for a VFR
/// clip 1, 1, 2, 1, 3 frame lengths in turn.
fn pts_of(spec: &ClipSpec) -> Vec<Rational> {
    const VFR: [i64; 5] = [1, 1, 2, 1, 3];
    let mut t = 0i64;
    (0..spec.frames as usize)
        .map(|i| {
            let at = Rational::from_int(t).checked_div(spec.rate).unwrap();
            t += if spec.vfr { VFR[i % VFR.len()] } else { 1 };
            at
        })
        .collect()
}

/// The nearest-frame rule (spec §10.2), written out: frame `i` owns `(m(i − 1), m(i)]` where
/// `m(i)` is the midpoint of frames `i` and `i + 1`, so a time exactly between two frames shows
/// the earlier; before the first midpoint the first frame, past the last the last. Answers the
/// index and whether `s` was exactly a midpoint.
fn nearest(pts: &[Rational], s: Rational) -> (usize, bool) {
    for i in 0..pts.len() - 1 {
        let mid = pts[i]
            .checked_add(pts[i + 1])
            .unwrap()
            .checked_div(Rational::from_int(2))
            .unwrap();
        if s <= mid {
            return (i, s == mid);
        }
    }
    (pts.len() - 1, false)
}

/// A clip on the fixture's timeline: `[at, at + dur)` from `source_in` of a clip file.
struct Cut {
    at: Rational,
    dur: Rational,
    source_in: Rational,
    file: PathBuf,
    spec: ClipSpec,
}

/// A fixture: the project and the cuts its ops made.
struct Fx {
    _dir: tempfile::TempDir,
    p: Project,
    cuts: Vec<Cut>,
}

impl Fx {
    /// Each clip file's timestamps by the asset id the ops gave it.
    fn pts(&self) -> HashMap<String, Vec<Rational>> {
        (self.cuts.iter())
            .map(|c| (asset_id(&self.p, &c.file), pts_of(&c.spec)))
            .collect()
    }

    /// The source frame shown at timeline time `t` by the one cut on `t1` over it, from the
    /// fixture's own cut list and timestamps (no plan, no sample table): its index and whether
    /// `t` fell on an exact midpoint.
    fn expected(&self, t: Rational) -> (u32, bool) {
        let c = (self.cuts.iter())
            .find(|c| c.at <= t && t < c.at.checked_add(c.dur).unwrap())
            .unwrap_or_else(|| panic!("no cut at {t}"));
        let s = c
            .source_in
            .checked_add(t.checked_sub(c.at).unwrap())
            .unwrap();
        let (i, tie) = nearest(&pts_of(&c.spec), s);
        (i as u32, tie)
    }

    /// [`expected`](Self::expected) at output frame `n` of `params`' range.
    fn expected_at(&self, params: &RenderParams, n: usize) -> (u32, bool) {
        let t = range(&self.p, params.from, params.to)
            .frame_time(n as u64)
            .unwrap();
        self.expected(t)
    }
}

/// The CPU reference's source frames: each original decoded by its own `FrameReader`, the
/// frame [`nearest`] picks over the timestamps the fixture wrote, rotation and colour from the
/// stream.
struct Originals {
    paths: HashMap<String, PathBuf>,
    pts: HashMap<String, Vec<Rational>>,
    readers: HashMap<String, FrameReader<File>>,
}

impl Originals {
    fn of(fx: &Fx) -> Originals {
        Originals {
            paths: (fx.p.assets.values())
                .map(|a| (a.id.clone(), PathBuf::from(&a.location.path)))
                .collect(),
            pts: fx.pts(),
            readers: HashMap::new(),
        }
    }
}

impl SourceProvider for Originals {
    fn frame(&mut self, l: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        if !self.readers.contains_key(&s.asset) {
            let path = &self.paths[&s.asset];
            let r = FrameReader::open(
                File::open(path).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
            )
            .unwrap();
            self.readers.insert(s.asset.clone(), r);
        }
        let reader = self.readers.get_mut(&s.asset).unwrap();
        let video = reader.info().video.clone().unwrap();
        let (index, _) = nearest(&self.pts[&s.asset], s.time);
        let f = reader.frame(index).unwrap();
        Ok(SourceFrame {
            format: f.format,
            size: f.size,
            planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
            strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
            colour: video.colour.resolve_defaults(f.size.height),
            hdr: video.hdr,
            rotation: video.rotation,
            pixel_aspect: video.pixel_aspect,
            display: None,
        })
    }
}

/// The template frame and the picture's place in it for `params` over `p`.
fn viewport(p: &Project, params: &RenderParams) -> Viewport {
    let r = p.timelines[0].resolution;
    let timeline = Size::new(r.width, r.height);
    fit_inside(timeline, output_size(&params.template, timeline).unwrap())
}

/// T5 over every frame of the export in `out`: each decoded frame against the reference's
/// frame of the same plan, and the frame count against the range's `N` and the report.
fn t5(row: &str, fx: &Fx, params: &RenderParams, out: &Path, report: &ExportReport) -> Margins {
    let p = &fx.p;
    let range = range(p, params.from, params.to);
    let vp = viewport(p, params);
    assert_eq!(report.size, vp.frame, "{row}: the template's frame");
    let mut refs = Originals::of(fx);
    let mut m = Margins {
        frames: 0,
        psnr: (f64::INFINITY, 0),
        ssim: (f64::INFINITY, 0),
    };
    let n = each_frame(out, |i, got| {
        let t = range.frame_time(i as u64).unwrap();
        let plan = eval_frame(p, "tl1", t, None).unwrap();
        let rgba = reference::render(&plan, &mut refs, vp.picture()).rgba8;
        let want = letterbox::frame_nv12(&rgba, vp.picture(), &vp);
        assert_eq!(got.size, want.size, "{row}: frame {i}'s size");
        let psnr = psnr_nv12(got.size, &got.y, &got.uv, &want.y, &want.uv);
        let ssim = ssim_luma(&grey(&got.y), &grey(&want.y), got.size.width);
        assert!(
            psnr >= T5_PSNR && ssim >= T5_SSIM,
            "{row}: frame {i} at {t}: PSNR {psnr:.2} dB, SSIM {ssim:.4} (T5: {T5_PSNR} dB, \
             {T5_SSIM})"
        );
        if psnr < m.psnr.0 {
            m.psnr = (psnr, i);
        }
        if ssim < m.ssim.0 {
            m.ssim = (ssim, i);
        }
    });
    m.frames = n;
    assert_eq!(n as u64, range.frames, "{row}: N frames decoded");
    assert_eq!(report.frames, range.frames, "{row}: the report's N");
    assert_eq!(report.verify.frames, range.frames, "{row}: verified N");
    eprintln!(
        "T5 {row}: {n} frames, worst PSNR {:.2} dB (frame {}), worst SSIM {:.4} (frame {})",
        m.psnr.0, m.psnr.1, m.ssim.0, m.ssim.1
    );
    m
}

/// A Y plane as grey RGBA: the luma weights sum to 1, so `ssim_luma` sees Y itself (the
/// worker's verification does the same).
fn grey(y: &[u8]) -> Vec<u8> {
    y.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}

/// The picture's luma: the viewport's rows and columns of `f`'s Y plane.
fn picture_y(f: &Nv12Frame, vp: &Viewport) -> Vec<u8> {
    let w = f.size.width as usize;
    (vp.y as usize..(vp.y + vp.height) as usize)
        .flat_map(|r| f.y[r * w + vp.x as usize..r * w + (vp.x + vp.width) as usize].to_vec())
        .collect()
}

/// A pattern clip of `spec` (its frame ids are its frame indices) written to `dir/name`.
fn pattern_file(dir: &Path, name: &str, spec: ClipSpec) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, pattern_clip(&spec).unwrap()).unwrap();
    path
}

fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(d.path()).unwrap();
    (d, root)
}

fn cfr(frames: u32, seed: u64) -> ClipSpec {
    ClipSpec {
        frames,
        size: SIZE,
        keyint: 30,
        seed,
        ..ClipSpec::default()
    }
}

/// `(handle, path, duration)` as a 30 fps 320 × 180 video asset.
fn video<'a>(handle: &'a str, path: &'a Path, duration: Rational) -> Op {
    Media {
        handle,
        path,
        duration,
        video: Some((SIZE, q("30"), None)),
        audio: false,
    }
    .op()
}

/// Two CFR clips cut together on `t1` (`$c1` 0–2 s from source 0, `$c2` 2–4 s from 2/3 s),
/// each with half a second of source past the cut for a dissolve: the ops and the cuts.
fn two_cuts_ops(root: &Path) -> (Vec<Op>, Vec<Cut>) {
    let (sa, sb) = (cfr(90, 1), cfr(90, 2));
    let a = pattern_file(root, "a.mp4", sa.clone());
    let b = pattern_file(root, "b.mp4", sb.clone());
    let ops = vec![
        video("$a", &a, q("3")),
        video("$b", &b, q("3")),
        clip("$c1", "t1", q("0"), q("2"), "$a", q("0")),
        clip("$c2", "t1", q("2"), q("2"), "$b", q("2/3")),
    ];
    let cut = |at, file, spec, source_in| Cut {
        at: q(at),
        dur: q("2"),
        source_in: q(source_in),
        file,
        spec,
    };
    (ops, vec![cut("0", a, sa, "0"), cut("2", b, sb, "2/3")])
}

fn two_cuts() -> Fx {
    let (dir, root) = dir();
    let (ops, cuts) = two_cuts_ops(&root);
    Fx {
        _dir: dir,
        p: project(q("30"), SIZE, ops),
        cuts,
    }
}

#[test]
fn t5_av1_web_cfr() {
    if !gpu_or_skip("t5_av1_web_cfr") {
        return;
    }
    let fx = two_cuts();
    let params = params(&fx.p, "av1-web", q("0"), q("4"));
    let (job, report) = render(&fx.p, &params);
    let out = job.out().join("export.mp4");
    t5("av1_web_cfr", &fx, &params, &out, &report);
    let vp = viewport(&fx.p, &params);
    assert!(!vp.has_bars());
    each_frame(&out, |n, f| {
        let got = read_id_y(&picture_y(f, &vp), vp.width, vp.height);
        assert_eq!(got, Some(fx.expected_at(&params, n).0), "frame {n}");
    });
}

/// `y` (a `w × h` plane shown rotated 90° clockwise) turned back to its coded orientation
/// (`h × w`): coded `(x, y)` is shown at `(h − 1 − y, x)`.
fn unrotate_90(y: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (cw, ch) = (h, w);
    let mut out = vec![0u8; cw * ch];
    for sy in 0..ch {
        for sx in 0..cw {
            out[sy * cw + sx] = y[sx * w + (w - 1 - sy)];
        }
    }
    out
}

#[test]
fn t5_av1_web_vfr_rotated() {
    if !gpu_or_skip("t5_av1_web_vfr_rotated") {
        return;
    }
    let (dir, root) = dir();
    // The look scenario's VFR clip (durations 1, 1, 2, 1, 3 frames: 64 frames in 101/30 s),
    // tagged 90°: shown 180 × 320, filling a portrait timeline.
    let spec = ClipSpec {
        vfr: true,
        rotation: Rotation::R90,
        ..cfr(64, 0)
    };
    let path = pattern_file(&root, "vfr.mp4", spec.clone());
    let portrait = Size::new(180, 320);
    let p = project(
        q("30"),
        portrait,
        vec![
            Media {
                handle: "$v",
                path: &path,
                duration: q("101/30"),
                video: Some((SIZE, q("30"), Some(Rotation::R90))),
                audio: false,
            }
            .op(),
            clip("$c1", "t1", q("0"), q("3"), "$v", q("0")),
        ],
    );
    let fx = Fx {
        _dir: dir,
        p,
        cuts: vec![Cut {
            at: q("0"),
            dur: q("3"),
            source_in: q("0"),
            file: path,
            spec,
        }],
    };
    let params = params(&fx.p, "av1-web", q("1/3"), q("3"));
    let (job, report) = render(&fx.p, &params);
    assert_eq!(report.size, portrait);
    let out = job.out().join("export.mp4");
    t5("av1_web_vfr_rotated", &fx, &params, &out, &report);
    let mut ties = 0;
    each_frame(&out, |n, f| {
        let coded = unrotate_90(&f.y, 180, 320);
        let got = read_id_y(&coded, SIZE.width, SIZE.height);
        let (want, tie) = fx.expected_at(&params, n);
        ties += usize::from(tie);
        assert_eq!(got, Some(want), "frame {n} (an exact midpoint: {tie})");
    });
    // A two-frame-long VFR frame puts an output frame exactly on a midpoint: the earlier wins.
    assert!(ties > 0, "the range meets exact midpoints");
}

/// The mean of `f`'s luma over rows `rows` and its chroma pairs over the matching chroma rows.
fn band_means(f: &Nv12Frame, rows: std::ops::Range<u32>) -> (f64, f64) {
    let w = f.size.width as usize;
    let mean = |v: &[u8]| v.iter().map(|x| f64::from(*x)).sum::<f64>() / v.len() as f64;
    let y = &f.y[rows.start as usize * w..rows.end as usize * w];
    let uv = &f.uv[rows.start as usize / 2 * w..rows.end as usize / 2 * w];
    (mean(y), mean(uv))
}

/// Where `fit_inside` must put a 16:9 picture in a 1080 × 1920 frame, worked out by hand: the
/// full width, 1080 × 9/16 = 607.5 rounded to the even 608 lines, centred with an even offset
/// (1920 − 608) / 2 = 656.
const PINNED: Viewport = Viewport {
    frame: Size::new(1080, 1920),
    x: 0,
    y: 656,
    width: 1080,
    height: 608,
};

/// A 16:9 timeline in `test-av1-aac`'s 1080 × 1920 frame: the picture at [`PINNED`], on black
/// bars (checked on the decoded file itself at the pinned rows, not through `frame_nv12`, which
/// the oracle shares), with the warning `EXPORT_ASPECT_FIT`. Linux only: the template's AAC is
/// vo-aacenc.
#[test]
fn t5_letterboxed() {
    if !cfg!(target_os = "linux") {
        eprintln!("t5_letterboxed: skipped, AAC export is Linux-only until 6C Tasks 15–16");
        return;
    }
    if !gpu_or_skip("t5_letterboxed") {
        return;
    }
    let fx = two_cuts();
    let params = params(&fx.p, "test-av1-aac", q("3/2"), q("5/2"));
    let (job, report) = render(&fx.p, &params);
    assert_eq!(
        viewport(&fx.p, &params),
        PINNED,
        "fit_inside agrees with the hand"
    );
    let fit: Vec<_> = (report.warnings.iter())
        .filter(|w| w.code == "EXPORT_ASPECT_FIT")
        .collect();
    assert_eq!(fit.len(), 1, "{:?}", report.warnings);
    let out = job.out().join("export.mp4");
    t5("letterboxed", &fx, &params, &out, &report);
    // The decoded file at the pinned regions: the bars (clear of the coding blocks that straddle
    // the picture's edge) are limited-range black, the picture's frame ids read in its rows.
    let (top, bottom, margin) = (PINNED.y, PINNED.y + PINNED.height, 16);
    each_frame(&out, |n, f| {
        for rows in [0..top - margin, bottom + margin..PINNED.frame.height] {
            let (y, uv) = band_means(f, rows.clone());
            assert!((y - 16.0).abs() < 1.0, "frame {n} rows {rows:?}: Y {y}");
            assert!((uv - 128.0).abs() < 1.0, "frame {n} rows {rows:?}: UV {uv}");
        }
        let got = read_id_y(&picture_y(f, &PINNED), PINNED.width, PINNED.height);
        assert_eq!(got, Some(fx.expected_at(&params, n).0), "frame {n}");
    });
}

/// A 1 s dissolve on the cut of [`two_cuts`] under a third clip on a track above, drawn in
/// `screen` blend mode at 70 % opacity over 1–3 s: every frame of the range at T5.
#[test]
fn t5_dissolve_and_blend() {
    if !gpu_or_skip("t5_dissolve_and_blend") {
        return;
    }
    let (dir, root) = dir();
    let c = pattern_file(&root, "c.mp4", cfr(90, 3));
    let (mut ops, mut cuts) = two_cuts_ops(&root);
    ops.extend([
        video("$c", &c, q("3")),
        TransitionSet {
            id: "$x".into(),
            track: "t1".into(),
            between: ["$c1".into(), "$c2".into()],
            kind: TransitionKind::Dissolve.into(),
            duration: q("1"),
            curve: Curve::Linear,
            params: Default::default(),
        }
        .into(),
        TrackAdd {
            id: "$t3".into(),
            timeline: "tl1".into(),
            kind: TrackKind::Video,
            index: None,
            name: None,
        }
        .into(),
        clip("$c3", "$t3", q("1"), q("2"), "$c", q("0")),
    ]);
    let mut p = project(q("30"), SIZE, ops);
    let c_id = asset_id(&p, &c);
    let mut blended = 0;
    for track in &mut p.timelines[0].tracks {
        for item in &mut track.items {
            if matches!(&item.body, ItemBody::Clip { asset, .. } if *asset == c_id) {
                item.common.blend = BlendMode::Screen;
                item.common.opacity = 0.7;
                blended += 1;
            }
        }
    }
    assert_eq!(blended, 1);
    cuts.push(Cut {
        at: q("1"),
        dur: q("2"),
        source_in: q("0"),
        file: c,
        spec: cfr(90, 3),
    });
    let fx = Fx { _dir: dir, p, cuts };
    let p = &fx.p;
    let mid = eval_frame(p, "tl1", q("2"), None).unwrap();
    assert_eq!(
        mid.layers.len(),
        3,
        "the dissolve's two clips and the blended one"
    );
    assert!(mid.layers.iter().any(|l| l.blend == BlendMode::Screen));
    let params = params(p, "av1-web", q("0"), q("4"));
    let (job, report) = render(p, &params);
    t5(
        "dissolve_and_blend",
        &fx,
        &params,
        &job.out().join("export.mp4"),
        &report,
    );
}

/// A 25 fps source on a 30 fps timeline over a range that starts between output frames of the
/// timeline grid's origin: every decoded frame's id is the nearest-frame rule's at
/// `from + n / rate`, and there are exactly `N` of them.
#[test]
fn frame_ids_exact_across_range() {
    if !gpu_or_skip("frame_ids_exact_across_range") {
        return;
    }
    let (dir, root) = dir();
    let spec = ClipSpec {
        rate: q("25"),
        ..cfr(100, 4)
    };
    let path = pattern_file(&root, "pal.mp4", spec.clone());
    let p = project(
        q("30"),
        SIZE,
        vec![
            Media {
                handle: "$v",
                path: &path,
                duration: q("4"),
                video: Some((SIZE, q("25"), None)),
                audio: false,
            }
            .op(),
            clip("$c1", "t1", q("0"), q("4"), "$v", q("0")),
        ],
    );
    let fx = Fx {
        _dir: dir,
        p,
        cuts: vec![Cut {
            at: q("0"),
            dur: q("4"),
            source_in: q("0"),
            file: path,
            spec,
        }],
    };
    let p = &fx.p;
    let (from, to) = (q("1/7"), q("37/10"));
    // Frame 0 is at 1/7 s = 3.57 source frames: the nearest is 4 (a floor would show 3).
    assert_eq!(fx.expected(from), (4, false));
    let params = params(p, "av1-web", from, to);
    let (job, report) = render(p, &params);
    let n_want = range(p, from, to).frames;
    assert_eq!(n_want, 107, "⌈(37/10 − 1/7) × 30⌉");
    assert_eq!(report.frames, n_want);
    let vp = viewport(p, &params);
    let mut seen = std::collections::BTreeSet::new();
    let n = each_frame(&job.out().join("export.mp4"), |n, f| {
        let got = read_id_y(&picture_y(f, &vp), vp.width, vp.height);
        let want = Some(fx.expected_at(&params, n).0);
        assert_eq!(got, want, "frame {n}");
        seen.insert(got.unwrap());
    });
    assert_eq!(n as u64, n_want);
    // 25 fps under 30: about one source frame in six is shown twice, none is skipped.
    let span = seen.last().unwrap() - seen.first().unwrap() + 1;
    assert_eq!(seen.len() as u32, span, "no source frame skipped");
}

/// BT.709 limited-range Y′, Cb, Cr (8-bit, unrounded) of full-scale R′G′B′ `rgb` in 0–255, by
/// the Rec. ITU-R BT.709 coefficients (`Kr` 0.2126, `Kb` 0.0722), written out here.
fn bt709_limited(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|v| v / 255.0);
    let (kr, kb) = (0.2126, 0.0722);
    let y = kr * r + (1.0 - kr - kb) * g + kb * b;
    let cb = (b - y) / (2.0 * (1.0 - kb));
    let cr = (r - y) / (2.0 * (1.0 - kr));
    [16.0 + 219.0 * y, 128.0 + 224.0 * cb, 128.0 + 224.0 * cr]
}

/// A solid picture of `ycc` (rounded), `SIZE`.
fn solid(ycc: [f64; 3]) -> Yuv420 {
    let [y, u, v] = ycc.map(|c| c.round() as u8);
    let (w, h) = (SIZE.width as usize, SIZE.height as usize);
    let chroma = w.div_ceil(2) * h.div_ceil(2);
    Yuv420 {
        width: SIZE.width,
        height: SIZE.height,
        y: vec![y; w * h],
        u: vec![u; chroma],
        v: vec![v; chroma],
    }
}

/// Saturated red then blue, a second each: T5, and the decoded file's own Y, U and V (U the
/// even bytes of NV12's chroma plane, V the odd) within 2 codes of BT.709 limited range
/// computed here, so a swapped or mis-weighted chroma conversion fails even though the
/// reference converts with the worker's own function.
#[test]
fn t5_colour_patches() {
    if !gpu_or_skip("t5_colour_patches") {
        return;
    }
    let (dir, root) = dir();
    let red = bt709_limited([255.0, 0.0, 0.0]);
    let blue = bt709_limited([0.0, 0.0, 255.0]);
    let (rp, bp) = (root.join("red.mp4"), root.join("blue.mp4"));
    av1_clip(&rp, SIZE, q("30"), 30, |_| solid(red));
    av1_clip(&bp, SIZE, q("30"), 30, |_| solid(blue));
    let p = project(
        q("30"),
        SIZE,
        vec![
            video("$r", &rp, q("1")),
            video("$b", &bp, q("1")),
            clip("$c1", "t1", q("0"), q("1"), "$r", q("0")),
            clip("$c2", "t1", q("1"), q("1"), "$b", q("0")),
        ],
    );
    let cut = |at, file| Cut {
        at: q(at),
        dur: q("1"),
        source_in: q("0"),
        file,
        spec: cfr(30, 0),
    };
    let fx = Fx {
        _dir: dir,
        p,
        cuts: vec![cut("0", rp), cut("1", bp)],
    };
    let params = params(&fx.p, "av1-web", q("0"), q("2"));
    let (job, report) = render(&fx.p, &params);
    let out = job.out().join("export.mp4");
    t5("colour_patches", &fx, &params, &out, &report);
    let mean = |v: &mut dyn Iterator<Item = u8>| {
        let (sum, n) = v.fold((0u64, 0u64), |(s, n), x| (s + u64::from(x), n + 1));
        sum as f64 / n as f64
    };
    let mut worst = 0f64;
    each_frame(&out, |n, f| {
        let (name, want) = if n < 30 { ("red", red) } else { ("blue", blue) };
        let got = [
            mean(&mut f.y.iter().copied()),
            mean(&mut f.uv.iter().step_by(2).copied()),
            mean(&mut f.uv.iter().skip(1).step_by(2).copied()),
        ];
        for (c, (g, w)) in ["Y", "U", "V"].iter().zip(got.iter().zip(want)) {
            worst = worst.max((g - w).abs());
            assert!(
                (g - w).abs() <= 2.0,
                "frame {n} ({name}): {c} {g:.2}, BT.709 limited {w:.2}"
            );
        }
    });
    eprintln!(
        "T5 colour_patches: red YUV {red:.1?}, blue {blue:.1?}, worst decoded difference \
         {worst:.2} codes"
    );
}

/// Every decoded frame's id is the nearest-frame rule's, in the picture's viewport (the OS H.264
/// rows, 6E Tasks 20–21).
#[cfg(any(windows, target_os = "macos"))]
fn ids_exact(fx: &Fx, params: &RenderParams, out: &Path) {
    let vp = viewport(&fx.p, params);
    let n = each_frame(out, |n, f| {
        let got = read_id_y(&picture_y(f, &vp), vp.width, vp.height);
        assert_eq!(got, Some(fx.expected_at(params, n).0), "frame {n}");
    });
    assert_eq!(n as u64, range(&fx.p, params.from, params.to).frames);
}

/// 6E Task 35 (owner decision 2026-11-28): the level an H.264 export's file signals is the one
/// its stream fits, at least the template's `derived` one: the `avcC` record's
/// `AVCLevelIndication`, its SPS's `level_idc` and every in-band SPS's all say the level the
/// report names (High profile), and `LEVEL_RAISED {derived, written}` is among the warnings
/// exactly when it is above `derived`. Answers the level written.
#[cfg(any(windows, target_os = "macos"))]
fn assert_level_written(row: &str, out: &Path, report: &ExportReport, derived: u8) -> u8 {
    use fin_container::{CodecConfig, Demuxer};
    let d = Demuxer::open(File::open(out).unwrap(), &Limits::default()).unwrap();
    let v = d.video().unwrap();
    let CodecConfig::Avc { avcc } = &v.config else {
        panic!("{row}: not an avcC record");
    };
    // ISO/IEC 14496-15 5.3.3.1: the first SPS's 16-bit length at 6, its NAL unit at 8 (header,
    // profile_idc, constraint flags, level_idc).
    assert!(avcc.len() > 11 && avcc[5] & 0x1f >= 1, "{row}: {avcc:02x?}");
    assert_eq!(
        avcc[8] & 0x1f,
        7,
        "{row}: the first parameter set is an SPS"
    );
    let written = report.video.level.map(|l| l.idc).expect("an H.264 level");
    assert_eq!(
        (avcc[1], avcc[3], avcc[11]),
        (100, written, written),
        "{row}"
    );
    assert!(
        written >= derived,
        "{row}: {written} below the derived {derived}"
    );
    let bytes = std::fs::read(out).unwrap();
    let length = usize::from(avcc[4] & 3) + 1;
    let mut in_band = 0;
    for i in 0..v.sample_count() {
        let s = v.sample(i).unwrap();
        let data = &bytes[s.offset as usize..(s.offset + u64::from(s.size)) as usize];
        for (_, level) in fin_codecs::fit::sps_levels(data, length).unwrap() {
            assert_eq!(level, written, "{row}: an in-band SPS in sample {i}");
            in_band += 1;
        }
    }
    let raised: Vec<_> = (report.warnings.iter())
        .filter(|w| w.code == "LEVEL_RAISED")
        .collect();
    let name = |idc: u8| format!("{}.{}", idc / 10, idc % 10);
    if written > derived {
        assert_eq!(raised.len(), 1, "{row}: {:?}", report.warnings);
        let d = &raised[0].details;
        assert_eq!(
            (d["derived"].as_str(), d["written"].as_str()),
            (Some(name(derived).as_str()), Some(name(written).as_str())),
            "{row}"
        );
    } else {
        assert!(raised.is_empty(), "{row}: {raised:?}");
    }
    eprintln!("{row}: level {written} written (derived {derived}), {in_band} in-band SPSs");
    written
}

/// Windows 11 (6E Tasks 21 and 33): H.264 exports through Microsoft's H.264 encoder MFT
/// (`mf-ms`, class `os`, software) unless a hardware MFT passed this machine's quality check (OD4):
/// the GPU vendor's (`mf-hw`, class `gpu`). Microsoft's AVC DX12 encoder (`mf-dx12`, class
/// `gpu`) is checked too and, since 6E Task 35, exports once qualified. Each is decoded back by
/// Media Foundation for T5, and signals the level its stream fits, at least the derived one
/// ([`assert_level_written`]).
#[cfg(windows)]
mod windows_h264 {
    use fin_media::VideoCodec;
    use fin_media::backend::VendorClass;
    use fin_media::export::choose::{self, CapsView, Os};
    use fin_media::export::template::EncoderChoice;
    use fin_media::jobs::MediaCapabilities;

    use super::*;
    use crate::render_support::{answer, checked_answer};

    fn h264_or_skip(name: &str) -> bool {
        if !media_support::platform_gpu_or_skip(name) {
            return false;
        }
        if fin_codecs::mf::media_foundation() {
            return true;
        }
        assert!(
            std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
            "FIN_REQUIRE_PLATFORM_CODECS=1 but no Media Foundation here"
        );
        eprintln!("notice: {name}: no Media Foundation here; skipped");
        false
    }

    /// Whether this machine's answer lists `backend`'s H.264 encoder (a notice when not; a
    /// failure under `FIN_REQUIRE_HW_ENCODER=1`, a reference host).
    fn listed_or_skip(caps: &MediaCapabilities, backend: &str) -> bool {
        let here =
            (caps.encoders.iter()).any(|e| e.backend == backend && e.codec == VideoCodec::H264);
        if !here {
            assert!(
                std::env::var("FIN_REQUIRE_HW_ENCODER").as_deref() != Ok("1"),
                "FIN_REQUIRE_HW_ENCODER=1 but no {backend} H.264 encoder here"
            );
            eprintln!("notice: no {backend} H.264 encoder here; skipped");
        }
        here
    }

    fn assert_encoder(row: &str, report: &ExportReport, backend: &str) {
        let v = &report.video;
        assert_eq!(v.codec, VideoCodec::H264, "{row}");
        let want = match backend {
            "mf-ms" => (VendorClass::Os, false),
            _ => (VendorClass::Gpu, true),
        };
        assert_eq!(
            (v.encoder.as_str(), v.class, v.hw),
            (backend, want.0, want.1),
            "{row}"
        );
        assert_eq!(
            v.qualified.is_some(),
            want.1,
            "{row}: a hardware encoder names its check"
        );
        assert!(report.fell_back.is_empty(), "{row}: {:?}", report.fell_back);
        assert_eq!(report.audio.encoder, "mediafoundation", "{row}");
    }

    fn assert_ms_mft(row: &str, report: &ExportReport) {
        assert_encoder(row, report, "mf-ms");
    }

    /// The levels the export's file signals ([`super::assert_level_written`]).
    fn assert_level(row: &str, out: &Path, report: &ExportReport, derived: u8) {
        super::assert_level_written(row, out, report, derived);
    }

    /// `p`'s encoder plan as `prepare` makes it from `caps` (the chooser's qualified and software
    /// candidates).
    fn planned(mut p: RenderParams, caps: &MediaCapabilities) -> RenderParams {
        let purpose = p.purpose.encode_purpose();
        let e = choose::encoders_for(&p.template, &CapsView::V2(caps), Os::Windows, purpose)
            .unwrap_or_else(|e| panic!("{}: {e:?}", p.template.name));
        p.qualified = e.video.qualified();
        p.software = Some(e.video.software());
        p
    }

    /// The machine's answer after its real check ran on its hardware H.264 encoders, with only
    /// `keep`'s quality left (the others unchecked); `None` when `keep` is not here or did not
    /// pass (a notice).
    fn checked_keeping(keep: &str) -> Option<MediaCapabilities> {
        let (mut caps, checks) = checked_answer(VideoCodec::H264);
        if !listed_or_skip(&caps, keep) {
            return None;
        }
        let ok = (caps.encoders.iter())
            .any(|e| e.backend == keep && e.export_quality.as_ref().is_some_and(|q| q.pass));
        assert!(ok, "{keep} did not pass this machine's check: {checks:?}");
        for e in caps.encoders.iter_mut().filter(|e| e.backend != keep) {
            e.export_quality = None;
        }
        Some(caps)
    }

    #[test]
    fn t5_h264_ms_mft_social() {
        if !h264_or_skip("t5_h264_ms_mft_social") {
            return;
        }
        let fx = two_cuts();
        let params = params(&fx.p, "social-9x16-1080p", q("0"), q("4"));
        let (job, report) = render(&fx.p, &params);
        assert_ms_mft("social", &report);
        let out = job.out().join("export.mp4");
        t5("h264_ms_mft_social", &fx, &params, &out, &report);
        ids_exact(&fx, &params, &out);
        assert_level("ms_mft_social", &out, &report, 40);
    }

    /// `master-16x9-2160p` (H.264 at 45 Mb/s, AAC at 320 kb/s, which Microsoft's AAC encoder
    /// takes for stereo): T5 at 2160p through Microsoft's H.264 MFT.
    #[test]
    fn t5_h264_ms_mft_master_2160p() {
        if !h264_or_skip("t5_h264_ms_mft_master_2160p") {
            return;
        }
        let fx = two_cuts();
        let params = params(&fx.p, "master-16x9-2160p", q("3/2"), q("5/2"));
        let (job, report) = render(&fx.p, &params);
        assert_ms_mft("master", &report);
        let out = job.out().join("export.mp4");
        t5("h264_ms_mft_master_2160p", &fx, &params, &out, &report);
        ids_exact(&fx, &params, &out);
        assert_level("ms_mft_master", &out, &report, 51);
    }

    /// 6E Task 33: this machine's real `media.encoderQuality` check runs on the GPU vendor's MFT
    /// and on Microsoft's AVC DX12 encoder (finisherd checks both since this task), and each
    /// passes T5's export floor with a verdict the answer carries; Microsoft's software MFT is
    /// not checked.
    #[test]
    fn qualification_recorded_for_mf_hw_and_dx12() {
        if !h264_or_skip("qualification_recorded_for_mf_hw_and_dx12") {
            return;
        }
        let (caps, checks) = checked_answer(VideoCodec::H264);
        let mut seen = 0;
        for backend in ["mf-hw", "mf-dx12"] {
            if !listed_or_skip(&caps, backend) {
                continue;
            }
            let c = (checks.iter())
                .find(|c| c.backend == backend)
                .unwrap_or_else(|| panic!("{backend} checked: {checks:?}"));
            let w = c
                .worst
                .unwrap_or_else(|| panic!("{backend}: a verdict: {c:?}"));
            eprintln!(
                "{backend}: pass {}, worst PSNR {:.2} dB, SSIM {:.4}, {:.0} fps",
                c.pass, w.psnr, w.ssim, c.fps
            );
            assert!(c.pass && w.psnr >= 38.0 && w.ssim >= 0.97, "{c:?}");
            let row = (caps.encoders.iter())
                .find(|e| e.backend == backend)
                .unwrap();
            assert_eq!(row.class, VendorClass::Gpu);
            let q = row
                .export_quality
                .as_ref()
                .expect("the answer carries the verdict");
            assert_eq!((q.pass, q.psnr, q.ssim), (true, w.psnr, w.ssim));
            seen += 1;
        }
        assert!(!checks.iter().any(|c| c.backend == "mf-ms"), "{checks:?}");
        if seen == 0 {
            assert!(
                std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
                "FIN_REQUIRE_PLATFORM_CODECS=1 but no hardware H.264 encoder MFT here"
            );
        }
    }

    fn t5_hardware(row: &str, backend: &str, template: &str, from: &str, to: &str, idc: u8) {
        if !h264_or_skip(row) {
            return;
        }
        let Some(caps) = checked_keeping(backend) else {
            return;
        };
        let fx = two_cuts();
        let params = planned(params(&fx.p, template, q(from), q(to)), &caps);
        let (job, report) = render(&fx.p, &params);
        assert_encoder(row, &report, backend);
        let check = (params.qualified.iter())
            .find(|q| q.backend == backend)
            .unwrap();
        let got = report.video.qualified.unwrap();
        assert_eq!(
            (got.psnr, got.ssim),
            (check.psnr, check.ssim),
            "{row}: the report names the check"
        );
        let out = job.out().join("export.mp4");
        t5(row, &fx, &params, &out, &report);
        ids_exact(&fx, &params, &out);
        assert_level(row, &out, &report, idc);
    }

    /// 6E Task 33: the social template through the GPU vendor's MFT once it passed the check.
    #[test]
    fn t5_h264_mf_hw_social() {
        t5_hardware(
            "h264_mf_hw_social",
            "mf-hw",
            "social-9x16-1080p",
            "0",
            "4",
            40,
        );
    }

    /// 6E Task 33: `master-16x9-2160p` (45 Mb/s, High 5.1) through the GPU vendor's MFT.
    #[test]
    fn t5_h264_mf_hw_master_2160p() {
        t5_hardware(
            "h264_mf_hw_master_2160p",
            "mf-hw",
            "master-16x9-2160p",
            "3/2",
            "5/2",
            51,
        );
    }

    /// 6E Task 35 (replaces Task 33's `t5_h264_dx12_held_back_social`): Microsoft's AVC DX12
    /// encoder, qualified here (the vendor's MFT left unchecked), is an export encoder again:
    /// the social export takes it, passes T5 with exact ids, and signals the level its stream
    /// fits, at least the 4.0 it derives (its first IDR on grain fits 4.1, measured in Task 33),
    /// with `LEVEL_RAISED` when above.
    #[test]
    fn t5_h264_dx12_social() {
        t5_hardware(
            "h264_dx12_social",
            "mf-dx12",
            "social-9x16-1080p",
            "0",
            "4",
            40,
        );
    }

    /// 6E Task 33: with no hardware MFT qualified (unchecked, or a failed check) the export takes
    /// Microsoft's software MFT, although this machine has hardware ones.
    #[test]
    fn export_falls_back_to_mf_ms_when_unqualified() {
        if !h264_or_skip("export_falls_back_to_mf_ms_when_unqualified") {
            return;
        }
        let fx = two_cuts();
        let unchecked = answer(VideoCodec::H264, false);
        let mut failed = answer(VideoCodec::H264, true);
        for e in failed.encoders.iter_mut() {
            if let Some(q) = e.export_quality.as_mut() {
                q.pass = false;
            }
        }
        for (name, caps) in [("unchecked", unchecked), ("failed", failed)] {
            let params = planned(params(&fx.p, "social-9x16-1080p", q("0"), q("1")), &caps);
            assert!(
                params.qualified.is_empty(),
                "{name}: {:?}",
                params.qualified
            );
            assert_eq!(
                params.software.as_deref(),
                Some(&["mf-ms".to_string()][..]),
                "{name}"
            );
            let (_job, report) = render(&fx.p, &params);
            assert_ms_mft(name, &report);
        }
    }

    /// 6E Task 33 (Task 32): a `video.encoder: "software"` template exports through Microsoft's
    /// MFT although the hardware MFTs passed.
    #[test]
    fn software_template_uses_mf_ms() {
        if !h264_or_skip("software_template_uses_mf_ms") {
            return;
        }
        let fx = two_cuts();
        let mut social = fin_media::export::template::fixture("social-9x16-1080p")
            .unwrap()
            .clone();
        social.video.encoder = EncoderChoice::Software;
        let mut p = params(&fx.p, "social-9x16-1080p", q("0"), q("1"));
        p.template = social;
        let params = planned(p, &answer(VideoCodec::H264, true));
        assert!(params.qualified.is_empty(), "{:?}", params.qualified);
        let (_job, report) = render(&fx.p, &params);
        assert_ms_mft("software", &report);
    }

    /// ±`amp` grain around mid grey, every plane, from the frame index alone (an LCG).
    fn grain(size: Size, i: u32, amp: u32) -> fin_media::testing::Yuv420 {
        let mut x = 0x2545_f491_u32 ^ i.wrapping_mul(0x9e37_79b9);
        let mut byte = move || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (128 + (x >> 16) % (2 * amp + 1) - amp) as u8
        };
        let (w, h) = (size.width as usize, size.height as usize);
        let chroma = w.div_ceil(2) * h.div_ceil(2);
        fin_media::testing::Yuv420 {
            width: size.width,
            height: size.height,
            y: (0..w * h).map(|_| byte()).collect(),
            u: (0..chroma).map(|_| byte()).collect(),
            v: (0..chroma).map(|_| byte()).collect(),
        }
    }

    /// 6E Task 35 (owner decision 2026-11-28; replaces Task 33's
    /// `heavy_grain_social_export_never_claims_its_level`): a social export (High 4.0) of a
    /// second of heavy grain (±48, kept by a CRF 8 source) through Microsoft's MFT breaks 4.0's
    /// reference decoder, so it either signals the level its stream fits (above 4.0, at most
    /// 5.1, with `LEVEL_RAISED`) or, past 5.1, fails `ENCODE_FAILED {reason: level, fits: null}`
    /// and leaves no file. Never 4.0.
    #[test]
    fn heavy_grain_social_export_signals_the_level_it_fits() {
        if !h264_or_skip("heavy_grain_social_export_signals_the_level_it_fits") {
            return;
        }
        let (_dir, root) = dir();
        let size = Size::new(1080, 1920);
        let path = root.join("grain.mp4");
        crate::render_support::av1_clip_crf(&path, size, q("30"), 30, 8, |i| grain(size, i, 48));
        let p = project(
            q("30"),
            size,
            vec![
                video("$g", &path, q("1")),
                clip("$c", "t1", q("0"), q("1"), "$g", q("0")),
            ],
        );
        let params = params(&p, "social-9x16-1080p", q("0"), q("1"));
        let job = crate::render_support::job(&p);
        let out = job.out().join("export.mp4");
        match &crate::render_support::run(&job, &params).end {
            crate::support::End::Result(v) => {
                let r: fin_media::jobs::render::RenderResult =
                    serde_json::from_value(v.clone()).unwrap();
                let written = super::assert_level_written("heavy_grain", &out, &r.report, 40);
                assert!((41..=51).contains(&written), "{written}");
            }
            crate::support::End::Error(e) => {
                eprintln!("heavy grain social export: {} {}", e.code, e.details);
                assert_eq!(
                    (e.code.as_str(), &e.details["reason"], &e.details["fits"]),
                    ("ENCODE_FAILED", &"level".into(), &serde_json::Value::Null),
                    "{e:?}"
                );
                assert_eq!(e.details["ceiling"], "5.1", "{e:?}");
                assert!(!out.exists(), "no file past 5.1");
            }
            e => panic!("{e:?}"),
        }
    }

    /// 6E Task 33 (replaces Task 21's `hardware_mft_never_chosen_for_export`): this machine has
    /// hardware H.264 encoder MFTs (its proxies use them), yet an export whose plan qualifies none
    /// is encoded by Microsoft's MFT: the worker opens no hardware encoder the plan does not list.
    #[test]
    fn unqualified_hardware_mft_never_chosen_for_export() {
        if !h264_or_skip("unqualified_hardware_mft_never_chosen_for_export") {
            return;
        }
        let report = fin_codecs::probe::capabilities();
        let hw = (report.encoders.iter())
            .any(|e| e.codec == VideoCodec::H264 && e.class == VendorClass::Gpu);
        if !hw {
            assert!(
                std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
                "FIN_REQUIRE_PLATFORM_CODECS=1 but no hardware H.264 encoder MFT here"
            );
            eprintln!("notice: no hardware H.264 encoder MFT here; skipped");
            return;
        }
        let fx = two_cuts();
        let params = params(&fx.p, "social-9x16-1080p", q("0"), q("1"));
        let (_job, report) = render(&fx.p, &params);
        assert_ms_mft("never_unqualified", &report);
    }
}

/// macOS (6E Task 20): H.264 exports through VideoToolbox (class `os`; on Apple silicon its
/// hardware encoder, so the job takes the `hwenc` pool), AAC through AudioToolbox, decoded back
/// by VideoToolbox for T5. The level the session signals is the one the export derives
/// (`fit::h264_level`, ITU-T H.264 Table A-1), never VideoToolbox's own choice.
#[cfg(target_os = "macos")]
mod macos_h264 {
    use fin_container::{CodecConfig, Demuxer};

    use super::*;
    use crate::render_support::{qualified, qualified_by_check};

    fn h264_or_skip(name: &str) -> bool {
        if !media_support::platform_gpu_or_skip(name) {
            return false;
        }
        let caps = fin_codecs::probe::capabilities();
        if (caps.encoders.iter())
            .any(|e| e.backend == "videotoolbox" && e.codec == fin_media::VideoCodec::H264)
        {
            return true;
        }
        assert!(
            std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
            "FIN_REQUIRE_PLATFORM_CODECS=1 but VideoToolbox encodes no H.264 here"
        );
        eprintln!("notice: {name}: VideoToolbox encodes no H.264 here; skipped");
        false
    }

    fn assert_videotoolbox(row: &str, report: &ExportReport) {
        let v = &report.video;
        assert_eq!(v.codec, fin_media::VideoCodec::H264, "{row}");
        assert_eq!(
            (v.encoder.as_str(), v.class, v.hw),
            ("videotoolbox", fin_media::backend::VendorClass::Os, true),
            "{row}: VideoToolbox on Apple silicon's H.264 encoder"
        );
        assert!(report.fell_back.is_empty(), "{row}: {:?}", report.fell_back);
        assert_eq!(report.audio.encoder, "audiotoolbox", "{row}");
    }

    /// `(profile_idc, level_idc)` of the export's `avcC` record and of the SPS inside it.
    fn avcc_levels(out: &Path) -> ((u8, u8), (u8, u8)) {
        let d = Demuxer::open(File::open(out).unwrap(), &Limits::default()).unwrap();
        let CodecConfig::Avc { avcc } = &d.video().unwrap().config else {
            panic!("not an avcC record: {:?}", d.video().unwrap().config);
        };
        // ISO/IEC 14496-15 5.3.3.1: version, profile, compatibility, level, length size,
        // the SPS count, then the first SPS's 16-bit length and its NAL unit (header byte,
        // profile_idc, constraint flags, level_idc).
        assert!(avcc.len() > 11 && avcc[5] & 0x1f >= 1, "{avcc:02x?}");
        assert_eq!(avcc[8] & 0x1f, 7, "the first parameter set is an SPS");
        ((avcc[1], avcc[3]), (avcc[9], avcc[11]))
    }

    /// 6E Task 34 (replaces Task 20's `t5_h264_videotoolbox_social`): this machine's real
    /// quality check runs on VideoToolbox's hardware H.264 encoder, the export of the social
    /// template takes it qualified (the report's `video.qualified` is the check's worst frame),
    /// and the file meets T5 with exact ids.
    #[test]
    fn t5_h264_vt_hardware_social() {
        if !h264_or_skip("t5_h264_vt_hardware_social") {
            return;
        }
        let fx = two_cuts();
        let params = qualified_by_check(params(&fx.p, "social-9x16-1080p", q("0"), q("4")));
        let q = (params.qualified.iter())
            .find(|q| q.backend == "videotoolbox")
            .expect("VideoToolbox passed this machine's check");
        let (job, report) = render(&fx.p, &params);
        assert_videotoolbox("social", &report);
        let got = report.video.qualified.expect("the report names the check");
        assert_eq!((got.psnr, got.ssim), (q.psnr, q.ssim));
        let out = job.out().join("export.mp4");
        t5("h264_vt_hardware_social", &fx, &params, &out, &report);
        ids_exact(&fx, &params, &out);
    }

    /// The `avcC` record and its SPS carry High profile (100) at the level the export derived
    /// and reported, or above it when its stream needs more (6E Task 35: the level it fits,
    /// with `LEVEL_RAISED`, [`super::assert_level_written`]): 4.0 derived for
    /// `social-9x16-1080p` (1080 × 1920 at 30 fps and 12 Mb/s: 8,160 macroblocks within 4.0's
    /// MaxFS 8,192 and 244,800 a second within its MaxMBPS 245,760), 5.1 for `master-16x9-2160p`
    /// (32,400 macroblocks: past 5.0's MaxFS 22,080, within 5.1's 36,864; 972,000 a second
    /// within 983,040). The numbers are Table A-1's, written out here.
    #[test]
    fn h264_level_signalled() {
        if !h264_or_skip("h264_level_signalled") {
            return;
        }
        let fx = two_cuts();
        for (template, idc) in [("social-9x16-1080p", 40), ("master-16x9-2160p", 51)] {
            let params = qualified(params(&fx.p, template, q("0"), q("1")));
            let (job, report) = render(&fx.p, &params);
            assert_videotoolbox(template, &report);
            let out = job.out().join("export.mp4");
            let written = super::assert_level_written(template, &out, &report, idc);
            let (record, sps) = avcc_levels(&out);
            assert_eq!(record, (100, written), "{template}: avcC profile and level");
            assert_eq!(
                sps,
                (100, written),
                "{template}: the SPS's profile and level"
            );
        }
    }
}
