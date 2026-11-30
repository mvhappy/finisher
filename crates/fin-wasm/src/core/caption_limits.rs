//! The caption input limits of the render worker (#860 review): what `Compositor.setCaptions`,
//! `rasterCaption` and a plan's caption layers may hold before anything is decoded or shaped.
//! The raster limits (`captions::MAX_RASTER_PIXELS`, `captions::CACHE_BYTES`) bound only the
//! bitmaps; text, face lists and layout arrays are bounded here, since shaping allocates per
//! word and the measurer can reshape ever-longer prefixes of a long text. A payload or a
//! collection past its cap is refused whole, `MEDIA_LIMIT {limit: captionInput, what, value,
//! max}` (with `item` for one caption), before parsing (the bytes) or before shaping (the rest).
//!
//! The caps are far above any real caption: §14's scene has 25 one-word blocks, the golden
//! caption cases at most a few dozen words a block, a style's block at most `maxLines` lines.

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;
use fin_core::layout::TextRequest;
use serde_json::json;

/// The longest `setCaptions` payload (a frame's requests as JSON).
pub const MAX_REQUESTS_JSON_BYTES: usize = 4 * 1024 * 1024;
/// The longest `rasterCaption` argument (the caption's plan, or its request, as JSON).
pub const MAX_CAPTION_JSON_BYTES: usize = 1024 * 1024;
/// The most caption requests of one frame.
pub const MAX_REQUESTS: usize = 512;
/// The most words of one caption (its request's, its plan's and its layout's word boxes).
pub const MAX_WORDS: usize = 2048;
/// The most text of one caption: its words' UTF-8 bytes together.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
/// The most faces of one request (the primary face and its fallbacks).
pub const MAX_FACES: usize = 64;
/// The most lines of one caption's layout.
pub const MAX_LINES: usize = 512;

#[allow(clippy::cast_precision_loss)]
fn refuse(what: &str, value: usize, max: usize, item: Option<&str>) -> CoreError {
    let mut details =
        json!({ "limit": "captionInput", "what": what, "value": value as f64, "max": max as f64 });
    if let Some(item) = item {
        details["item"] = json!(item);
    }
    CoreError::new(
        "MEDIA_LIMIT",
        format!("the caption {what} ({value}) is past the render worker's limit of {max}"),
    )
    .with_details(details)
}

/// A JSON payload of `len` bytes for `what` (`requestsJson`, `captionJson`, `requestJson`).
pub fn check_bytes(what: &str, len: usize, max: usize) -> Result<(), CoreError> {
    if len > max {
        return Err(refuse(what, len, max, None));
    }
    Ok(())
}

/// A frame's request map: its size, then each request.
pub fn check_requests<'a>(
    requests: impl ExactSizeIterator<Item = (&'a String, &'a TextRequest)>,
) -> Result<(), CoreError> {
    if requests.len() > MAX_REQUESTS {
        return Err(refuse("requests", requests.len(), MAX_REQUESTS, None));
    }
    for (item, r) in requests {
        check_request(item, r)?;
    }
    Ok(())
}

/// One caption's request: its words, their text and its faces.
pub fn check_request(item: &str, r: &TextRequest) -> Result<(), CoreError> {
    if r.words.len() > MAX_WORDS {
        return Err(refuse("words", r.words.len(), MAX_WORDS, Some(item)));
    }
    let text: usize = r.words.iter().map(String::len).sum();
    if text > MAX_TEXT_BYTES {
        return Err(refuse("textBytes", text, MAX_TEXT_BYTES, Some(item)));
    }
    if r.faces.len() > MAX_FACES {
        return Err(refuse("faces", r.faces.len(), MAX_FACES, Some(item)));
    }
    Ok(())
}

/// One caption layer's plan: its words, their text and its layout's lines and word boxes.
pub fn check_caption(item: &str, c: &CaptionPlan) -> Result<(), CoreError> {
    if c.words.len() > MAX_WORDS {
        return Err(refuse("words", c.words.len(), MAX_WORDS, Some(item)));
    }
    let text: usize = c.words.iter().map(|w| w.text.len()).sum();
    if text > MAX_TEXT_BYTES {
        return Err(refuse("textBytes", text, MAX_TEXT_BYTES, Some(item)));
    }
    if let Some(l) = &c.layout {
        if l.lines.len() > MAX_LINES {
            return Err(refuse("lines", l.lines.len(), MAX_LINES, Some(item)));
        }
        if l.words.len() > MAX_WORDS {
            return Err(refuse("layoutWords", l.words.len(), MAX_WORDS, Some(item)));
        }
        if l.faces.len() > MAX_FACES {
            return Err(refuse("layoutFaces", l.faces.len(), MAX_FACES, Some(item)));
        }
    }
    Ok(())
}
