//! Raster limits are checked before anything is drawn (6D Task 19 review, S3): a model-valid
//! style whose bitmap would pass `MAX_RASTER_PIXELS` is refused with `MEDIA_LIMIT
//! {limit: captionRaster, value}` while the raster has allocated almost nothing.
//!
//! The allocator below counts this thread's live bytes while a test arms it, and refuses any
//! one allocation over [`GUARD`] (so a regression aborts the test instead of allocating
//! gigabytes on a shared host).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

use fin_captions::{FontBytes, MAX_RASTER_PIXELS, Scaled, raster, shaped_text};
use fin_core::eval::{CaptionPaint, CaptionPlan, PaintBox, PaintStroke, WordPlan};
use fin_core::layout::{Align, FaceRef, Measured, TextMeasurer, TextRequest, TextStyle};
use fin_core::time::Rational;
use fin_text::Measurer;
use sha2::{Digest, Sha256};

/// The largest single allocation an armed thread may make.
const GUARD: usize = 64 * 1024 * 1024;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: forwards to the system allocator; the bookkeeping touches only const-initialised
// thread locals, which never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ARMED.with(Cell::get) {
            if layout.size() > GUARD {
                return std::ptr::null_mut();
            }
            let live = LIVE.with(|l| {
                l.set(l.get() + layout.size());
                l.get()
            });
            PEAK.with(|p| p.set(p.get().max(live)));
        }
        // SAFETY: the caller's layout, unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ARMED.with(Cell::get) {
            LIVE.with(|l| l.set(l.get().saturating_sub(layout.size())));
        }
        // SAFETY: `ptr` came from `alloc` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Runs `f` armed and returns its result and the peak of live bytes it reached.
fn guarded<T>(f: impl FnOnce() -> T) -> (T, usize) {
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    ARMED.with(|a| a.set(true));
    let out = f();
    ARMED.with(|a| a.set(false));
    (out, PEAK.with(Cell::get))
}

#[derive(Default)]
struct MapBytes(BTreeMap<String, Arc<[u8]>>);

impl FontBytes for MapBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

/// "Hello caption world" in `TestSans` at `size` px, wrapped at 300 px × size / 48.
fn prepare(size: f64, paint: CaptionPaint) -> (CaptionPlan, fin_text::ShapedText, MapBytes) {
    let data = fin_testfonts::test_sans();
    let sha: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut bytes = MapBytes::default();
    bytes.0.insert(sha.clone(), data.into());
    let bytes = Arc::new(bytes);
    let words = ["Hello", "caption", "world"];
    let req = TextRequest {
        words: words.iter().map(|w| w.to_string()).collect(),
        style: TextStyle {
            family: "TestSans".into(),
            weight: 400,
            italic: false,
            size,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Center,
        },
        faces: vec![FaceRef {
            sha256: sha,
            face: 0,
            family: "TestSans".into(),
            weight: 400,
            italic: false,
        }],
        max_width: Some(300.0 * size / 48.0),
        max_lines: None,
    };
    let m = Measurer::new(bytes.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let shaped = shaped_text(m.shape(&req).unwrap()).unwrap();
    drop(m);
    let plan = CaptionPlan {
        words: words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let t = |n| Rational::new(n, 2).unwrap();
                WordPlan::still(w.to_string(), t(i as i64), t(i as i64 + 1), false)
            })
            .collect(),
        style: "default".into(),
        paint,
        layout: Some(layout),
        unmeasured: None,
    };
    let fonts = Arc::try_unwrap(bytes)
        .ok()
        .expect("the measurer is dropped");
    (plan, shaped, fonts)
}

fn paint() -> CaptionPaint {
    CaptionPaint {
        color: [1.0, 1.0, 1.0, 1.0],
        stroke: Some(PaintStroke {
            color: [0.0, 0.0, 0.0, 1.0],
            width: 4.0,
        }),
        background: None,
        highlight: None,
        origin: [40.0, 40.0],
    }
}

fn assert_refused_early(
    plan: &CaptionPlan,
    shaped: &fin_text::ShapedText,
    fonts: &MapBytes,
    scale: f64,
) {
    let (result, peak) = guarded(|| raster(plan, shaped, fonts, scale));
    let e = result.expect_err("refused");
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "captionRaster");
    let value = e.details["value"].as_f64().expect("a value");
    assert!(value > MAX_RASTER_PIXELS as f64, "{e:?}");
    assert!(
        peak < 16 * 1024 * 1024,
        "refused after allocating {peak} bytes"
    );
}

/// Size 1000 px (the model allows up to 4096) at output scale 16: glyphs of 16,000 ppem.
#[test]
fn huge_glyphs_refused_before_drawing() {
    let (plan, shaped, fonts) = prepare(1000.0, paint());
    assert_refused_early(&plan, &shaped, &fonts, 16.0);
}

/// A 500 px padding (allowed) at output scale 8: boxes of about 10,000 × 8,500 px.
#[test]
fn huge_box_refused_before_drawing() {
    let mut p = paint();
    p.stroke = None;
    p.background = Some(PaintBox {
        color: [0.0, 0.0, 0.0, 0.5],
        padding: 500.0,
        radius: 0.0,
    });
    let (plan, shaped, fonts) = prepare(48.0, p);
    assert_refused_early(&plan, &shaped, &fonts, 8.0);
}

/// An ordinary 1080p block stays far below the bound (the accumulation is 16 B/px).
#[test]
fn ordinary_block_peak_is_small() {
    let mut p = paint();
    p.background = Some(PaintBox {
        color: [0.0, 0.0, 0.0, 0.5],
        padding: 12.0,
        radius: 8.0,
    });
    let (plan, shaped, fonts) = prepare(64.0, p);
    let (result, peak) = guarded(|| raster(&plan, &shaped, &fonts, 1.0));
    let r = result.unwrap();
    let px = r.size.width as usize * r.size.height as usize;
    assert!(peak < px * 32 + (1 << 20), "{peak} bytes for {px} px");
}

/// A lower pixel limit (`raster_within`, the browser's): what fits is the very raster, what does
/// not is refused before drawing, with the limit that applied.
#[test]
fn a_lower_limit_refuses_what_the_default_draws() {
    let (plan, shaped, fonts) = prepare(64.0, paint());
    let r = raster(&plan, &shaped, &fonts, 2.0).unwrap();
    let px = u64::from(r.size.width) * u64::from(r.size.height);
    let within =
        |max| fin_captions::raster_within(&plan, &shaped, &fonts, (2.0, Scaled::Quads), max);
    assert!(
        within(px) == Ok(r.clone()),
        "below the limit: the same raster"
    );
    let (result, peak) = guarded(|| within(px / 2));
    let e = result.unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["maxPixels"], px / 2);
    assert!(
        peak < px as usize * 4,
        "refused after allocating {peak} bytes"
    );
    let mut cache = fin_captions::RasterCache::within(1 << 24, px / 2);
    let e = cache
        .get_with(&plan, &shaped, &fonts, 2.0, Scaled::Quads)
        .unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
}
