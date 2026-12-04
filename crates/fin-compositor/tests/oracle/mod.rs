//! The software-adapter oracle (plan 8H Task 20, Decision 10; media spec §13.2): lavapipe on
//! Linux, WARP on Windows, opened with `force_fallback_adapter`, renders a plan; any other
//! adapter's render of it is compared with that one at T1 or, for an encoded export, T5. Pack
//! shaders have no CPU twin, so this is their oracle. These tests prove the harness against a
//! built-in that has one. Test-only (`--features oracle`); it fails, never skips, without a
//! software adapter, so run it where there is one (the `oracle` CI job).

mod adapter;
mod compare;

use std::collections::BTreeMap;
use std::path::PathBuf;

use fin_compositor::reference;
use fin_core::BlendMode;
use fin_core::eval::{EffectPlan, FramePlan, PlanValue};
use fin_media::Size;

use crate::common::chains::effect;
use crate::common::pictures::{Raster, Rasters, gradient, image_layer, plan};

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        params: BTreeMap::from([("radius".into(), PlanValue::Number(radius))]),
        ..effect("fxBlur", "blur")
    }
}

/// A gradient picture, drawn once plain and once through a built-in blur: the plan, its pictures.
fn blur_fixture(radius: Option<f64>) -> (FramePlan, Rasters) {
    let mut layer = image_layer("i1", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    if let Some(r) = radius {
        layer.effects = vec![blur(r)];
    }
    let pictures: BTreeMap<String, Raster> = BTreeMap::from([("g".into(), gradient(192, 108, 4))]);
    (plan(192, 108, vec![layer]), Rasters(pictures))
}

/// A scratch folder for one test's diff images, removed when it drops, a failed assertion included.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("fin-oracle-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn oracle_opens_software_adapter() {
    let oracle = adapter::open().unwrap_or_else(|e| panic!("no software adapter: {e}"));
    // The fallback request's adapter is a CPU adapter, and the compositor renders on that one.
    let info = oracle.gpu.info();
    assert!(info.software && info.device_type == "Cpu", "{info:?}");
    let expected = if cfg!(windows) { "dx12" } else { "vulkan" };
    assert_eq!(
        info.backend, expected,
        "lavapipe is Vulkan, WARP is D3D12 ({})",
        info.name
    );
}

#[test]
fn oracle_matches_builtin_blur_at_t1() {
    let mut oracle = adapter::open().expect("a software adapter");
    let out = Size::new(192, 108);
    // A failure of the two comparisons that must pass lands where CI looks (`FIN_ORACLE_DIFF_DIR`).
    let dir = compare::diff_dir();
    let (blurred, pictures) = blur_fixture(Some(18.0));
    let twin = reference::render(&blurred, &mut pictures.clone(), out);
    let got = oracle.render(&blurred, &mut pictures.clone(), out);
    assert_eq!(got.skipped, twin.skipped);
    let t1 = compare::check_t1(&dir, "blur", out, &twin.rgba8, &got.rgba8)
        .unwrap_or_else(|e| panic!("{e}"));
    eprintln!("blur on {}: {t1:?}", oracle.gpu.info().name);
    // T5 is looser than T1, so a render within T1 is within it.
    compare::check_t5(&dir, "blur", out, &twin.rgba8, &got.rgba8).unwrap_or_else(|e| panic!("{e}"));
    // The harness can fail: the blur changed the picture, so the plain render is not within T1 of
    // the blurred twin, and the comparison says so rather than passing whatever it is given.
    let (plain, pictures) = blur_fixture(None);
    let unblurred = oracle.render(&plain, &mut pictures.clone(), out);
    // The deliberate failure writes into a scratch folder of its own.
    let scratch = Scratch::new("blur-t1");
    let err = compare::check_t1(&scratch.0, "unblurred", out, &twin.rgba8, &unblurred.rgba8)
        .expect_err("a render without the blur is outside T1 of the blur's twin");
    assert!(err.contains("outside T1"), "{err}");
    assert!(scratch.0.join("unblurred-diff.png").is_file(), "{err}");
}

#[test]
fn oracle_reports_t5_failure_with_diff_image() {
    let size = Size::new(64, 64);
    let want = gradient(64, 64, 2).data;
    let scratch = Scratch::new("t5-failure");
    let dir = scratch.0.clone();
    // The same image passes, and writes no diff.
    compare::check_t5(&dir, "same", size, &want, &want).unwrap_or_else(|e| panic!("{e}"));
    assert!(!dir.exists(), "a pass writes nothing");
    // A 16 × 16 block of it inverted (a sixteenth of the picture) fails T5 and says where the
    // diff image is.
    let mut got = want.clone();
    for y in 24..40usize {
        for x in 24..40usize {
            let i = (y * 64 + x) * 4;
            for c in &mut got[i..i + 3] {
                *c = 255 - *c;
            }
        }
    }
    let err = compare::check_t5(&dir, "inverted block", size, &want, &got)
        .expect_err("an inverted block is outside T5");
    assert!(
        err.contains("outside T5") && err.contains("diff image"),
        "{err}"
    );
    let path = dir.join("inverted_block-diff.png");
    assert!(err.contains(path.to_str().unwrap()), "{err}");
    // The diff is a PNG of the picture's size, red where the images differ and not elsewhere.
    let mut reader =
        png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
            .read_info()
            .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (64, 64));
    let px = |x: usize, y: usize| &buf[(y * 64 + x) * 4..(y * 64 + x) * 4 + 3];
    let inside = px(32, 32);
    assert!(
        inside[0] > 200 && inside[0] > inside[1],
        "red inside the block: {inside:?}"
    );
    let outside = px(4, 4);
    assert_eq!(
        outside[0], outside[1],
        "grey outside the block: {outside:?}"
    );
    // Images of different sizes are far apart and have no pixel diff to write.
    let err = compare::check_t5(&dir, "sizes", size, &want, &want[..64 * 63 * 4])
        .expect_err("different sizes are outside T5");
    assert!(err.contains("no diff image"), "{err}");
}
