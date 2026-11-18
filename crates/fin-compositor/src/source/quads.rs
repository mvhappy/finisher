//! Caption layers' word quads in the walk (6D Task 20).

use serde_json::{Value, json};

use super::{At, Draw, State, context, skipped};
use crate::memory::{draw_bytes, input_bytes, upload_bytes};
use crate::output::Skipped;
use crate::picture::{FramePair, picture_readable};
use crate::stages::{Resources, StageChain};
use crate::transition::Onto;
use fin_core::eval::Layer;

/// A drawn caption layer's word quads (6D Task 20, [`PictureProvider::quad`]), each drawn
/// after its picture like it (its placement, stages and memory charge its own); its issues
/// were the picture's to report. A quad that cannot be read or that would pass the frame's
/// memory cap is not drawn and is reported as a part of the drawn layer (`drawn: true`, with
/// its index).
pub(super) fn draw<E>(
    l: &Layer,
    at: At,
    onto: Onto,
    res: &Resources,
    st: &mut State<'_>,
    draw: &mut impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(), E> {
    for index in 0.. {
        let Some(pic) = st.nesting.src.quad(l, index) else {
            return Ok(());
        };
        let pair = FramePair::single(pic);
        let part = |code: &str, mut details: Value| {
            details["quad"] = json!(index);
            Skipped {
                drawn: true,
                ..skipped(l, code, details)
            }
        };
        if let Err(details) = picture_readable(&pair.a) {
            st.skips.push(part("UNSUPPORTED_PIXEL_FORMAT", details));
            continue;
        }
        let (size, display, part_rect) = (pic.size(), pic.display(), pic.part());
        let Some(context) = context(
            l,
            size,
            display,
            pic.rotation(),
            part_rect,
            at.frame,
            at.out,
        ) else {
            continue;
        };
        let (chain, _) = StageChain::build(l, context, res);
        let uploads = at.draws() * (upload_bytes(size) + input_bytes(&chain));
        if let Err(bytes) = st.ledger.take(uploads, draw_bytes(size, &chain, at.out)) {
            let cap = st.ledger.cap();
            let details = json!({ "limit": "gpuMemory", "bytes": bytes, "budget": cap });
            st.skips.push(part("MEDIA_LIMIT", details));
            continue;
        }
        draw(Draw::Layer(l, &pair, &chain, onto))?;
    }
    Ok(())
}
