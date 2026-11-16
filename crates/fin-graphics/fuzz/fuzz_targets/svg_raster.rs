//! What `media.svgCheck` and the look do with an SVG once the pre-pass (`sanitise`) has run on
//! it in the same worker (6D Task 14):
//! `fin-graphics` converts it (no fonts) and rasterises it on the conversion's large stack at a
//! small ladder size, without a panic, with a premultiplied raster of that size and its font
//! families sorted and distinct.
#![no_main]

use std::sync::Arc;

use fin_media::Size;
use libfuzzer_sys::fuzz_target;

struct NoFonts;

impl fin_text::FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let Ok(facts) = fin_graphics::svg::sanitise(&text) else {
        return;
    };
    // At most 64 px a side: the fuzzer is after the parse and render paths, not big rasters.
    let scale = 64.0 / f64::from(facts.size.width.max(facts.size.height));
    let size = fin_graphics::svg::raster_size(facts.size, scale.min(1.0));
    let size = Size::new(size.width.min(64), size.height.min(64));
    let out = fin_graphics::svg::on_convert_stack(|| {
        let c = fin_graphics::svg::convert(text.as_bytes(), &NoFonts, &[])?;
        assert!(c.fonts.windows(2).all(|w| w[0] < w[1]), "{:?}", c.fonts);
        fin_graphics::svg::raster(&c.tree, size)
    })
    .expect("convert and raster do not panic");
    if let Ok(rgba) = out {
        assert_eq!(rgba.len(), size.width as usize * size.height as usize * 4);
        assert!(rgba.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }
});
