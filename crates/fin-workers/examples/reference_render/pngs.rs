//! `--t5-pngs <file.mp4> <n> <reference.png> […]` (6E Task 19): T5 of an export's frames against
//! reference PNGs of the timeline's picture, for exports whose layers this example's own provider
//! does not draw (the `layers` scenario: the PNGs come from `fin-workers media --replay
//! --reference`, the CPU reference over the worker's own pictures). Each PNG is placed in the
//! export's frame by `letterbox::frame_nv12` (the viewport fitted from the PNG's size to the
//! decoded frame's, `fit_inside`, as the worker places its picture), then frame `n` is compared:
//! PSNR over Y, U and V pooled and SSIM over Y, as the worker's verification measures. Prints
//! `{"frames": [{"n", "psnr", "ssim"}], "decoded"}`.
//!
//! `--regions <file.mp4> <n>:<x>,<y>,<w>,<h> […]` decodes an export and prints the mean Y, U and V
//! of each listed rectangle of frame `n` (`{"regions": [{"n", "rect", "y", "u", "v"}]}`, chroma
//! over the rectangle's 2×2-subsampled cells): a coarse check that a layer is drawn there.

use std::fs::File;
use std::path::PathBuf;

use fin_codecs::{FrameReader, ProbeResult};
use fin_compositor::letterbox;
use fin_container::Limits;
use fin_media::export::fit::fit_inside;
use fin_media::quality::{psnr_nv12, ssim_luma};
use serde_json::json;

use crate::export::{grey, nv12_of};
use crate::{fail, read_png};

/// The export at `file`, opened for decoding (the software decoders, else this machine's).
fn open_export(file: &str) -> FrameReader<File> {
    let open = |caps: &ProbeResult| {
        let f = File::open(file).unwrap_or_else(|e| fail(&format!("{file}: {e}")));
        FrameReader::open(f, &Limits::default(), caps)
    };
    match open(&ProbeResult::software_only()) {
        Err(e) if e.code == "CODEC_UNAVAILABLE" => open(&fin_codecs::probe::backends()),
        other => other,
    }
    .unwrap_or_else(|e| fail(&format!("{file}: {}", e.code)))
}

/// `--regions` (module docs).
pub fn regions(args: &[String]) {
    let Some((file, rest)) = args.split_first() else {
        fail("--regions needs <file.mp4> then <n>:<x>,<y>,<w>,<h>…");
    };
    let mut decoded = open_export(file);
    let mut out = Vec::new();
    for spec in rest {
        let parse = || -> Option<(usize, [u32; 4])> {
            let (n, r) = spec.split_once(':')?;
            let v: Vec<u32> = r
                .split(',')
                .map(|x| x.parse().ok())
                .collect::<Option<_>>()?;
            Some((n.parse().ok()?, v.try_into().ok()?))
        };
        let (i, [x, y, w, h]) = parse().unwrap_or_else(|| fail(&format!("region {spec:?}")));
        let f = nv12_of(
            decoded
                .frame(i)
                .unwrap_or_else(|e| fail(&format!("frame {i}: {}", e.code))),
        );
        let fw = f.size.width as usize;
        if x + w > f.size.width || y + h > f.size.height || w < 2 || h < 2 {
            fail(&format!(
                "region {spec:?} is outside the {:?} frame",
                f.size
            ));
        }
        let (mut sy, mut su, mut sv, mut ny, mut nc) = (0u64, 0u64, 0u64, 0u64, 0u64);
        for r in y..y + h {
            for c in x..x + w {
                sy += u64::from(f.y[r as usize * fw + c as usize]);
                ny += 1;
            }
        }
        let cw = fw.div_ceil(2);
        for r in (y / 2)..((y + h) / 2) {
            for c in (x / 2)..((x + w) / 2) {
                let at = (r as usize * cw + c as usize) * 2;
                su += u64::from(f.uv[at]);
                sv += u64::from(f.uv[at + 1]);
                nc += 1;
            }
        }
        let mean = |s: u64, n: u64| s as f64 / n.max(1) as f64;
        out.push(json!({ "n": i, "rect": [x, y, w, h], "y": mean(sy, ny), "u": mean(su, nc), "v": mean(sv, nc) }));
    }
    println!("{}", json!({ "regions": out }));
}

pub fn run(args: &[String]) {
    let Some((file, rest)) = args.split_first() else {
        fail("--t5-pngs needs <file.mp4> then <n> <reference.png> pairs");
    };
    if rest.is_empty() || !rest.len().is_multiple_of(2) {
        fail("--t5-pngs needs <n> <reference.png> pairs");
    }
    let mut decoded = open_export(file);
    let n = decoded.table().len();
    let mut frames = Vec::new();
    for pair in rest.chunks(2) {
        let i: usize = pair[0]
            .parse()
            .unwrap_or_else(|_| fail(&format!("frame {:?}", pair[0])));
        if i >= n {
            fail(&format!("frame {i} of {n}"));
        }
        let got = nv12_of(
            decoded
                .frame(i)
                .unwrap_or_else(|e| fail(&format!("frame {i}: {}", e.code))),
        );
        let (size, rgba) = read_png(&PathBuf::from(&pair[1]));
        let vp = fit_inside(size, got.size);
        if vp.picture() != size {
            fail(&format!(
                "the reference {size:?} does not fill the frame {:?}'s picture",
                got.size
            ));
        }
        let want = letterbox::frame_nv12(&rgba, size, &vp);
        let psnr = psnr_nv12(got.size, &got.y, &got.uv, &want.y, &want.uv);
        let ssim = ssim_luma(&grey(&got.y), &grey(&want.y), got.size.width);
        frames.push(json!({ "n": i, "psnr": psnr.is_finite().then_some(psnr), "ssim": ssim }));
    }
    println!("{}", json!({ "frames": frames, "decoded": n }));
}
