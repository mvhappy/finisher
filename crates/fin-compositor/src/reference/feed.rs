//! The frame feed's CPU twin (plan 6B-2 Task 15), the oracle of `Compositor::scale_feed`:
//! [`super::scale::scale_rgb`] at the coded-orientation size, quantised as `scale/feed.rs`
//! describes (`rgb8`: each channel by `scale::code8`; `gray8`: `code8` of `nv12::luma`), then
//! turned by the source's rotation.

use fin_media::Size;
use fin_media::jobs::FeedFormat;

use super::scale::scale_rgb;
use crate::nv12;
use crate::scale::code8;
use crate::scale::feed::{bpp, coded_size, rotate};
use crate::source::SourceFrame;

/// `src` as a frame feed of `out` (upright) in `format`, tight rows. Panics on a source a
/// compositor cannot read, as [`scale_rgb`] does.
pub fn scale_feed(src: &SourceFrame, out: Size, format: FeedFormat) -> Vec<u8> {
    let coded = coded_size(out, src.rotation);
    let rgb = scale_rgb(src, coded);
    let bytes: Vec<u8> = match format {
        FeedFormat::Rgb8 => rgb.iter().flat_map(|c| c.map(code8)).collect(),
        FeedFormat::Gray8 => rgb.iter().map(|c| code8(nv12::luma(*c))).collect(),
    };
    rotate(&bytes, coded, bpp(format), src.rotation)
}
