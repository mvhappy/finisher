//! The raster's size limits, checked **before anything is drawn** (6D Task 19 review): every
//! mask the raster will render is planned first as a pixel box (a glyph's outline bounds, out
//! by the stroke's reach and a pixel of antialiasing; a background box's rectangle), and the
//! boxes, their sum and their union are checked against [`MAX_RASTER_SIDE`],
//! [`MAX_RASTER_PIXELS`] and [`MAX_MASK_PIXELS`]. Only then are masks rendered, so a style the
//! model allows (a 1000 px size at scale 16, a 500 px padding at scale 8) is refused having
//! allocated next to nothing.
//!
//! **Word quads** (6D Task 20) are rasters of their own, planned after the block in the same
//! [`Plan`] ([`Plan::next_raster`]): their masks count against [`MAX_MASK_PIXELS`] with the
//! block's, and the block's and every quad's pixels together against [`MAX_RASTER_PIXELS`].
//!
//! **Peak memory** of an accepted raster: the masks and the emoji images (1 and 4 B/px, at most
//! [`MAX_MASK_PIXELS`] bytes together), one accumulation at a time (16 B/px: the block's, then
//! each quad's), and the outputs (4 B/px, every raster's together) or a coverage plane while a
//! layer is composited: at most `20 × MAX_RASTER_PIXELS + MAX_MASK_PIXELS` bytes = 192 MiB, plus the glyph outlines and, while one emoji is decoded (before the accumulation
//! exists), at most 8 MiB of its scratch (`emoji`), or while one `COLR` glyph is painted, at
//! most 64 MiB of its layers, clip planes, mask and output (`colr::MAX_SCRATCH`). A mask's box is planned from zeno's own
//! bounds of its styled path, so the masks drawn lie inside the plan; `raster::draw` checks
//! the drawn union again before it
//! allocates the accumulation.

use fin_core::CoreError;
use serde_json::json;

use crate::{MAX_MASK_PIXELS, MAX_RASTER_PIXELS, MAX_RASTER_SIDE};

/// Output-px coordinates past ±2¹⁹ are refused (`INVALID_RANGE`): `f32`, which places the
/// outlines, still holds them to 1/16 px, and every pixel position fits an `i32`.
pub(crate) const MAX_COORD: f64 = 524_288.0;

/// `MEDIA_LIMIT {limit: captionRaster, value}` (spec §17): `value` is the pixels asked for,
/// `maxPixels` the raster limit that applied.
pub(crate) fn too_large(what: &str, width: f64, height: f64, max_pixels: u64) -> CoreError {
    let value = width * height;
    CoreError::new(
        "MEDIA_LIMIT",
        format!("a caption's {what} is too large to draw ({width:.0} × {height:.0} px)"),
    )
    .with_details(json!({
        "limit": "captionRaster",
        "value": value,
        "what": what,
        "width": width,
        "height": height,
        "maxSide": MAX_RASTER_SIDE,
        "maxPixels": max_pixels,
    }))
    .with_fix("lower the caption's size, stroke, padding or the output scale")
}

fn out_of_range(what: &str) -> CoreError {
    CoreError::new(
        "INVALID_RANGE",
        format!("a caption's {what} lies too far from the frame to draw"),
    )
    .with_details(json!({ "path": "paint.origin", "what": what, "max": MAX_COORD }))
}

/// The pixel boxes of the masks a raster will render, in output px.
pub(crate) struct Plan {
    /// The rasters' pixel limit ([`MAX_RASTER_PIXELS`] unless a caller asks for less,
    /// [`crate::raster_within`]); the masks' bytes are bounded by 4 × it.
    max_pixels: u64,
    union: Option<[f64; 4]>,
    pixels: f64,
    /// The pixels of the rasters planned before the current one (a block's word quads are
    /// rasters of their own, 6D Task 20): with the current union, at most
    /// [`MAX_RASTER_PIXELS`] together.
    rasters: f64,
    /// Every planned box `[left, top, right, bottom]`, in planning order (tests compare them
    /// with the masks drawn).
    #[cfg(test)]
    pub(crate) boxes: Vec<[f64; 4]>,
}

impl Default for Plan {
    fn default() -> Plan {
        Plan::within(MAX_RASTER_PIXELS)
    }
}

impl Plan {
    /// An empty plan whose rasters hold at most `max_pixels` (at most [`MAX_RASTER_PIXELS`])
    /// and whose masks at most 4 × that many bytes ([`MAX_MASK_PIXELS`] at the default).
    pub(crate) fn within(max_pixels: u64) -> Plan {
        Plan {
            max_pixels: max_pixels.min(MAX_RASTER_PIXELS),
            union: None,
            pixels: 0.0,
            rasters: 0.0,
            #[cfg(test)]
            boxes: Vec::new(),
        }
    }

    /// Plans a mask over `[x0, x1) × [y0, y1)` output px (snapped out to whole pixels):
    /// `MEDIA_LIMIT` past a side or the pixel bounds (non-finite included), `INVALID_RANGE`
    /// past [`MAX_COORD`].
    pub(crate) fn add(
        &mut self,
        what: &str,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    ) -> Result<(), CoreError> {
        self.add_weighted(what, [x0, y0, x1, y1], 1.0)
    }

    /// [`Plan::add`] for a box of `bytes` bytes a pixel (a mask's 1, an emoji image's 4): it
    /// counts that many pixels against [`MAX_MASK_PIXELS`], which is a byte budget.
    pub(crate) fn add_weighted(
        &mut self,
        what: &str,
        [x0, y0, x1, y1]: [f64; 4],
        bytes: f64,
    ) -> Result<(), CoreError> {
        let (l, t, r, b) = (x0.floor(), y0.floor(), x1.ceil(), y1.ceil());
        let (w, h) = (r - l, b - t);
        check(what, w, h, self.max_pixels)?;
        if [l, t, r, b].iter().any(|v| v.abs() > MAX_COORD) {
            return Err(out_of_range(what));
        }
        #[cfg(test)]
        self.boxes.push([l, t, r, b]);
        self.pixels += w * h * bytes;
        let masks = MAX_MASK_PIXELS / MAX_RASTER_PIXELS * self.max_pixels;
        if self.pixels > masks as f64 {
            return Err(too_large("masks", self.pixels, 1.0, self.max_pixels));
        }
        let u = self.union.get_or_insert([l, t, r, b]);
        *u = [u[0].min(l), u[1].min(t), u[2].max(r), u[3].max(b)];
        let [ul, ut, ur, ub] = *u;
        check("raster", ur - ul, ub - ut, self.max_pixels)?;
        let all = self.rasters + (ur - ul) * (ub - ut);
        if all > self.max_pixels as f64 {
            return Err(too_large("rasters", all, 1.0, self.max_pixels));
        }
        Ok(())
    }

    /// Ends the current raster: the masks planned next belong to another bitmap (a word
    /// quad), whose union starts empty; the masks' bytes and the rasters' pixels count on.
    pub(crate) fn next_raster(&mut self) {
        if let Some([l, t, r, b]) = self.union.take() {
            self.rasters += (r - l) * (b - t);
        }
    }
}

/// Refuses a `width × height` px extent past [`MAX_RASTER_SIDE`] or `max_pixels` (a plan's
/// limit, at most [`MAX_RASTER_PIXELS`]; non-finite included), naming that limit.
pub(crate) fn check(what: &str, width: f64, height: f64, max_pixels: u64) -> Result<(), CoreError> {
    let side = f64::from(MAX_RASTER_SIDE);
    let fits = width.is_finite()
        && height.is_finite()
        && width <= side
        && height <= side
        && width * height <= max_pixels as f64;
    if fits {
        Ok(())
    } else {
        Err(too_large(what, width, height, max_pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_refuse_before_drawing() {
        let mut p = Plan::default();
        p.add("glyph", 0.5, 0.5, 100.2, 50.0).unwrap();
        assert_eq!(p.pixels, 101.0 * 50.0);
        let e = p.add("glyph", 0.0, 0.0, 4000.0, 4000.0).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["value"]),
            ("MEDIA_LIMIT", &json!(16.0e6))
        );
        let e = p.add("glyph", 0.0, 0.0, f64::NAN, 1.0).unwrap_err();
        assert_eq!(e.code, "MEDIA_LIMIT");
        let e = p.add("glyph", 1.0e6, 0.0, 1.0e6 + 10.0, 10.0).unwrap_err();
        assert_eq!(e.code, "INVALID_RANGE");
        // Two boxes far apart: each fits, their union does not.
        let mut p = Plan::default();
        p.add("box", 0.0, 0.0, 10.0, 10.0).unwrap();
        let e = p.add("box", 16_000.0, 0.0, 16_400.0, 10.0).unwrap_err();
        assert_eq!(e.details["what"], "raster");
        // A second raster far away is its own union, but the two rasters' pixels add up.
        let mut p = Plan::default();
        p.add("block", 0.0, 0.0, 2048.0, 2048.0).unwrap();
        p.next_raster();
        p.add("quad", 16_000.0, 0.0, 17_024.0, 1024.0).unwrap();
        p.next_raster();
        let e = p.add("quad", 0.0, 0.0, 2048.0, 2048.0).unwrap_err();
        assert_eq!(e.details["what"], "rasters");
    }

    #[test]
    fn a_lower_limit_refuses_sooner() {
        // 4 Mi px fits the default; a 1 Mi px plan refuses it, as a mask, as rasters and as
        // masks' bytes.
        Plan::default()
            .add("block", 0.0, 0.0, 2048.0, 2048.0)
            .unwrap();
        let mut p = Plan::within(1024 * 1024);
        let e = p.add("block", 0.0, 0.0, 2048.0, 2048.0).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["what"], &e.details["maxPixels"]),
            ("MEDIA_LIMIT", &json!("block"), &json!(1024 * 1024))
        );
        let mut p = Plan::within(1024 * 1024);
        p.add("block", 0.0, 0.0, 1024.0, 1024.0).unwrap();
        p.next_raster();
        let e = p.add("quad", 0.0, 0.0, 1.0, 1.0).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["what"], &e.details["maxPixels"]),
            ("MEDIA_LIMIT", &json!("rasters"), &json!(1024 * 1024))
        );
        let mut p = Plan::within(1024 * 1024);
        for _ in 0..4 {
            p.add("glyph", 0.0, 0.0, 1024.0, 1024.0).unwrap();
        }
        let e = p.add("glyph", 0.0, 0.0, 1.0, 1.0).unwrap_err();
        assert_eq!(e.details["what"], "masks");
        // Never more than the default.
        assert_eq!(Plan::within(u64::MAX).max_pixels, MAX_RASTER_PIXELS);
    }

    #[test]
    fn a_refusal_names_the_limit_that_applied() {
        // Under the browser's 4 Mi px plan, a mask past 4 Mi px (even past the default 8 Mi)
        // and a union past 4 Mi px are refused naming 4 Mi, not the default.
        let four = 4 * 1024 * 1024;
        let refused = |e: CoreError| {
            (
                e.code,
                e.details["what"].clone(),
                e.details["maxPixels"].clone(),
            )
        };
        for side in [2049.0, 3000.0] {
            let e = Plan::within(four)
                .add("glyph", 0.0, 0.0, side, 2048.0)
                .unwrap_err();
            assert_eq!(
                refused(e),
                ("MEDIA_LIMIT".into(), json!("glyph"), json!(four))
            );
        }
        let mut p = Plan::within(four);
        p.add("glyph", 0.0, 0.0, 10.0, 10.0).unwrap();
        let e = p.add("glyph", 3990.0, 2990.0, 4000.0, 3000.0).unwrap_err();
        assert_eq!(
            refused(e),
            ("MEDIA_LIMIT".into(), json!("raster"), json!(four))
        );
    }
}
