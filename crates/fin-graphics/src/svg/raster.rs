//! An SVG tree rasterised by resvg on tiny-skia: premultiplied RGBA8, row-major, tight, the
//! tree scaled to fill the raster (its aspect is the base box's; the compositor fits the
//! asset's intrinsic size, `RgbaPicture::display`). Sizes come from the raster ladder.

use fin_core::CoreError;
use fin_media::Size;
use fin_media::raster::ladder_size;
use resvg::tiny_skia;
use serde_json::json;

/// The widest and tallest SVG raster. `media.svgCheck` rasterises every SVG once at
/// [`largest_raster`] (this side on both axes) before any look may draw it, so the bound is what
/// one add costs: 4096 × 4096 (64 MiB of RGBA) covers a full 4K UHD frame, and a heavy benign
/// file (a blur filter) took 0.29 s and 193 MB there in release (6D Task 14, owner decision
/// 2026-11-15; at 8000, Decision 12's image limit, it took 1.1 s and 725 MB).
pub const MAX_RASTER_SIDE: u32 = 4096;

/// The raster size of an SVG of `intrinsic` size drawn at `scale` (the layer's base-box
/// scale × its transform's scale × `out / timeline`): the ladder's step at or above it
/// (`fin_media::raster::ladder_size`, Decision 3), each side at most [`MAX_RASTER_SIDE`].
pub fn raster_size(intrinsic: Size, scale: f64) -> Size {
    ladder_size(intrinsic, scale, MAX_RASTER_SIDE)
}

/// The largest raster any look can ask for, whatever `intrinsic` is: [`raster_size`] at an
/// unbounded scale, [`MAX_RASTER_SIDE`] on each axis (the ladder clamps each axis on its own).
/// `media.svgCheck` draws this one.
pub fn largest_raster(intrinsic: Size) -> Size {
    raster_size(intrinsic, f64::INFINITY)
}

/// `tree` drawn into a `size` raster. `MEDIA_LIMIT {limit: imagePixels}` for an empty size or
/// one past [`MAX_RASTER_SIDE`].
pub fn raster(tree: &usvg::Tree, size: Size) -> Result<Vec<u8>, CoreError> {
    let limit = || {
        CoreError::new(
            "MEDIA_LIMIT",
            format!(
                "an SVG raster of {}×{} px is empty or past {MAX_RASTER_SIDE} px a side",
                size.width, size.height
            ),
        )
        .with_details(json!({
            "limit": "imagePixels",
            "value": u64::from(size.width) * u64::from(size.height),
        }))
    };
    if size.width > MAX_RASTER_SIDE || size.height > MAX_RASTER_SIDE {
        return Err(limit());
    }
    let mut pixmap = tiny_skia::Pixmap::new(size.width, size.height).ok_or_else(limit)?;
    let ts = tree.size();
    let transform = tiny_skia::Transform::from_scale(
        size.width as f32 / ts.width(),
        size.height as f32 / ts.height(),
    );
    resvg::render(tree, transform, &mut pixmap.as_mut());
    Ok(pixmap.take())
}
