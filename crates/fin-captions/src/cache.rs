//! The warm worker's caption bitmaps (plan 6D Decision 18): kept by everything a raster is a
//! function of (the plan's layout, paint and word states, the shaped glyphs (weights included)
//! and boxes, the scale and how scaled words are drawn), least recently used out first past a
//! byte budget. The key is that input itself, in a canonical byte form, so two different
//! inputs never share an entry; a word drawn as a quad keys no scale (its bitmap does not
//! depend on it, `animate::scale_key`), so a pop is one entry for all its frames.
//!
//! **Overlapping quads** (plan Decision 18's order, `animate::Clearance`): a quad entry keeps
//! its raster's clearance and checks it against every plan it serves, since the quads' scales
//! are not in its key. Where a quad would break the block's order at the plan's scale (it
//! reaches another word's fill), the inline raster is served instead, kept under the inline key (which holds every scale); a
//! miss whose quads overlap is drawn inline and kept there too, so a quad drawn at a clear
//! scale is never shown where it overlaps.
//!
//! **The budget** counts every byte an entry holds: its bitmaps (capacity), its key (capacity),
//! and the entry's own bookkeeping (the raster struct and its quads', the `Arc`'s counts, the
//! map's slot), so the cache's resident size stays within it (the map's spare capacity aside).

use std::collections::HashMap;
use std::sync::Arc;

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;

use crate::animate::{Clearance, scale_key};
use crate::{CaptionRaster, FontBytes, Scaled, ShapedText};

/// The default budget: 64 MiB of bitmaps (a 1080p block with a box is about 0.5 MiB).
pub const CACHE_BYTES: usize = 64 * 1024 * 1024;

struct Entry {
    raster: Arc<CaptionRaster>,
    /// A quads-mode raster's clearance (`None`: an inline raster, for every plan of its key).
    clearance: Option<Clearance>,
    used: u64,
    bytes: usize,
}

/// An entry's bookkeeping besides its bitmaps and its key: the map's slot (key and entry) and
/// the `Arc`'s two counts.
const ENTRY_OVERHEAD: usize =
    std::mem::size_of::<(Vec<u8>, Entry)>() + 2 * std::mem::size_of::<usize>();

/// Caption bitmaps by input, within a byte budget (keys and bookkeeping counted).
pub struct RasterCache {
    budget: usize,
    /// The rasters it draws hold at most this many pixels ([`RasterCache::within`]).
    max_pixels: u64,
    bytes: usize,
    tick: u64,
    entries: HashMap<Vec<u8>, Entry>,
}

fn bits(k: &mut Vec<u8>, values: impl IntoIterator<Item = f64>) {
    for v in values {
        k.extend_from_slice(&v.to_bits().to_le_bytes());
    }
}

/// The canonical bytes of a raster's input: every plan field (JSON), then every `f64` of the
/// paint and the words bit for bit (JSON writes NaN and the infinities alike as `null`, and the
/// raster does not have to treat them alike), then the glyphs bit for bit.
fn key(
    plan: &CaptionPlan,
    shaped: &ShapedText,
    scale: f64,
    scaled: Scaled,
) -> Result<Vec<u8>, CoreError> {
    // A quad word's scale is left out of the JSON too (it would differ per frame).
    let mut keyed = plan.clone();
    for w in &mut keyed.words {
        if scale_key(w, scaled).is_none() {
            w.scale = 0.0;
        }
    }
    let mut k = serde_json::to_vec(&keyed).map_err(|e| {
        CoreError::new(
            "INTERNAL",
            format!("a caption plan does not serialise: {e}"),
        )
    })?;
    k.push(0);
    k.push(match scaled {
        Scaled::Quads => b'q',
        Scaled::Inline => b'i',
    });
    let p = &plan.paint;
    bits(&mut k, p.color.into_iter().chain(p.origin));
    if let Some(s) = &p.stroke {
        bits(&mut k, s.color.into_iter().chain([s.width]));
    }
    if let Some(b) = &p.background {
        bits(&mut k, b.color.into_iter().chain([b.padding, b.radius]));
    }
    bits(&mut k, p.highlight.into_iter().flatten());
    for w in &plan.words {
        match scale_key(w, scaled) {
            Some(s) => {
                k.push(1);
                k.extend_from_slice(&s.to_le_bytes());
            }
            None => k.push(0),
        }
        bits(&mut k, [w.opacity].into_iter().chain(w.offset));
        bits(&mut k, w.color.into_iter().flatten());
    }
    bits(&mut k, [scale]);
    for w in &shaped.words {
        for v in [w.word_box.line as i32, w.word_box.x, w.word_box.width] {
            k.extend_from_slice(&v.to_le_bytes());
        }
        k.extend_from_slice(&(w.glyphs.len() as u32).to_le_bytes());
        for g in &w.glyphs {
            k.extend_from_slice(g.font.as_bytes());
            k.push(0);
            k.extend_from_slice(&g.face.to_le_bytes());
            k.extend_from_slice(&g.id.to_le_bytes());
            k.extend_from_slice(&g.weight.to_le_bytes());
            for v in [g.x, g.y, g.size] {
                k.extend_from_slice(&v.to_bits().to_le_bytes());
            }
        }
    }
    Ok(k)
}

impl RasterCache {
    /// An empty cache holding at most `budget` bytes of bitmaps, keys and bookkeeping.
    pub fn new(budget: usize) -> RasterCache {
        RasterCache::within(budget, crate::MAX_RASTER_PIXELS)
    }

    /// [`RasterCache::new`], drawing as [`crate::raster_within`] does: rasters past
    /// `max_pixels` are refused (`MEDIA_LIMIT`) before anything is drawn.
    pub fn within(budget: usize, max_pixels: u64) -> RasterCache {
        RasterCache {
            budget,
            max_pixels,
            bytes: 0,
            tick: 0,
            entries: HashMap::new(),
        }
    }

    /// The raster of this input, drawn ([`crate::raster`]) on a miss. Errors are never kept.
    /// A raster larger than the whole budget is returned but not kept. A word quad's bitmap
    /// is shown at the plan's scale of its word ([`crate::WordQuad::placed`]), never at the
    /// scale of the plan it was drawn for, and only where it keeps the block's order at
    /// that scale (else the inline raster is served, as [`crate::raster`] draws it).
    pub fn get(
        &mut self,
        plan: &CaptionPlan,
        shaped: &ShapedText,
        fonts: &dyn FontBytes,
        scale: f64,
    ) -> Result<Arc<CaptionRaster>, CoreError> {
        self.get_with(plan, shaped, fonts, scale, Scaled::Quads)
    }

    /// [`RasterCache::get`] with scaled words drawn as `scaled` says.
    pub fn get_with(
        &mut self,
        plan: &CaptionPlan,
        shaped: &ShapedText,
        fonts: &dyn FontBytes,
        scale: f64,
        scaled: Scaled,
    ) -> Result<Arc<CaptionRaster>, CoreError> {
        let k = key(plan, shaped, scale, scaled)?;
        self.tick += 1;
        if let Some(e) = self.entries.get_mut(&k) {
            if e.clearance.as_ref().is_none_or(|c| c.holds(&plan.words)) {
                e.used = self.tick;
                return Ok(e.raster.clone());
            }
            // A quad would overlap at this plan's scale: the inline raster.
            return self.get_with(plan, shaped, fonts, scale, Scaled::Inline);
        }
        let (raster, clearance) =
            crate::compose::draw_checked(plan, shaped, fonts, (scale, scaled), self.max_pixels)?;
        if scaled == Scaled::Quads && clearance.is_none() {
            // Drawn inline (a quad overlapped): kept under the inline key, unless it is there.
            let k = key(plan, shaped, scale, Scaled::Inline)?;
            if let Some(e) = self.entries.get_mut(&k) {
                e.used = self.tick;
                return Ok(e.raster.clone());
            }
            return Ok(self.keep(k, raster, None));
        }
        Ok(self.keep(k, raster, clearance))
    }

    /// Keeps `raster` (with its `clearance`) under `k` within the budget, oldest out first;
    /// one larger than the whole budget is returned but not kept.
    fn keep(
        &mut self,
        k: Vec<u8>,
        raster: CaptionRaster,
        clearance: Option<Clearance>,
    ) -> Arc<CaptionRaster> {
        let raster = Arc::new(raster);
        let held = clearance.as_ref().map_or(0, Clearance::bytes);
        let bytes = raster.bytes() + held + k.capacity() + ENTRY_OVERHEAD;
        if bytes > self.budget {
            return raster;
        }
        while self.bytes + bytes > self.budget {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(e) = self.entries.remove(&oldest) {
                self.bytes -= e.bytes;
            }
        }
        self.bytes += bytes;
        self.entries.insert(
            k,
            Entry {
                raster: raster.clone(),
                clearance,
                used: self.tick,
                bytes,
            },
        );
        raster
    }

    /// How many rasters are kept.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes kept (bitmaps, keys and bookkeeping).
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
