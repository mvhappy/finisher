//! The Windows GPU bench rows of 6B-2 Task 12 (`FIN_REQUIRE_D3D11VA=1`; a notice otherwise):
//! every VP9 vector equals libvpx's `.md5` (profile 2 where the GPU lists it); SVT-AV1 clips
//! equal dav1d decoded here (8-bit, quantiser matrices, 10-bit where listed, film grain,
//! global motion); real footage from `FIN_MEDIA_FIXTURES`; random access through
//! `FrameReader`. A stream that decoded T3-exact re-blesses its golden DXVA dump
//! (`tests/golden/dxva/`) when `FIN_BLESS_DXVA=1`, from the same filling the decode used.

use md5::{Digest, Md5};

use super::*;
use fin_codecs::RawFrame;
use fin_codecs::d3d11va::{D3d11vaCaps, SysHost, env_override};
use fin_codecs::fixture::{av1_clip_with, pattern_frame, zooming_frame};
use fin_codecs::testing::dxva::{bless, blessing};
use fin_media::{PixelFormat, Size};

fn required(what: &str) -> bool {
    let on = std::env::var("FIN_REQUIRE_D3D11VA").as_deref() == Ok("1");
    if !on {
        eprintln!("skipped {what}: set FIN_REQUIRE_D3D11VA=1 on the Windows GPU bench");
    }
    on
}

/// The capabilities of the adapter a decoder of `codec` at `depth` would run on.
fn caps(codec: VideoCodec, depth: u8) -> Option<D3d11vaCaps> {
    let over = env_override().unwrap();
    choose(&SysHost, None, over, codec, depth)
        .unwrap()
        .map(|c| c.caps)
}

fn golden(stream: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/dxva/{stream}.json"))
}

/// A frame's planes as samples, Y, U, V (P010's values shifted down), and its bit depth.
fn samples(f: &DecodedFrame) -> (u8, [Vec<u16>; 3]) {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let le = |p: &fin_codecs::Plane, y: usize, x: usize| {
        let i = y * p.stride + 2 * x;
        u16::from_le_bytes([p.data[i], p.data[i + 1]])
    };
    let byte = |p: &fin_codecs::Plane, y: usize, x: usize| u16::from(p.data[y * p.stride + x]);
    let grid = |rows: usize, cols: usize, s: &dyn Fn(usize, usize) -> u16| -> Vec<u16> {
        (0..rows)
            .flat_map(|y| (0..cols).map(move |x| (y, x)))
            .map(|(y, x)| s(y, x))
            .collect()
    };
    let [p0, p1, p2] = &f.planes;
    match f.format {
        PixelFormat::Nv12 => (
            8,
            [
                grid(h, w, &|y, x| byte(p0, y, x)),
                grid(ch, cw, &|y, x| byte(p1, y, 2 * x)),
                grid(ch, cw, &|y, x| byte(p1, y, 2 * x + 1)),
            ],
        ),
        PixelFormat::P010 => (
            10,
            [
                grid(h, w, &|y, x| le(p0, y, x) >> 6),
                grid(ch, cw, &|y, x| le(p1, y, 2 * x) >> 6),
                grid(ch, cw, &|y, x| le(p1, y, 2 * x + 1) >> 6),
            ],
        ),
        PixelFormat::I420 => (
            8,
            [
                grid(h, w, &|y, x| byte(p0, y, x)),
                grid(ch, cw, &|y, x| byte(p1, y, x)),
                grid(ch, cw, &|y, x| byte(p2, y, x)),
            ],
        ),
        PixelFormat::I420p10 => (
            10,
            [
                grid(h, w, &|y, x| le(p0, y, x)),
                grid(ch, cw, &|y, x| le(p1, y, x)),
                grid(ch, cw, &|y, x| le(p2, y, x)),
            ],
        ),
        other => panic!("{other:?} is not a 4:2:0 decode"),
    }
}

/// libvpx's MD5 of a frame (`md5_helper.h`): each plane's visible samples, Y, U, V; bytes
/// for 8-bit, 16-bit little-endian values above.
fn libvpx_md5(f: &DecodedFrame) -> String {
    let (depth, planes) = samples(f);
    let mut h = Md5::new();
    for s in planes.iter().flatten() {
        match depth {
            8 => h.update([*s as u8]),
            _ => h.update(s.to_le_bytes()),
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn t3_vp9_equals_libvpx_md5() {
    if !required("t3_vp9_equals_libvpx_md5") {
        return;
    }
    assert!(
        caps(VideoCodec::Vp9, 8).is_some(),
        "no adapter decodes VP9 profile 0"
    );
    let ten = caps(VideoCodec::Vp9, 10).is_some();
    let mut names: Vec<String> = (std::fs::read_dir(dir()).unwrap())
        .filter_map(|e| {
            e.unwrap()
                .file_name()
                .into_string()
                .unwrap()
                .strip_suffix(".webm")
                .map(str::to_string)
        })
        .filter(|n| !n.starts_with("vp91-"))
        .collect();
    names.sort();
    for name in names {
        if name.starts_with("vp92-") && !ten {
            eprintln!("{name}: skipped, no VP9 profile 2 here");
            continue;
        }
        let (track, packets) = vector(&name);
        let mut d = open_local(&SysHost, &DecoderConfig::new(&track)).unwrap();
        let frames = run(&mut *d, &packets).unwrap();
        let want = md5_lines(&name);
        assert_eq!(frames.len(), want.len(), "{name}");
        for (k, (f, (md5, size))) in frames.iter().zip(&want).enumerate() {
            assert_eq!((f.size.width, f.size.height), *size, "{name} frame {k}");
            assert_eq!(libvpx_md5(f), *md5, "{name} frame {k}");
        }
        if blessing() {
            bless(&golden(&name), &name, &vp9_pictures(&packets).unwrap()).unwrap();
        }
    }
}

/// A `FrameReader` decoding through D3D11VA only (no fallback hides a failure).
fn d3d11va_reader(file: Vec<u8>, codec: VideoCodec, depth: u8) -> FrameReader<Cursor<Vec<u8>>> {
    let caps =
        caps(codec, depth).unwrap_or_else(|| panic!("no adapter decodes {codec:?} {depth}-bit"));
    let probe = ProbeResult::new(
        vec![Arc::new(D3d11vaDecoderBackend::new(SysHost, caps))],
        vec![],
    );
    FrameReader::open(Cursor::new(file), &DemuxLimits::default(), &probe).unwrap()
}

/// The clip's samples, in decode order.
fn samples_of(file: &[u8]) -> Vec<Vec<u8>> {
    let mut demux = Demuxer::open(Cursor::new(file.to_vec()), &DemuxLimits::default()).unwrap();
    let track = demux.video().cloned().unwrap();
    (0..track.sample_count())
        .map(|i| {
            let mut buf = Vec::new();
            demux.read_sample(track.track, i as u32, &mut buf).unwrap();
            buf
        })
        .collect()
}

/// Every frame of `file` through D3D11VA equals dav1d's; the golden dump of `stream`, if
/// named, re-blessed with `FIN_BLESS_DXVA=1`. Returns the pictures' DXVA buffers.
fn equals_dav1d(
    stream: &str,
    file: Vec<u8>,
    depth: u8,
    bless_as: Option<&str>,
) -> Vec<fin_codecs::d3d11va::dxva::Assembled> {
    let mut a = d3d11va_reader(file.clone(), VideoCodec::Av1, depth);
    let mut b = FrameReader::open(
        Cursor::new(file.clone()),
        &DemuxLimits::default(),
        &ProbeResult::software_only(),
    )
    .unwrap();
    let n = a.table().len();
    assert!(n > 0, "{stream}");
    for i in 0..n {
        let x = samples(a.frame(i).unwrap());
        let y = samples(b.frame(i).unwrap());
        assert!(x == y, "{stream}: frame {i} differs from dav1d");
    }
    assert_eq!(a.backend().0, "d3d11va", "{stream}: decoded elsewhere");
    let pictures = av1_pictures(&samples_of(&file)).unwrap();
    if let (Some(name), true) = (bless_as, blessing()) {
        bless(&golden(name), name, &pictures).unwrap();
    }
    pictures
}

fn clip(spec: &ClipSpec, knobs: SvtKnobs, picture: impl FnMut(u32) -> RawFrame) -> Vec<u8> {
    av1_clip_with(spec, knobs, picture).unwrap()
}

#[test]
fn t3_av1_equals_dav1d() {
    if !required("t3_av1_equals_dav1d") {
        return;
    }
    // `tests/dxva_fill.rs`'s golden clip (keep the two specs equal).
    let golden_spec = ClipSpec {
        frames: 12,
        keyint: 12,
        ..ClipSpec::default()
    };
    let plain = |s: &ClipSpec| {
        let s = s.clone();
        move |i| pattern_frame(&s, i)
    };
    equals_dav1d(
        "svt-av1-8bit-320x180",
        clip(&golden_spec, SvtKnobs::default(), plain(&golden_spec)),
        8,
        Some("svt-av1-8bit-320x180"),
    );
    let long = ClipSpec {
        frames: 48,
        keyint: 24,
        ..ClipSpec::default()
    };
    equals_dav1d(
        "8bit-48",
        clip(&long, SvtKnobs::default(), plain(&long)),
        8,
        None,
    );
    let odd = ClipSpec {
        frames: 12,
        size: Size::new(330, 186),
        ..ClipSpec::default()
    };
    equals_dav1d(
        "8bit-330x186",
        clip(&odd, SvtKnobs::default(), plain(&odd)),
        8,
        None,
    );
    let qm = SvtKnobs {
        quant_matrix: true,
        ..SvtKnobs::default()
    };
    let p = equals_dav1d("qm", clip(&long, qm, plain(&long)), 8, None);
    assert!(
        p.iter().any(
            |a| matches!(&a.picture, DxvaPicture::Av1 { pic, .. } if pic.quantization.qm_y != 0xFF)
        ),
        "no quantiser matrix"
    );
    if caps(VideoCodec::Av1, 10).is_none() {
        eprintln!("10-bit AV1 skipped: no adapter lists it");
        return;
    }
    let ten = SvtKnobs {
        ten_bit: true,
        ..SvtKnobs::default()
    };
    let mut s10 = long.clone();
    s10.profile = Some(fin_media::jobs::Profile::Main10);
    equals_dav1d("10bit", clip(&long, ten, plain(&s10)), 10, None);
}

use fin_codecs::d3d11va::dxva::DxvaPicture;

/// Pattern frame `i` with value noise SVT-AV1's grain estimator models.
fn noisy(spec: &ClipSpec, i: u32) -> RawFrame {
    let mut f = pattern_frame(spec, i);
    let mut r = u64::from(i).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    for b in f.planes[0].data.iter_mut() {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        *b = (i32::from(*b) + (r % 25) as i32 - 12).clamp(16, 235) as u8;
    }
    f
}

#[test]
fn t3_av1_film_grain_equals_dav1d() {
    if !required("t3_av1_film_grain_equals_dav1d") {
        return;
    }
    // The driver writes the grained picture to the target and keeps the grain-free reference
    // (Decision 7, revision 5); dav1d applies the grain too.
    let spec = ClipSpec {
        frames: 24,
        keyint: 24,
        ..ClipSpec::default()
    };
    let knobs = SvtKnobs {
        film_grain: 20,
        ..SvtKnobs::default()
    };
    let s = spec.clone();
    let p = equals_dav1d("grain", clip(&spec, knobs, move |i| noisy(&s, i)), 8, None);
    let grained = p
        .iter()
        .filter(
            |a| matches!(&a.picture, DxvaPicture::Av1 { pic, .. } if pic.film_grain.apply_grain),
        )
        .count();
    assert!(grained > 0, "no frame applies grain");
}

#[test]
fn t3_av1_global_motion_equals_dav1d() {
    if !required("t3_av1_global_motion_equals_dav1d") {
        return;
    }
    // Issue #280: a clip with global motion (PATCHES.md 13 fixed its parsing).
    let spec = ClipSpec {
        frames: 24,
        keyint: 24,
        preset: 4,
        ..ClipSpec::default()
    };
    let s = spec.clone();
    let p = equals_dav1d(
        "global-motion",
        clip(&spec, SvtKnobs::default(), move |i| zooming_frame(&s, i)),
        8,
        None,
    );
    let warped = p.iter().filter(|a| matches!(&a.picture, DxvaPicture::Av1 { pic, .. } if pic.frame_refs.iter().any(|r| r.wmtype != 0))).count();
    assert!(warped > 0, "the clip has no global motion");
}

#[test]
fn t3_real_footage() {
    if !required("t3_real_footage") {
        return;
    }
    let Some(root) = std::env::var_os("FIN_MEDIA_FIXTURES") else {
        eprintln!("skipped t3_real_footage: FIN_MEDIA_FIXTURES is not set");
        return;
    };
    let dir = PathBuf::from(root).join("video");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("skipped t3_real_footage: {} is missing", dir.display());
        return;
    };
    let mut seen = 0;
    for e in entries {
        let path = e.unwrap().path();
        let Ok(file) = std::fs::read(&path) else {
            continue;
        };
        let Ok(demux) = Demuxer::open(Cursor::new(file.clone()), &DemuxLimits::default()) else {
            continue;
        };
        let Some(track) = demux.video().cloned() else {
            continue;
        };
        let s = StreamDesc::of(&track);
        if !matches!(s.codec, VideoCodec::Vp9 | VideoCodec::Av1)
            || caps(s.codec, s.bit_depth).is_none()
        {
            continue;
        }
        seen += 1;
        let reference = match s.codec {
            VideoCodec::Av1 => Some(ProbeResult::software_only()),
            _ if fin_codecs::mf::decodes(VideoCodec::Vp9) => Some(fin_codecs::mf::platform(None)),
            _ => None,
        };
        let mut a = d3d11va_reader(file.clone(), s.codec, s.bit_depth);
        let mut b = reference
            .map(|r| FrameReader::open(Cursor::new(file), &DemuxLimits::default(), &r).unwrap());
        let n = a.table().len().min(120);
        for i in 0..n {
            let x = samples(a.frame(i).unwrap());
            if let Some(b) = b.as_mut() {
                assert!(
                    x == samples(b.frame(i).unwrap()),
                    "{}: frame {i}",
                    path.display()
                );
            }
        }
        assert_eq!(a.backend().0, "d3d11va", "{}", path.display());
        let against = b
            .as_ref()
            .map_or("nothing (no VP9 extension)", |b| b.backend().0);
        eprintln!("{}: {n} frames, compared with {against}", path.display());
    }
    if seen == 0 {
        eprintln!(
            "t3_real_footage: no VP9 or AV1 file under {}",
            dir.display()
        );
    }
}

#[test]
fn random_access_through_frame_reader() {
    if !required("random_access_through_frame_reader") {
        return;
    }
    // A 30-frame GOP: seeks to its first, a middle and its last frame decode from the key.
    let file = pattern_clip(&ClipSpec {
        frames: 30,
        keyint: 30,
        ..ClipSpec::default()
    })
    .unwrap();
    let mut r = d3d11va_reader(file, VideoCodec::Av1, 8);
    for i in [0, 17, 29, 17, 0, 29] {
        let f = r.frame(i).unwrap();
        assert_eq!(
            fin_media::testing::read_id_y(&f.planes[0].data, 320, 180),
            Some(i as u32),
            "frame {i}"
        );
    }
    assert_eq!(r.backend().0, "d3d11va");
}
