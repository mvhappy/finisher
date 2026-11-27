//! `--t5-pngs <file.mp4> <n> <reference.png> […]` (6E Task 19): T5 of an export's frames against
//! reference PNGs of the timeline's picture, for exports whose layers this example's own provider
//! does not draw (the `layers` scenario: the PNGs come from `fin-workers media --replay
//! --reference`, the CPU reference over the worker's own pictures). Each PNG is placed in the
//! export's frame by `letterbox::frame_nv12` (the viewport fitted from the PNG's size to the
//! decoded frame's, `fit_inside`, as the worker places its picture), then frame `n` is compared:
//! PSNR over Y, U and V pooled and SSIM over Y, as the worker's verification measures. Prints
//! `{"frames": [{"n", "psnr", "ssim"}], "decoded"}`.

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

pub fn run(args: &[String]) {
    let Some((file, rest)) = args.split_first() else {
        fail("--t5-pngs needs <file.mp4> then <n> <reference.png> pairs");
    };
    if rest.is_empty() || !rest.len().is_multiple_of(2) {
        fail("--t5-pngs needs <n> <reference.png> pairs");
    }
    let open = |caps: &ProbeResult| {
        let f = File::open(file).unwrap_or_else(|e| fail(&format!("{file}: {e}")));
        FrameReader::open(f, &Limits::default(), caps)
    };
    let mut decoded = match open(&ProbeResult::software_only()) {
        Err(e) if e.code == "CODEC_UNAVAILABLE" => open(&fin_codecs::probe::backends()),
        other => other,
    }
    .unwrap_or_else(|e| fail(&format!("{file}: {}", e.code)));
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
