//! The warm worker's caption bitmaps (plan 6D Decision 18): kept by everything a raster is a
//! function of (the plan's layout, paint and word states, the shaped glyphs (weights included)
//! and boxes, and the
//! scale), least recently used out first past a byte budget. The key is that input itself,
//! in a canonical byte form, so two different inputs never share an entry.

use std::collections::HashMap;
use std::sync::Arc;

use fin_core::CoreError;
use fin_core::eval::CaptionPlan;

use crate::{CaptionRaster, FontBytes, ShapedText};

/// The default budget: 64 MiB of bitmaps (a 1080p block with a box is about 0.5 MiB).
pub const CACHE_BYTES: usize = 64 * 1024 * 1024;

struct Entry {
    raster: Arc<CaptionRaster>,
    used: u64,
    bytes: usize,
}

/// Caption bitmaps by input, within a byte budget (keys counted).
pub struct RasterCache {
    budget: usize,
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
fn key(plan: &CaptionPlan, shaped: &ShapedText, scale: f64) -> Result<Vec<u8>, CoreError> {
    let mut k = serde_json::to_vec(plan).map_err(|e| {
        CoreError::new(
            "INTERNAL",
            format!("a caption plan does not serialise: {e}"),
        )
    })?;
    k.push(0);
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
        bits(&mut k, [w.scale, w.opacity].into_iter().chain(w.offset));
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
    /// An empty cache holding at most `budget` bytes of bitmaps and keys.
    pub fn new(budget: usize) -> RasterCache {
        RasterCache {
            budget,
            bytes: 0,
            tick: 0,
            entries: HashMap::new(),
        }
    }

    /// The raster of this input, drawn ([`crate::raster`]) on a miss. Errors are never kept.
    /// A raster larger than the whole budget is returned but not kept.
    pub fn get(
        &mut self,
        plan: &CaptionPlan,
        shaped: &ShapedText,
        fonts: &dyn FontBytes,
        scale: f64,
    ) -> Result<Arc<CaptionRaster>, CoreError> {
        let k = key(plan, shaped, scale)?;
        self.tick += 1;
        if let Some(e) = self.entries.get_mut(&k) {
            e.used = self.tick;
            return Ok(e.raster.clone());
        }
        let raster = Arc::new(crate::raster(plan, shaped, fonts, scale)?);
        let bytes = raster.bytes() + k.len();
        if bytes > self.budget {
            return Ok(raster);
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
                used: self.tick,
                bytes,
            },
        );
        Ok(raster)
    }

    /// How many rasters are kept.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bytes kept (bitmaps and keys).
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
