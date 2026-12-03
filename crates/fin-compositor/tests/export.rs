//! The export's frame (6E plan Decision 7, Task 10): the CPU NV12 conversion of a render
//! (`export_nv12::from_rgba8`, `nv12`'s own maths on scoped threads) and the letterbox pad into
//! the template's frame (`letterbox`), checked against `nv12::from_rgb`, the T0 goldens (which
//! the export pass never changes) and, on the adapter `FIN_GPU` picks, the GPU render (T1).

use crate::common;

use std::collections::{BTreeMap, HashMap};

use common::{Case, Patterns, cases};
use fin_compositor::compare::{passes, t1};
use fin_compositor::export_nv12::{from_rgba8, from_rgba8_threads};
use fin_compositor::letterbox::{frame_nv12, pad_nv12, pad_rgba};
use fin_compositor::{Nv12Frame, nv12, reference};
use fin_media::export::fit::{Viewport, fit_inside};
use fin_media::{RENDER_VERSION, Size};
use serde::Deserialize;

/// `rgba` as the R′G′B′ `nv12::from_rgb` takes (each code over 255).
fn rgb_of(rgba: &[u8]) -> Vec<[f32; 3]> {
    rgba.chunks(4)
        .map(|p| [0, 1, 2].map(|i| f32::from(p[i]) / 255.0))
        .collect()
}

/// A deterministic RGBA picture with every code in use (alpha 255).
fn noise(size: Size, seed: u32) -> Vec<u8> {
    let mut s = seed.wrapping_mul(2_654_435_761).max(1);
    let mut out = Vec::with_capacity((size.width * size.height * 4) as usize);
    for _ in 0..size.width * size.height {
        for _ in 0..3 {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            out.push((s >> 24) as u8);
        }
        out.push(255);
    }
    out
}

fn reference_rgba(c: &Case, out: Size) -> Vec<u8> {
    let mut src = Patterns {
        sources: &c.sources,
        cache: HashMap::new(),
    };
    reference::render(&c.plan, &mut src, out).rgba8
}

#[test]
fn export_nv12_equals_nv12_from_rgb() {
    for c in cases() {
        let out = c.size();
        let rgba = reference_rgba(&c, out);
        let want = nv12::from_rgb(&rgb_of(&rgba), out);
        assert_eq!(
            from_rgba8_threads(&rgba, out, 1),
            want,
            "{}: one thread",
            c.name
        );
        assert_eq!(
            from_rgba8_threads(&rgba, out, 7),
            want,
            "{}: seven threads",
            c.name
        );
        assert_eq!(from_rgba8(&rgba, out), want, "{}: the default", c.name);
    }
    // Odd sizes (the last chroma row and column cover one luma line) and more threads than rows.
    for (w, h) in [(1, 1), (3, 5), (17, 9), (64, 2)] {
        let size = Size::new(w, h);
        let rgba = noise(size, w * 31 + h);
        let want = nv12::from_rgb(&rgb_of(&rgba), size);
        for threads in [1, 2, 64] {
            assert_eq!(
                from_rgba8_threads(&rgba, size, threads),
                want,
                "{w}x{h} on {threads}"
            );
        }
    }
}

#[test]
fn nv12_bt709_limited() {
    // A grey ramp: Y = 16 + 219·v/255 (rounded half to even), U = V = 128.
    let size = Size::new(256, 2);
    let mut rgba = Vec::new();
    for _ in 0..2 {
        for v in 0..=255u8 {
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let f = from_rgba8(&rgba, size);
    for v in 0..=255usize {
        let want = (16.0 + 219.0 * (v as f64) / 255.0).round_ties_even() as u8;
        assert_eq!(f.y[v], want, "grey {v}");
        assert_eq!(f.y[256 + v], f.y[v]);
    }
    assert_eq!(
        (f.y[0], f.y[255]),
        (16, 235),
        "black and white at the limited range's ends"
    );
    assert!(f.uv.iter().all(|&c| c == 128), "grey has no chroma");
    // The same codes as the reference's own conversion (`nv12::from_rgb`).
    assert_eq!(f, nv12::from_rgb(&rgb_of(&rgba), size));
    // BT.709's primaries: pure red, green and blue.
    for (rgb, y, u, v) in [
        ([255, 0, 0], 63, 102, 240),
        ([0, 255, 0], 173, 42, 26),
        ([0, 0, 255], 32, 240, 118),
    ] {
        let px: Vec<u8> = (0..4).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
        let f = from_rgba8(&px, Size::new(2, 2));
        assert_eq!((f.y[0], f.uv[0], f.uv[1]), (y, u, v), "{rgb:?}");
    }
}

/// The 1920 × 1080 picture's size inside a 1080 × 1920 frame, and that frame's viewport.
fn portrait() -> Viewport {
    fit_inside(Size::new(1920, 1080), Size::new(1080, 1920))
}

#[test]
fn letterbox_pad_exact() {
    let vp = portrait();
    assert_eq!(
        (vp.x, vp.y, vp.width, vp.height),
        (0, 656, 1080, 608),
        "a 16:9 picture centred in 9:16"
    );
    let picture = from_rgba8(&noise(vp.picture(), 7), vp.picture());
    let padded = pad_nv12(&picture, &vp);
    assert_eq!(padded.size, vp.frame);
    let (fw, pw) = (vp.frame.width as usize, vp.width as usize);
    assert_eq!(padded.y.len(), fw * vp.frame.height as usize);
    assert_eq!(
        padded.uv.len(),
        2 * (fw / 2) * (vp.frame.height as usize / 2)
    );
    for row in 0..vp.frame.height as usize {
        let line = &padded.y[row * fw..(row + 1) * fw];
        let inside = (vp.y as usize..(vp.y + vp.height) as usize).contains(&row);
        if inside {
            let r = row - vp.y as usize;
            assert_eq!(line, &picture.y[r * pw..(r + 1) * pw], "luma row {row}");
        } else {
            assert!(line.iter().all(|&c| c == 16), "bar luma row {row}");
        }
    }
    let (cy, ch) = (vp.y as usize / 2, vp.height as usize / 2);
    for row in 0..vp.frame.height as usize / 2 {
        let line = &padded.uv[row * fw..(row + 1) * fw];
        if (cy..cy + ch).contains(&row) {
            let r = row - cy;
            assert_eq!(line, &picture.uv[r * pw..(r + 1) * pw], "chroma row {row}");
        } else {
            assert!(line.iter().all(|&c| c == 128), "bar chroma row {row}");
        }
    }
    // The RGBA pad: opaque black bars, the picture's rows byte-equal.
    let rgba = noise(vp.picture(), 9);
    let framed = pad_rgba(&rgba, vp.picture(), &vp);
    assert_eq!(framed.len(), fw * vp.frame.height as usize * 4);
    for row in 0..vp.frame.height as usize {
        let line = &framed[row * fw * 4..(row + 1) * fw * 4];
        if (vp.y as usize..(vp.y + vp.height) as usize).contains(&row) {
            let r = row - vp.y as usize;
            assert_eq!(line, &rgba[r * pw * 4..(r + 1) * pw * 4], "rgba row {row}");
        } else {
            assert!(
                line.chunks(4).all(|p| p == [0, 0, 0, 255]),
                "bar rgba row {row}"
            );
        }
    }
    // An equal aspect pads nothing.
    let same = fit_inside(Size::new(1920, 1080), Size::new(1280, 720));
    assert!(!same.has_bars());
    let p = from_rgba8(&noise(same.picture(), 3), same.picture());
    assert_eq!(pad_nv12(&p, &same), p);
}

#[test]
fn letterbox_offsets_even() {
    let frames = [
        (1080, 1920),
        (1920, 1080),
        (1280, 720),
        (720, 1280),
        (64, 64),
        (3840, 2160),
    ];
    for tw in (2..=4096).step_by(97) {
        for th in (2..=4096).step_by(89) {
            for (fw, fh) in frames {
                let vp = fit_inside(Size::new(tw, th), Size::new(fw, fh));
                assert!(
                    vp.x.is_multiple_of(2) && vp.y.is_multiple_of(2),
                    "{tw}x{th} in {fw}x{fh}: {vp:?}"
                );
                assert!(
                    vp.width.is_multiple_of(2) && vp.height.is_multiple_of(2),
                    "{vp:?}"
                );
                assert!(vp.x + vp.width <= fw && vp.y + vp.height <= fh, "{vp:?}");
            }
        }
    }
    // Even offsets keep the chroma sites: the picture's chroma sample (k, j) lands on the
    // frame's (x/2 + k, y/2 + j).
    let vp = fit_inside(Size::new(640, 480), Size::new(1280, 720));
    assert!(vp.x > 0 && vp.y == 0, "a pillarbox: {vp:?}");
    let picture = from_rgba8(&noise(vp.picture(), 11), vp.picture());
    let padded = pad_nv12(&picture, &vp);
    let (fcw, pcw) = (vp.frame.width as usize / 2, vp.width as usize / 2);
    for j in 0..vp.height as usize / 2 {
        for k in 0..pcw {
            let at = (j + vp.y as usize / 2) * fcw + k + vp.x as usize / 2;
            assert_eq!(
                padded.uv[2 * at..2 * at + 2],
                picture.uv[2 * (j * pcw + k)..][..2]
            );
        }
    }
}

#[test]
#[should_panic(expected = "even")]
fn letterbox_refuses_an_odd_offset() {
    let vp = Viewport {
        frame: Size::new(64, 64),
        x: 1,
        y: 0,
        width: 32,
        height: 64,
    };
    let picture = Nv12Frame {
        size: vp.picture(),
        y: vec![0; 32 * 64],
        uv: vec![0; 32 * 32],
    };
    pad_nv12(&picture, &vp);
}

/// `frame_nv12` is the one frame function the encoder's input and the T5 oracle share: the
/// picture padded in RGBA, then converted (Decision 7), byte for byte, for a letterbox and a
/// pillarbox alike; its bars are exact black and its picture rows `from_rgba8`'s wherever the
/// chroma filter does not reach a bar.
#[test]
fn frame_nv12_pads_then_converts() {
    for (timeline, frame) in [
        ((1920, 1080), (1080, 1920)),
        ((1080, 1920), (1920, 1080)),
        ((640, 480), (1280, 720)),
        ((1280, 720), (1920, 1080)),
    ] {
        let vp = fit_inside(
            Size::new(timeline.0, timeline.1),
            Size::new(frame.0, frame.1),
        );
        let rgba = noise(vp.picture(), timeline.0);
        let framed = frame_nv12(&rgba, vp.picture(), &vp);
        let oracle = from_rgba8(&pad_rgba(&rgba, vp.picture(), &vp), vp.frame);
        assert_eq!(framed, oracle, "{vp:?}: pad, then convert");
        // Luma is per pixel: the picture's rows are its own conversion's, the bars 16.
        let picture = from_rgba8(&rgba, vp.picture());
        let (fw, pw) = (vp.frame.width as usize, vp.width as usize);
        for row in 0..vp.frame.height as usize {
            let line = &framed.y[row * fw..(row + 1) * fw];
            let r = row.wrapping_sub(vp.y as usize);
            if r < vp.height as usize {
                let (x, w) = (vp.x as usize, pw);
                assert_eq!(
                    &line[x..x + w],
                    &picture.y[r * pw..(r + 1) * pw],
                    "row {row}"
                );
                assert!(line[..x].iter().chain(&line[x + w..]).all(|&c| c == 16));
            } else {
                assert!(line.iter().all(|&c| c == 16), "bar row {row}");
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    render_version: u32,
    hashes: BTreeMap<String, String>,
}

/// The export renders the plan at the fitted size with the unchanged compositors and pads
/// afterwards (Decision 7), so `RENDER_VERSION` stays and every T0 golden still holds.
#[test]
fn existing_t0_unchanged() {
    let golden: Golden = serde_json::from_str(include_str!("golden/t0.json")).unwrap();
    assert_eq!(golden.render_version, RENDER_VERSION);
    let mut got = BTreeMap::new();
    for c in cases() {
        let rgba = reference_rgba(&c, c.size());
        got.insert(c.name.clone(), blake3::hash(&rgba).to_hex().to_string());
    }
    assert_eq!(got, golden.hashes);
}

#[cfg(not(target_os = "wasi"))]
#[test]
fn letterbox_reference_matches_gpu_t1() {
    use fin_compositor::{AdapterChoice, Compositor, Gpu};
    let gpu = match Gpu::new(AdapterChoice::from_env().expect("FIN_GPU")) {
        Ok(g) => g,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter: {e}"
            );
            eprintln!("notice: no GPU adapter, skipping ({e})");
            return;
        }
    };
    let mut compositor = Compositor::new(&gpu);
    let all = cases();
    let picked = [
        "single-clip",
        "contain-16x9-in-9x16",
        "contain-9x16-in-16x9",
    ];
    for c in all.iter().filter(|c| picked.contains(&c.name.as_str())) {
        // Each case's picture inside a frame of the other orientation: bars either way.
        let (w, h) = (c.out[0], c.out[1]);
        let frame = Size::new((h + 1) & !1, (w + 1) & !1);
        let vp = fit_inside(c.size(), frame);
        assert!(vp.has_bars(), "{}: {vp:?}", c.name);
        let reference = reference_rgba(c, vp.picture());
        let mut src = c.patterns();
        let rendered = compositor
            .render(&gpu, &c.plan, &mut src, vp.picture())
            .unwrap()
            .rgba8;
        // T1 on the pictures themselves (the bars would only dilute it), and the bars exact.
        let m = t1(&reference, &rendered);
        assert!(passes(&m), "{}: T1 {m:?}", c.name);
        let (a, b) = (
            pad_rgba(&reference, vp.picture(), &vp),
            pad_rgba(&rendered, vp.picture(), &vp),
        );
        let (fw, x0, x1) = (vp.frame.width, vp.x, vp.x + vp.width);
        let (y0, y1) = (vp.y, vp.y + vp.height);
        for (i, (p, q)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
            let (x, y) = (i as u32 % fw, i as u32 / fw);
            if !(x0..x1).contains(&x) || !(y0..y1).contains(&y) {
                assert!(
                    p == [0, 0, 0, 255] && q == [0, 0, 0, 255],
                    "{}: bar at {x},{y}",
                    c.name
                );
            }
        }
        // The frames each side hands on, through the one frame function: the encoder's input
        // (the GPU render) and the oracle's (the reference) differ by no more than T1 allows
        // per code, over the whole frame.
        let encoder = frame_nv12(&rendered, vp.picture(), &vp);
        let oracle = frame_nv12(&reference, vp.picture(), &vp);
        assert_eq!(
            oracle,
            from_rgba8(&a, vp.frame),
            "the oracle pads, then converts"
        );
        for (plane, x, y) in [
            ("y", &encoder.y, &oracle.y),
            ("uv", &encoder.uv, &oracle.uv),
        ] {
            let d: Vec<u8> = x.iter().zip(y).map(|(p, q)| p.abs_diff(*q)).collect();
            let over = d.iter().filter(|&&d| d > 2).count();
            let max = d.iter().copied().max().unwrap_or(0);
            assert!(
                max <= 8 && over as f64 <= 0.001 * d.len() as f64,
                "{}: {plane}: max {max}, {over} codes over 2",
                c.name
            );
        }
        // Equal RGBA in, equal bytes out: the encoder's input is the oracle's picture.
        assert_eq!(frame_nv12(&reference, vp.picture(), &vp), oracle);
    }
}

/// A masked export frame (arch D47, #314): eval corpus project 25 (a feathered shape, a
/// two-matte fold, a track matte by luma, masks in two nested instances) at each of its
/// frames, as the export hands it on: the oracle's NV12 is `nv12::from_rgb` of the reference,
/// and the encoder's input (the GPU render, `FIN_GPU`) is within T1 of it per code.
#[test]
fn masked_export_frame_matches_the_reference() {
    use common::corpus::Corpus;
    use fin_core::eval::eval_frame;
    use fin_core::{Rational, upcast_snapshot};

    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../fin-core/tests/eval_corpus/projects/25-mask-list.json"
    ))
    .unwrap();
    let project = upcast_snapshot(case["project"].clone()).unwrap();
    let times: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
    #[cfg(not(target_os = "wasi"))]
    let mut gpu = {
        use fin_compositor::{AdapterChoice, Compositor, Gpu};
        match Gpu::new(AdapterChoice::from_env().expect("FIN_GPU")) {
            Ok(g) => {
                let c = Compositor::new(&g);
                Some((g, c))
            }
            Err(e) => {
                assert!(
                    std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                    "FIN_REQUIRE_GPU=1 but there is no adapter: {e}"
                );
                eprintln!("notice: no GPU adapter, the reference half only ({e})");
                None
            }
        }
    };
    let mut masked = 0;
    for t in times {
        let plan = eval_frame(&project, "tl1", t, None).unwrap();
        masked +=
            usize::from(plan.layers.iter().any(|l| !l.masks.is_empty()) && !plan.mattes.is_empty());
        let out = Size::new(plan.resolution.width / 10, plan.resolution.height / 10);
        let r = reference::render(&plan, &mut Corpus::new(&project), out);
        assert!(r.skipped.is_empty(), "{t}: {:?}", r.skipped);
        let oracle = from_rgba8(&r.rgba8, out);
        assert_eq!(oracle, nv12::from_rgb(&rgb_of(&r.rgba8), out), "{t}");
        #[cfg(not(target_os = "wasi"))]
        if let Some((g, c)) = gpu.as_mut() {
            let got = c.render(g, &plan, &mut Corpus::new(&project), out).unwrap();
            assert_eq!(got.skipped, r.skipped, "{t}");
            let m = t1(&r.rgba8, &got.rgba8);
            assert!(passes(&m), "{t}: T1 {m:?}");
            let encoder = from_rgba8(&got.rgba8, out);
            for (plane, x, y) in [
                ("y", &encoder.y, &oracle.y),
                ("uv", &encoder.uv, &oracle.uv),
            ] {
                let d: Vec<u8> = x.iter().zip(y).map(|(p, q)| p.abs_diff(*q)).collect();
                let over = d.iter().filter(|&&d| d > 2).count();
                let max = d.iter().copied().max().unwrap_or(0);
                assert!(
                    max <= 8 && over as f64 <= 0.001 * d.len() as f64,
                    "{t}: {plane}: max {max}, {over} codes over 2"
                );
            }
        }
    }
    assert!(
        masked >= 3,
        "frames with a mask list and a track matte: {masked}"
    );
}
