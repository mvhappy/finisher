//! Text shaping and measurement over exact font bytes (4C Decisions 36–38).
//!
//! Pure: no I/O, no clocks, no system fonts, no platform fallback, no locale lookup; builds
//! for `wasm32-unknown-unknown`. Font bytes come from a [`FontBytes`] provider, looked up by the
//! SHA-256 a [`TextRequest`] names, so every machine with those bytes measures the same layout.
//! `cosmic-text` runs `no_std` (its float math goes through `libm`) with our own fallback list
//! and the fixed locale `en-US`; output is in 1/64 px integers.
//!
//! [`Measurer::shape`] is `measure`'s glyph-level twin over the same pass (6D Decision 18):
//! each word's glyphs (font SHA-256, face, glyph id, position, size, weight) beside its box,
//! or `Shaped::Unavailable` exactly where `measure` answers `Measured::Unavailable`.

mod fallback;
mod info;
mod ink;
mod intern;
mod measure;
mod memo;
mod metrics;
mod shape;
mod system;
#[cfg(test)]
mod tests;
mod tracking;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use fin_core::CoreError;
use fin_core::layout::{Measured, TextMeasurer, TextRequest};
use serde_json::json;

pub use info::{FaceInfo, MIN_OTHER, font_info};
pub use intern::{intern, interned, interned_count};
pub use metrics::{FaceMetrics, face_metrics};
pub use shape::{Glyph, Shaped, ShapedText, ShapedWord};

/// Font bytes by SHA-256 (lowercase hex). The provider returns only bytes it has verified to
/// have that hash; `None` when it has none.
pub trait FontBytes: Send + Sync {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>>;
}

/// Bumped whenever this crate changes a rule its layouts depend on (line breaking, bidi
/// handling, ink boxes, rounding, coverage, where layout stops), so a plan or golden names the
/// code that produced it. 4: a text over its `max_lines` is laid out to `max_lines + 1` lines
/// only (RENDER-4a, #225).
pub const FIN_TEXT_REVISION: u32 = 4;

/// The code whose rules a layout depends on: this crate's version and [`FIN_TEXT_REVISION`],
/// then the shaping crates' versions from `Cargo.lock` (`cosmic-text`, and the `harfrust`,
/// `skrifa`, `read-fonts`, `unicode-bidi`, `unicode-linebreak`, `unicode-segmentation` and
/// `unicode-script` it builds with).
pub fn fingerprint() -> String {
    format!(
        "fin-text/{} rev/{FIN_TEXT_REVISION} cosmic-text/{} harfrust/{} skrifa/{} read-fonts/{} \
         unicode-bidi/{} unicode-linebreak/{} unicode-segmentation/{} unicode-script/{}",
        env!("CARGO_PKG_VERSION"),
        env!("FIN_TEXT_COSMIC_TEXT"),
        env!("FIN_TEXT_HARFRUST"),
        env!("FIN_TEXT_SKRIFA"),
        env!("FIN_TEXT_READ_FONTS"),
        env!("FIN_TEXT_UNICODE_BIDI"),
        env!("FIN_TEXT_UNICODE_LINEBREAK"),
        env!("FIN_TEXT_UNICODE_SEGMENTATION"),
        env!("FIN_TEXT_UNICODE_SCRIPT"),
    )
}

/// How many answers the memo keeps (least recently used out first).
pub const MEMO_ENTRIES: usize = 64;

/// The memo's budget in bytes: what its entries keep alive (request, layout and glyphs, each
/// vector and string counted at its capacity, every element at its size), summed. An answer
/// past it alone is never kept (and glyphs past it are dropped, keeping the layout).
pub const MEMO_BYTES: usize = 4 * 1024 * 1024;

/// How many face lists keep a built `FontSystem` (least recently used out first).
pub const SYSTEMS_CACHED: usize = 8;

/// What a [`Measurer`] has done since it was made (diagnostics, and the tests that bound the
/// work a request costs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    /// Layout passes run: each `measure` or `shape` the memo did not answer.
    pub passes: u64,
    /// Candidate lines those passes shaped.
    pub shapes: u64,
    /// `measure` and `shape` calls the memo answered.
    pub memo_hits: u64,
}

#[derive(Default)]
struct Counters {
    passes: AtomicU64,
    shapes: AtomicU64,
    memo_hits: AtomicU64,
}

/// The [`TextMeasurer`]: one per process serves every project and branch.
pub struct Measurer {
    bytes: Arc<dyn FontBytes>,
    /// Most recently used first. A system is taken out while it measures, so two threads never
    /// share one; a second thread with the same faces builds its own.
    systems: Mutex<Vec<(system::Key, system::System)>>,
    /// Answers by request ([`memo`]).
    memo: Mutex<memo::Memo>,
    counters: Counters,
}

impl Measurer {
    pub fn new(bytes: Arc<dyn FontBytes>) -> Measurer {
        Measurer {
            bytes,
            systems: Mutex::new(Vec::new()),
            memo: Mutex::new(memo::Memo::default()),
            counters: Counters::default(),
        }
    }

    /// The work done so far.
    pub fn work(&self) -> Work {
        let c = &self.counters;
        Work {
            passes: c.passes.load(Ordering::Relaxed),
            shapes: c.shapes.load(Ordering::Relaxed),
            memo_hits: c.memo_hits.load(Ordering::Relaxed),
        }
    }

    /// Counts one pass that shaped `shapes` candidate lines.
    fn counted(&self, shapes: u64) {
        self.counters.passes.fetch_add(1, Ordering::Relaxed);
        self.counters.shapes.fetch_add(shapes, Ordering::Relaxed);
    }

    fn memo(&self) -> std::sync::MutexGuard<'_, memo::Memo> {
        self.memo.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `found`, counted as a memo hit when it is `Some`.
    fn hit<T>(&self, found: Option<T>) -> Option<T> {
        if found.is_some() {
            self.counters.memo_hits.fetch_add(1, Ordering::Relaxed);
        }
        found
    }

    fn take(&self, key: &system::Key) -> Option<system::System> {
        let mut systems = self.systems.lock().unwrap_or_else(|e| e.into_inner());
        let i = systems.iter().position(|(k, _)| k == key)?;
        Some(systems.remove(i).1)
    }

    fn put(&self, key: system::Key, sys: system::System) {
        let mut systems = self.systems.lock().unwrap_or_else(|e| e.into_inner());
        systems.retain(|(k, _)| *k != key);
        systems.insert(0, (key, sys));
        systems.truncate(SYSTEMS_CACHED);
    }

    /// Validates `req`, takes (or builds) the system for its faces, runs `f` on it and caches
    /// it again. `Ok(Err(missing))` lists, in request order, every face file the provider
    /// lacks, or else the first file whose bytes do not parse as the requested face.
    fn with_system<T>(
        &self,
        req: &TextRequest,
        f: impl FnOnce(&mut system::System) -> T,
    ) -> Result<Result<T, Vec<String>>, CoreError> {
        validate(req)?;
        let mut faces: Vec<(String, u32)> = Vec::with_capacity(req.faces.len());
        for f in &req.faces {
            let key = (f.sha256.clone(), f.face);
            if !faces.contains(&key) {
                faces.push(key);
            }
        }
        let key = system::Key {
            faces,
            weight: req.style.weight,
        };
        let mut sys = match self.take(&key) {
            Some(sys) => sys,
            None => {
                let mut missing: Vec<String> = Vec::new();
                let mut data = Vec::with_capacity(key.faces.len());
                for (sha, _) in &key.faces {
                    match self.bytes.get(sha) {
                        Some(b) => data.push(b),
                        None if !missing.contains(sha) => missing.push(sha.clone()),
                        None => {}
                    }
                }
                if !missing.is_empty() {
                    return Ok(Err(missing));
                }
                match system::build(&key, data) {
                    Ok(sys) => sys,
                    Err(sha) => return Ok(Err(vec![sha])),
                }
            }
        };
        let out = f(&mut sys);
        self.put(key, sys);
        Ok(Ok(out))
    }

    /// How many systems are cached now.
    pub fn cached_systems(&self) -> usize {
        self.systems.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

fn check(path: &str, v: f64, min: f64, max: f64, unit: &str) -> Result<(), CoreError> {
    if v.is_finite() && v >= min && v <= max {
        return Ok(());
    }
    Err(CoreError::new(
        "INVALID_RANGE",
        format!("{path} must be between {min} and {max} {unit}"),
    )
    .with_details(json!({ "path": path, "min": min, "max": max, "unit": unit })))
}

fn validate(req: &TextRequest) -> Result<(), CoreError> {
    let st = &req.style;
    check("size", st.size, 0.25, 4096.0, "px")?;
    check("lineHeight", st.line_height, 0.25, 16.0, "em")?;
    check("letterSpacing", st.letter_spacing, -0.5, 4.0, "em")?;
    check("weight", f64::from(st.weight), 1.0, 1000.0, "")?;
    if let Some(w) = req.max_width {
        check("maxWidth", w, 0.0, 1_000_000.0, "px")?;
    }
    if req.faces.is_empty() {
        return Err(CoreError::new("INVALID_OP", "a text request names no face")
            .with_details(json!({ "path": "faces" }))
            .with_fix("resolve the faces from the project's font pins (layout::faces_for) first"));
    }
    fin_core::layout::check_words(&req.words)
}

impl TextMeasurer for Measurer {
    /// `Unavailable` lists, in request order, every face file the provider lacks, or else the
    /// first file whose bytes do not parse as the requested face. `INVALID_RANGE` for a style
    /// value out of range; `INVALID_OP` for no faces or a word with a control character.
    fn measure(&self, req: &TextRequest) -> Result<Measured, CoreError> {
        let hash = memo::hash(req);
        if let Some(layout) = self.hit(self.memo().layout(hash, req)) {
            return Ok(Measured::Layout(layout));
        }
        // The shared pass; its glyphs are dropped (`shape` keeps them).
        Ok(
            match self.with_system(req, |sys| {
                let pass = measure::pass(sys, req, false);
                self.counted(pass.shapes);
                pass.layout
            })? {
                Ok(layout) => {
                    self.memo().put(hash, req, layout.clone(), None);
                    Measured::Layout(layout)
                }
                Err(missing) => Measured::Unavailable { missing },
            },
        )
    }

    fn fingerprint(&self) -> String {
        fingerprint()
    }
}
