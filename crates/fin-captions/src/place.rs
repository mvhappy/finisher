//! Where a caption's raster is drawn and shown (#860): the scale its bitmap is drawn at and the
//! frame-px rectangle the block covers. One definition for every compositor that draws captions:
//! the look's worker (`fin-workers` `media/captions_src.rs`) and the browser's (`fin-wasm`
//! `core/captions.rs`), so their rasters are the same bytes (T0).

use fin_core::Resolution;

use crate::{CaptionRaster, MAX_SCALE, Size};

/// One transparent texel: the bitmap of a block that draws nothing.
static CLEAR: [u8; 4] = [0; 4];

/// The output px per frame px a caption layer's raster is drawn at, in a frame of `frame` (the
/// layer's timeline resolution) drawn at `out` px, for a layer whose transform scale is
/// `layer`: `out / frame` (the larger axis), times the layer's own scale when it enlarges (its
/// larger axis, rounded up to the raster ladder's `1.1ⁿ` step, so a zoom reuses a few rasters),
/// at most [`MAX_SCALE`].
pub fn raster_scale(frame: Resolution, out: Size, layer: [f64; 2]) -> f64 {
    let (fw, fh) = (
        f64::from(frame.width.max(1)),
        f64::from(frame.height.max(1)),
    );
    let base = (f64::from(out.width) / fw).max(f64::from(out.height) / fh);
    let own = layer[0].abs().max(layer[1].abs());
    let mut step = 1.0;
    // The ladder's steps by repeated products (exact and the same everywhere), bounded.
    while step < own && base * step < MAX_SCALE {
        step *= 1.1;
    }
    (base * step).min(MAX_SCALE)
}

impl CaptionRaster {
    /// The block as a compositor shows it, drawn at `scale`: its bitmap's size and bytes (one
    /// transparent texel for a block that draws nothing) and the frame-px rectangle `[x, y,
    /// width, height]` it covers, its top-left at [`CaptionRaster::origin`].
    pub fn shown(&self, scale: f64) -> (Size, &[u8], [f64; 4]) {
        let [x, y] = self.origin;
        if self.size.width == 0 || self.size.height == 0 {
            let one = 1.0 / scale;
            return (
                Size {
                    width: 1,
                    height: 1,
                },
                &CLEAR,
                [x, y, one, one],
            );
        }
        let rect = [
            x,
            y,
            f64::from(self.size.width) / scale,
            f64::from(self.size.height) / scale,
        ];
        (self.size, &self.rgba8, rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Resolution = Resolution {
        width: 1080,
        height: 1920,
    };

    fn size(width: u32, height: u32) -> Size {
        Size { width, height }
    }

    #[test]
    fn scale_is_out_over_frame_on_the_ladder() {
        assert_eq!(raster_scale(HD, size(1080, 1920), [1.0, 1.0]), 1.0);
        assert_eq!(raster_scale(HD, size(540, 960), [1.0, 1.0]), 0.5);
        // The larger axis: a letterboxed output keeps the sharper one.
        assert_eq!(raster_scale(HD, size(1080, 960), [1.0, 1.0]), 1.0);
        // A shrinking layer keeps the base; an enlarging one climbs the 1.1ⁿ ladder.
        assert_eq!(raster_scale(HD, size(540, 960), [0.5, -0.25]), 0.5);
        let mut step = 1.0;
        for _ in 0..5 {
            step *= 1.1;
        }
        assert_eq!(raster_scale(HD, size(540, 960), [1.5, 1.0]), 0.5 * step);
        assert_eq!(raster_scale(HD, size(540, 960), [1.0, -1.5]), 0.5 * step);
        // At most MAX_SCALE, and a degenerate frame is one px.
        assert_eq!(raster_scale(HD, size(8640, 15360), [4.0, 4.0]), MAX_SCALE);
        let none = Resolution {
            width: 0,
            height: 0,
        };
        assert_eq!(raster_scale(none, size(4, 2), [1.0, 1.0]), 4.0);
    }

    #[test]
    fn shown_places_the_block_at_its_origin() {
        let r = CaptionRaster {
            size: size(40, 10),
            origin: [12.5, 300.0],
            rgba8: vec![7; 40 * 10 * 4],
            quads: Vec::new(),
        };
        let (s, data, rect) = r.shown(2.0);
        assert_eq!(
            (s, data.len(), rect),
            (size(40, 10), 1600, [12.5, 300.0, 20.0, 5.0])
        );
        let empty = CaptionRaster {
            size: size(0, 0),
            rgba8: Vec::new(),
            ..r
        };
        let (s, data, rect) = empty.shown(4.0);
        assert_eq!(
            (s, data, rect),
            (size(1, 1), &[0u8; 4][..], [12.5, 300.0, 0.25, 0.25])
        );
    }
}
