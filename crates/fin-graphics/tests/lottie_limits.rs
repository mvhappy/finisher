//! A Lottie frame's working set is bounded by one budget (6D Task 23 review, B1): text slots
//! and image slots each within their own limits, but many of them together past the frame's,
//! are refused while the live bytes stay under the budget, and a decode the budget cannot
//! hold is refused before it allocates its picture.
//!
//! The allocator below counts this thread's live bytes while a test arms it, and refuses any
//! one allocation over [`GUARD`] (as `fin-captions`' `tests/limits.rs`).
#![cfg(feature = "lottie")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

use fin_core::layout::{Measured, TextMeasurer};
use fin_core::{FontFormat, FontPin, FontSource, Fonts, font_key};
use fin_graphics::lottie::budget::{self, Budget};
use fin_graphics::lottie::{self, SlotImage, TemplateFont, TextDoc, TextImage, TextSlot};
use fin_media::Size;
use fin_text::{FontBytes, Measurer, Shaped};
use serde_json::json;
use sha2::{Digest, Sha256};

/// The largest single allocation an armed thread may make.
const GUARD: usize = 64 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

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
fn guarded<T>(f: impl FnOnce() -> T) -> (T, u64) {
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    ARMED.with(|a| a.set(true));
    let out = f();
    ARMED.with(|a| a.set(false));
    (out, PEAK.with(Cell::get) as u64)
}

#[test]
fn restated_caption_bounds_match_fin_captions() {
    assert_eq!(
        budget::fin_captions_bounds::MAX_RASTER_PIXELS,
        fin_captions::MAX_RASTER_PIXELS
    );
    assert_eq!(
        budget::fin_captions_bounds::MAX_MASK_PIXELS,
        fin_captions::MAX_MASK_PIXELS
    );
}

#[derive(Default)]
struct MapBytes(BTreeMap<String, Arc<[u8]>>);

impl FontBytes for MapBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

/// `fin-testfonts`' sans, pinned, and the template font naming it.
fn pinned_sans() -> (Arc<MapBytes>, Fonts, Vec<TemplateFont>) {
    let data = fin_testfonts::test_sans();
    let sha: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let info = fin_text::font_info(&data).unwrap().remove(0);
    let pin = FontPin {
        family: info.family.clone(),
        weight: info.weight,
        italic: info.italic,
        face: 0,
        sha256: sha.clone(),
        size: data.len() as u64,
        format: FontFormat::Ttf,
        scripts: info.scripts.clone(),
        source: FontSource::Asset { asset: "a9".into() },
    };
    let mut fonts = Fonts::default();
    fonts
        .pins
        .insert(font_key(&info.family, info.weight, info.italic), pin);
    let mut bytes = MapBytes::default();
    bytes.0.insert(sha, data.into());
    let font = TemplateFont {
        name: "TestSans-Regular".into(),
        family: info.family,
        style: "Regular".into(),
    };
    (Arc::new(bytes), fonts, vec![font])
}

/// Draws `slots` within `b` as the worker does: laid out by fin-text, drawn by fin-captions.
fn draw(
    b: &mut Budget,
    slots: &[TextSlot],
    text: &str,
    scale: f64,
) -> Result<Vec<TextImage>, fin_core::CoreError> {
    let (bytes, pins, fonts) = pinned_sans();
    let m = Measurer::new(bytes.clone());
    let list: Vec<(&TextSlot, &str)> = slots.iter().map(|s| (s, text)).collect();
    let request = |slot: &TextSlot, text: &str| {
        lottie::text_request(&slot.doc, TextDoc::words(text), &fonts, &pins)
    };
    let out = budget::draw_texts(
        b,
        &list,
        scale,
        |slot, text| match m.measure(&request(slot, text)?)? {
            Measured::Layout(l) => Ok(Some(l)),
            _ => Ok(None),
        },
        |slot, text, layout| {
            let Shaped::Text(shaped) = m.shape(&request(slot, text)?)? else {
                return Ok(None);
            };
            let words = TextDoc::words(text);
            let plan = lottie::caption_plan(&slot.doc, &words, layout.clone());
            let r = fin_captions::raster(&plan, &shaped, &*bytes, scale)?;
            Ok(Some(TextImage {
                image: SlotImage {
                    size: Size::new(r.size.width, r.size.height),
                    rgba8: r.rgba8,
                },
                at: [0.0, 0.0],
                scale,
            }))
        },
    )?;
    Ok(out.into_iter().map(|(_, i)| i).collect())
}

fn text_slots(n: usize) -> Vec<TextSlot> {
    let doc = json!({ "t": "Hi", "f": "TestSans-Regular", "s": 40, "fc": [1, 1, 1], "j": 0 });
    (0..n)
        .map(|i| TextSlot {
            id: format!("t{i}"),
            doc: TextDoc::from_json(&doc),
        })
        .collect()
}

#[test]
fn many_text_slots_past_the_frame_budget_are_refused() {
    let slots = text_slots(40);
    let text = "Hello there, friends";
    // Unbounded, they all draw, and what they hold is past 16 MiB together.
    let mut free = Budget::new(u64::MAX);
    let all = draw(&mut free, &slots, text, 2.0).unwrap();
    assert_eq!(all.len(), 40);
    assert!(free.used() > 16 * MIB, "{}", free.used());
    let one = budget::image_cost(all[0].image.size);
    assert!(one < 4 * MIB, "each slot is small: {one}");
    // One draw stays within the working set checked before it (`text_peak`) and what it keeps.
    let (bytes, pins, fonts) = pinned_sans();
    let req = lottie::text_request(&slots[0].doc, TextDoc::words(text), &fonts, &pins).unwrap();
    let Measured::Layout(layout) = Measurer::new(bytes).measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let checked = budget::text_peak(&slots[0].doc, &layout, 2.0);
    let (r, peak) = guarded(|| draw(&mut Budget::new(u64::MAX), &slots[..1], text, 2.0));
    assert_eq!(r.unwrap().len(), 1);
    assert!(peak <= checked + one, "peak {peak}, checked {checked}");

    let limit = 16 * MIB;
    let mut b = Budget::new(limit);
    let (r, peak) = guarded(|| draw(&mut b, &slots, text, 2.0).map(|v| v.len()));
    let e = r.unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(e.details["limit"], "lottieBytes");
    assert_eq!(e.details["max"], limit);
    assert!(e.details["value"].as_u64().unwrap() > limit);
    assert!(b.used() <= limit);
    assert!(peak < limit + MIB, "peak {peak}");
}

/// A `side` × `side` opaque PNG (each a little different, so none is shared).
fn png(side: u32, seed: u8) -> Vec<u8> {
    let rgba: Vec<u8> = (0..side * side)
        .flat_map(|i| [seed, (i % 251) as u8, (i % 241) as u8, 255])
        .collect();
    fin_graphics::image::testing::png(side, side, &rgba, &Default::default())
}

fn decode_all(b: &mut Budget, files: &BTreeMap<String, Vec<u8>>) -> Result<usize, String> {
    let ids: Vec<(&str, &str)> = files.keys().map(|k| (k.as_str(), k.as_str())).collect();
    budget::decode_images(
        b,
        &ids,
        |asset, max| {
            let f = &files[asset];
            Ok(f[..f.len().min(max as usize + 1)].to_vec())
        },
        |e| format!("{}:{}", e.code, e.details),
    )
    .map(|v| v.len())
}

#[test]
fn many_image_slots_past_the_frame_budget_are_refused() {
    let files: BTreeMap<String, Vec<u8>> = (0..40)
        .map(|i| (format!("a{i:02}"), png(256, i as u8)))
        .collect();
    let mut free = Budget::new(u64::MAX);
    assert_eq!(decode_all(&mut free, &files).unwrap(), 40);
    assert!(free.used() > 16 * MIB, "{}", free.used());

    let limit = 16 * MIB;
    let mut b = Budget::new(limit);
    let (r, peak) = guarded(|| decode_all(&mut b, &files));
    let e = r.unwrap_err();
    assert!(e.starts_with("MEDIA_LIMIT:"), "{e}");
    assert!(e.contains("\"lottieBytes\""), "{e}");
    assert!(b.used() <= limit);
    assert!(peak < limit + MIB, "peak {peak}");
}

#[test]
fn a_decode_past_what_is_left_is_refused_before_it_allocates() {
    let file = png(1024, 7);
    let mut b = Budget::new(16 * MIB);
    b.reserve(15 * MIB, "test").unwrap();
    let (r, peak) = guarded(|| budget::decode_image(&mut b, &file));
    let e = r.unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(e.details["limit"], "lottieBytes");
    // The 4 MiB picture was never allocated.
    assert!(peak < 512 * 1024, "peak {peak}");
    assert_eq!(b.used(), 15 * MIB);
    // With room, it decodes and its cost is kept.
    let mut b = Budget::new(64 * MIB);
    let img = budget::decode_image(&mut b, &file).unwrap();
    assert_eq!(img.size, Size::new(1024, 1024));
    assert_eq!(b.used(), budget::image_cost(img.size));
}
