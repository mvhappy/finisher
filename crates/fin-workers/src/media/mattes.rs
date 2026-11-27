//! Masks' mattes for `media.look` (6D Task 16, Decision 9): the `matte` asset `MaskPlan.matte`
//! names, decoded like any source through the clip [`Sources`]' open cache (the manifest's
//! original, the no-follow opener, the same [`FrameReader`](fin_codecs::FrameReader)), its
//! frame chosen by the nearest-frame rule (`frame_at`, spec §10.2) on the matte's own sample
//! table at the plan's matte time (`MaskPlan.time`: a clip's source time, any other layer's
//! local time, chosen by eval), and handed to the compositor as owned luma.
//!
//! - **Luma:** the decoded Y plane, tight, 8-bit (10-bit values rounded to 8 bits, `(v + 2) >>
//!   2`, whether a layout keeps them in a word's high bits, P010, or low bits), with the range
//!   the container and stream tag (the compositor expands limited range).
//! - **Orientation:** the matte file's own rotation tag is applied to the luma, so the picture
//!   is in the matte's display orientation (a producer writes display-oriented frames, pl
//!   §10.3); its pixel aspect is not (the compositor stretches the matte over the masked
//!   picture's display box).
//! - **Mask lists** (arch D47): a list entry's `matte` source is read the same way at its own
//!   matte time ([`entry_matte`]), its failures naming the entry (`mask`).
//! - **Failures** are `MATTE_MISSING {item, matte, reason}`: `notAMatte` for an id the manifest
//!   does not hold (an old free string names no asset, so the manifest never lists it) or an
//!   asset of another kind; `missing` without an original; the open cache's issue for one it
//!   cannot open (`open`: its code, with its details); `noVideo`; `decode` (with the decoder's
//!   code and message); `format` for a picture with no luma plane. The layer is drawn unmasked
//!   and the skip says so (`drawn: true`; export refuses it, 6E).
//! - **Cache:** the last [`MAX_CACHED`] frames, at most [`MAX_CACHED_BYTES`] of luma together,
//!   by (fingerprint, frame index, the opened file), so consecutive frames on one matte frame (a
//!   still matte, a slowed clip) hand over the same `Arc` (the compositor uploads it once a
//!   frame, however many passes read it).

use std::sync::Arc;

use fin_compositor::{LayerIssue, MattePicture};
use fin_core::eval::{Layer, MaskPlan};
use fin_core::{AssetKind, Rational};
use fin_media::{PixelFormat, Rotation, Size, frame_at};
use serde_json::{Value, json};

use super::open_cache::{Entry, Got};
use super::pictures::Ctx;
use super::sources::Sources;

/// Matte frames kept between frames (a 1080p matte is 2 MB).
pub const MAX_CACHED: usize = 8;

/// The most luma the kept frames hold together (eight 1080p mattes, two at 4K; a larger
/// frame is kept alone).
pub const MAX_CACHED_BYTES: usize = 32 << 20;

/// The recent matte frames: (fingerprint, path, frame index) → the picture, most recent last.
#[derive(Default)]
pub(crate) struct State {
    recent: Vec<((String, String, usize), Arc<MattePicture>)>,
}

impl State {
    fn get(&mut self, key: &(String, String, usize)) -> Option<Arc<MattePicture>> {
        let i = self.recent.iter().position(|(k, _)| k == key)?;
        let hit = self.recent.remove(i);
        let got = hit.1.clone();
        self.recent.push(hit);
        Some(got)
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.recent.iter().map(|(_, m)| m.luma.len()).sum()
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.recent.len()
    }

    /// Keeps `m` as the most recent, dropping the oldest until at most [`MAX_CACHED`] frames
    /// and [`MAX_CACHED_BYTES`] of luma are kept (`m` alone when it is larger).
    fn put(&mut self, key: (String, String, usize), m: Arc<MattePicture>) {
        let mut held: usize = self.recent.iter().map(|(_, m)| m.luma.len()).sum();
        while !self.recent.is_empty()
            && (self.recent.len() >= MAX_CACHED || held + m.luma.len() > MAX_CACHED_BYTES)
        {
            let (_, old) = self.recent.remove(0);
            held -= old.luma.len();
        }
        self.recent.push((key, m));
    }
}

/// The matte a fetch reads: its asset, its matte time, and the mask list entry it is for.
struct Want<'a> {
    matte: &'a str,
    time: Rational,
    mask: Option<&'a str>,
}

/// `MATTE_MISSING {item, matte, reason}` (and `mask` for a list entry) with `extra`'s fields.
fn matte_missing(l: &Layer, mask: &Want<'_>, reason: &str, extra: Value) -> LayerIssue {
    let mut details = json!({ "item": l.item, "matte": mask.matte, "reason": reason });
    if let Some(id) = mask.mask {
        details["mask"] = json!(id);
    }
    if let Value::Object(m) = extra {
        for (k, v) in m {
            details[k] = v;
        }
    }
    LayerIssue {
        code: "MATTE_MISSING".into(),
        details,
    }
}

/// The legacy mask's matte.
pub(super) fn matte(
    state: &mut State,
    ctx: &Ctx<'_>,
    sources: &mut Sources<'_>,
    l: &Layer,
    mask: &MaskPlan,
) -> Result<Arc<MattePicture>, LayerIssue> {
    let want = Want {
        matte: &mask.matte,
        time: mask.time,
        mask: None,
    };
    fetch(state, ctx, sources, l, &want)
}

/// The matte of mask list entry `mask` of `l`: asset `matte` at matte time `time`.
pub(super) fn entry_matte(
    state: &mut State,
    ctx: &Ctx<'_>,
    sources: &mut Sources<'_>,
    l: &Layer,
    mask: &str,
    matte: &str,
    time: Rational,
) -> Result<Arc<MattePicture>, LayerIssue> {
    let want = Want {
        matte,
        time,
        mask: Some(mask),
    };
    fetch(state, ctx, sources, l, &want)
}

fn fetch(
    state: &mut State,
    ctx: &Ctx<'_>,
    sources: &mut Sources<'_>,
    l: &Layer,
    mask: &Want<'_>,
) -> Result<Arc<MattePicture>, LayerIssue> {
    let none = || json!({});
    let asset = ctx
        .manifest
        .asset(mask.matte)
        .filter(|a| a.kind == AssetKind::Matte)
        .ok_or_else(|| matte_missing(l, mask, "notAMatte", none()))?;
    let original = sources
        .cache
        .inputs()
        .file(&asset.input)
        .cloned()
        .map_err(|_| matte_missing(l, mask, "missing", none()))?;
    let (entry, got) = sources.cache.get(asset, &original, sources.caps);
    match got {
        Got::Opened => sources.opened += 1,
        Got::Reused => sources.reused += 1,
    }
    let reader = match entry {
        Entry::Failed(issue) => {
            let extra = json!({ "open": issue.code, "openDetails": issue.details });
            return Err(matte_missing(l, mask, "open", extra));
        }
        Entry::Open(o) => &mut o.reader,
    };
    let video = reader
        .info()
        .video
        .clone()
        .ok_or_else(|| matte_missing(l, mask, "noVideo", none()))?;
    let index = frame_at(reader.table(), mask.time).index;
    let key = (
        asset.fingerprint.clone(),
        original.facts.path.clone(),
        index,
    );
    if let Some(m) = state.get(&key) {
        return Ok(m);
    }
    let f = reader.frame(index).map_err(|e| {
        let extra = json!({ "decode": e.code, "message": e.message });
        matte_missing(l, mask, "decode", extra)
    })?;
    let coded = luma_of(f)
        .ok_or_else(|| matte_missing(l, mask, "format", json!({ "format": f.format })))?;
    let range = super::scale::colour_of(f, &video).range;
    let (size, luma) = orient(f.size, &coded, video.rotation);
    let m = Arc::new(MattePicture { size, luma, range });
    state.put(key, m.clone());
    Ok(m)
}

/// The frame's Y plane as tight 8-bit luma (coded orientation); `None` for a format without
/// one (RGBA).
fn luma_of(f: &fin_codecs::DecodedFrame) -> Option<Vec<u8>> {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let p = &f.planes[0];
    let row = |y: usize| p.data.get(y * p.stride..);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let r = row(y)?;
        match f.format {
            PixelFormat::I420 | PixelFormat::Nv12 | PixelFormat::I422 | PixelFormat::I444 => {
                out.extend_from_slice(r.get(..w)?);
            }
            // The 10-bit value in a word's high bits (P010) or low bits (planar), rounded to 8
            // bits the same way.
            PixelFormat::P010
            | PixelFormat::I420p10
            | PixelFormat::I422p10
            | PixelFormat::I444p10 => {
                let high = f.format == PixelFormat::P010;
                let words = r.get(..2 * w)?;
                out.extend(words.as_chunks::<2>().0.iter().map(|b| {
                    let word = u16::from_le_bytes([b[0], b[1]]);
                    let v = u32::from(if high { word >> 6 } else { word & 0x3ff });
                    ((v + 2) >> 2).min(255) as u8
                }));
            }
            PixelFormat::Rgba8 | PixelFormat::Rgba16f => return None,
        }
    }
    Some(out)
}

/// `luma` (coded, `coded` texels) in display orientation for a clockwise display `rotation`
/// (coded `(cx, cy)` shows at the display texel the layer matrix puts it at).
fn orient(coded: Size, luma: &[u8], rotation: Rotation) -> (Size, Vec<u8>) {
    let (cw, ch) = (coded.width as usize, coded.height as usize);
    if rotation == Rotation::R0 {
        return (coded, luma.to_vec());
    }
    let (dw, dh) = if rotation.swaps() { (ch, cw) } else { (cw, ch) };
    let mut out = Vec::with_capacity(dw * dh);
    for dy in 0..dh {
        for dx in 0..dw {
            let (cx, cy) = match rotation {
                Rotation::R90 => (dy, ch - 1 - dx),
                Rotation::R180 => (cw - 1 - dx, ch - 1 - dy),
                Rotation::R270 => (cw - 1 - dy, dx),
                Rotation::R0 => (dx, dy),
            };
            out.push(luma[cy * cw + cx]);
        }
    }
    (Size::new(dw as u32, dh as u32), out)
}

#[cfg(test)]
#[path = "mattes_tests.rs"]
mod tests;
