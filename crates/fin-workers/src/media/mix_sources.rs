//! The sources of a mix (plan 6C Task 21; moved here from `listen.rs` by 6E Task 9, so
//! `media.listen` and `media.render`'s audio share one decoder pool).
//!
//! - **One verdict per asset** for the whole job: what every mix of the job reads it from.
//! - **A pool of decoders per asset** within a mix: a [`DecodedSource`] reads forward only, so
//!   an item takes, at its first read, an idle decoder not past it (opening one only when none
//!   is free), and gives it back when it ends.
//! - **One sample table per asset** for the whole job (#788): every decoder of the asset, in
//!   every pool of every mix, is opened from the share of the source its verdict opened
//!   ([`DecodedSource::open_shared`]), so an MP4's table is parsed and held once, however many
//!   decoders read it; each keeps its own read position, codec state and buffers. The table
//!   lives as long as the [`Opener`].
//! - **[`Mode::Listen`]**: an asset with a `pcm48` entry in the manifest's `pcm` that verifies
//!   (every chunk's size and BLAKE3) is read from it ([`CachedSource`], one per mix: random
//!   access); otherwise its original is decoded; an entry that verified but no longer opens
//!   falls back to the decode; an asset with neither is silent and listed by
//!   [`Opener::missing`].
//! - **[`Mode::Render`]** (an export, 6E Decision 12): originals only, **no cache entry is
//!   read**, and an asset that cannot be read fails the mix: `ORIGINALS_MISSING {assets: [{asset,
//!   reason}]}` (the opener's reason), or the decoder's own code (`CODEC_UNAVAILABLE`,
//!   `MEDIA_CORRUPT`, …) with the `asset` added. Export refuses what it cannot play.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use fin_audio::channels::Canonical;
use fin_audio::{PcmSource, SourceLayout};
use fin_codecs::audio::AudioShare;
use fin_core::CoreError;
use fin_core::eval::AudioPlan;
use fin_media::jobs::{PcmLayout, PcmRecipe, RenderManifest};
use serde_json::{Value, json};

use super::audio_src::{CachedSource, DecodedSource};
use super::bound::{FileInput, Inputs};
use super::diag::audio_codec_name;

/// Which job the sources are for (module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `media.listen`: `pcm48` entries or originals; an asset that cannot be read is silent.
    Listen,
    /// `media.render`: originals only; an asset that cannot be read fails the mix.
    Render,
}

/// The sources of each mix of a job, opened afresh for every mix (a decoded source reads
/// forward only, so a second pass over the range needs new ones).
pub trait MixSources {
    /// `plan` as one mix reads it, and its sources keyed by the plan's (renamed) assets.
    #[allow(clippy::type_complexity)]
    fn open(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError>;

    /// The time the sources' decoders have spent so far (over every mix, in micros) and the
    /// first one's backend (`none` while nothing is decoded): `render.stats`' `decodeAudio`.
    fn decoding(&self) -> (u64, &'static str) {
        (0, "none")
    }
}

/// What an asset is read from, decided once for the whole job (every mix reads it the same way).
#[derive(Clone)]
pub(super) enum Verdict {
    /// Its `pcm48` entry, verified.
    Cached,
    /// Its original, decoded; the feed's layout, and what its decoders share (module docs).
    Decoded(PcmLayout, AudioShare),
    /// Neither: the opener's code.
    Missing(String),
}

/// How much decoding the job did: decoders opened, and output frames decoded (each decoder
/// decodes from frame 0 to the furthest end it was read to).
#[derive(Default)]
pub(super) struct Counters {
    opened: Cell<u32>,
    decoded: Cell<u64>,
    /// Micros spent in the decoders' reads.
    decode_micros: Cell<u64>,
    /// What each decoder opened shares (the tests' view of #788's one table per asset).
    #[cfg(test)]
    shares: RefCell<Vec<AudioShare>>,
}

/// One decoder of a pool: the frame its next read may start at, the furthest end read, and
/// whether a live item holds it.
struct Pooled {
    src: DecodedSource,
    pos: i64,
    furthest: i64,
    busy: bool,
}

/// One asset's decoders within a mix. An item takes, at its first read, the idle decoder that is
/// furthest along but not past that read (a `DecodedSource` reads forward only), and opens a new
/// one only when every decoder is past it or held; it gives it back when the mixer drops it (its
/// item has ended). So cuts of one original at increasing offsets walk one decoder forward: the
/// decode work is about the source length times the backward jumps, not the sum of the offsets.
struct Pool {
    asset: String,
    mode: Mode,
    original: FileInput,
    layout: PcmLayout,
    share: AudioShare,
    decoders: Vec<Pooled>,
    counters: Rc<Counters>,
}

/// `ORIGINALS_MISSING` as each mode reports it: `{reason}` for a listen (its shape before 6E),
/// `{assets: [{asset, reason}]}` for an export (6E Global Constraints).
fn originals_missing(mode: Mode, asset: &str, reason: &str, message: String) -> CoreError {
    let details = match mode {
        Mode::Listen => json!({ "reason": reason }),
        Mode::Render => json!({ "assets": [{ "asset": asset, "reason": reason }] }),
    };
    CoreError::new("ORIGINALS_MISSING", message).with_details(details)
}

/// A decoder's refusal in an export: its own code and details, with the asset named.
/// `ORIGINALS_MISSING` names it already (`{assets: [{asset, reason}]}`) and is kept as is.
fn refused(asset: &str, mut e: CoreError) -> CoreError {
    if e.code == "ORIGINALS_MISSING" {
        return e;
    }
    match &mut e.details {
        Value::Object(m) => {
            m.insert("asset".into(), json!(asset));
        }
        other => *other = json!({ "asset": asset }),
    }
    e
}

impl Pool {
    /// A failure to open a decoder: an export's names the asset ([`refused`]).
    fn failed(&self, e: CoreError) -> CoreError {
        match self.mode {
            Mode::Listen => e,
            Mode::Render => refused(&self.asset, e),
        }
    }

    /// A decoder for a first read at `at`, marked held.
    fn take(&mut self, at: i64) -> Result<usize, CoreError> {
        let at = at.max(0);
        let best = (0..self.decoders.len())
            .filter(|&i| !self.decoders[i].busy && self.decoders[i].pos <= at)
            .max_by_key(|&i| self.decoders[i].pos);
        let i = match best {
            Some(i) => i,
            None => {
                let file = self
                    .original
                    .open()
                    .map_err(|r| originals_missing(self.mode, &self.asset, r.reason, r.message))?;
                let src = DecodedSource::open_shared(file, PcmRecipe::Pcm48, &self.share)
                    .map_err(|e| self.failed(e))?;
                if src.feed_layout() != self.layout {
                    let during = match self.mode {
                        Mode::Listen => "the listen",
                        Mode::Render => "the export",
                    };
                    return Err(self.failed(
                        CoreError::new(
                            "MEDIA_CORRUPT",
                            format!("the original's channel layout changed during {during}"),
                        )
                        .with_details(json!({ "reason": "channelsChange" })),
                    ));
                }
                self.counters.opened.set(self.counters.opened.get() + 1);
                #[cfg(test)]
                self.counters.shares.borrow_mut().push(src.share());
                self.decoders.push(Pooled {
                    src,
                    pos: 0,
                    furthest: 0,
                    busy: false,
                });
                self.decoders.len() - 1
            }
        };
        self.decoders[i].busy = true;
        Ok(i)
    }
}

/// An item's decoded original: a decoder of its asset's pool, taken at the item's first read and
/// given back when the mixer drops the source (once the item has ended).
struct PooledSource {
    pool: Rc<RefCell<Pool>>,
    layout: PcmLayout,
    slot: Option<usize>,
}

impl PcmSource for PooledSource {
    fn layout(&self) -> SourceLayout {
        match self.layout {
            PcmLayout::Mono => SourceLayout::Mono,
            PcmLayout::Stereo => SourceLayout::Stereo,
        }
    }

    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        let mut pool = self.pool.borrow_mut();
        let i = match self.slot {
            Some(i) => i,
            None => {
                let i = pool.take(at)?;
                self.slot = Some(i);
                i
            }
        };
        let counters = pool.counters.clone();
        let d = &mut pool.decoders[i];
        let end = at.saturating_add(frames as i64);
        if end > d.furthest {
            counters
                .decoded
                .set(counters.decoded.get() + (end - d.furthest) as u64);
            d.furthest = end;
        }
        let started = std::time::Instant::now();
        let read = d.src.read(at, frames, out);
        let micros = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        counters
            .decode_micros
            .set(counters.decode_micros.get().saturating_add(micros));
        read?;
        d.pos = d.pos.max(at);
        Ok(())
    }
}

impl Drop for PooledSource {
    fn drop(&mut self) {
        if let Some(i) = self.slot
            && let Ok(mut pool) = self.pool.try_borrow_mut()
        {
            pool.decoders[i].busy = false;
        }
    }
}

/// Opens the sources of the job's mixes (module docs), deciding each asset once.
pub(super) struct Opener<'a> {
    pub(super) manifest: &'a RenderManifest,
    pub(super) inputs: &'a Inputs,
    pub(super) mode: Mode,
    pub(super) verdicts: BTreeMap<String, Verdict>,
    pub(super) counters: Rc<Counters>,
    /// The first decoded original's codec and backend (`job.done.media`).
    pub(super) decoded_via: Option<(&'static str, &'static str)>,
}

impl<'a> Opener<'a> {
    pub(super) fn new(manifest: &'a RenderManifest, inputs: &'a Inputs, mode: Mode) -> Self {
        Opener {
            manifest,
            inputs,
            mode,
            verdicts: BTreeMap::new(),
            counters: Rc::default(),
            decoded_via: None,
        }
    }

    /// Whether the asset's `pcm48` entry is usable: every chunk verified (one read of each: a
    /// chunk that fails its size or BLAKE3 would otherwise surface mid-mix). Never in an export.
    fn entry_verifies(&self, asset: &str) -> bool {
        if self.mode == Mode::Render {
            return false;
        }
        let Some(entry) = self.manifest.pcm.get(asset) else {
            return false;
        };
        let Some(dir) = self.inputs.dir(&entry.input) else {
            return false;
        };
        let Ok(mut src) = CachedSource::open(dir.path(), &entry.key) else {
            return false;
        };
        let (per, frames) = (src.entry().layout.chunk_frames(), src.entry().frames);
        let mut one = Canonical::Mono(Vec::new());
        let mut at = 0u64;
        while at < frames {
            if src.read(at as i64, 1, &mut one).is_err() {
                return false;
            }
            at += per;
        }
        true
    }

    fn original(&self, asset: &str) -> Result<&FileInput, CoreError> {
        self.manifest
            .asset(asset)
            .and_then(|a| self.inputs.file(&a.input).ok())
            .ok_or_else(|| {
                let reason = match self.manifest.asset(asset) {
                    Some(_) => "missing",
                    None => "notInManifest",
                };
                originals_missing(
                    self.mode,
                    asset,
                    reason,
                    format!("the manifest has no original of {asset}"),
                )
            })
    }

    /// The asset decided from its original: `Decoded`, or (a listen) `Missing` with the code; an
    /// export answers the failure instead.
    fn decode_verdict(&mut self, asset: &str) -> Result<Verdict, CoreError> {
        let opened = self.original(asset).and_then(|o| {
            let file = o
                .open()
                .map_err(|r| originals_missing(self.mode, asset, r.reason, r.message))?;
            DecodedSource::open(file, PcmRecipe::Pcm48)
        });
        let v = match opened {
            Ok(src) => {
                self.note_decoder(&src);
                Verdict::Decoded(src.feed_layout(), src.share())
            }
            Err(e) if self.mode == Mode::Render => return Err(refused(asset, e)),
            Err(e) => Verdict::Missing(e.code),
        };
        self.verdicts.insert(asset.to_string(), v.clone());
        Ok(v)
    }

    /// The asset's verdict, decided on first ask.
    fn verdict(&mut self, asset: &str) -> Result<Verdict, CoreError> {
        if let Some(v) = self.verdicts.get(asset) {
            return Ok(v.clone());
        }
        if self.entry_verifies(asset) {
            self.verdicts.insert(asset.to_string(), Verdict::Cached);
            return Ok(Verdict::Cached);
        }
        self.decode_verdict(asset)
    }

    fn note_decoder(&mut self, src: &DecodedSource) {
        self.decoded_via
            .get_or_insert((audio_codec_name(src.info().codec), src.backend()));
    }

    /// `plan` as one mix reads it, and its sources: an asset's `pcm48` entry once (random
    /// access); a decoded original through its asset's [`Pool`], one source per item (the
    /// item's `asset` is renamed `<asset>\0<k>` for it: a NUL is in no asset id); an asset that
    /// cannot be read is absent (a listen: silent, and noted) or the error (an export).
    #[allow(clippy::type_complexity)]
    fn build(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
        let mut plan = plan.clone();
        let mut out: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
        let mut pools: BTreeMap<String, Rc<RefCell<Pool>>> = BTreeMap::new();
        for (k, item) in plan.items.iter_mut().enumerate() {
            let mut verdict = self.verdict(&item.asset)?;
            if matches!(verdict, Verdict::Cached) {
                if out.contains_key(&item.asset) {
                    continue;
                }
                let entry = &self.manifest.pcm[&item.asset];
                let opened = match self.inputs.dir(&entry.input) {
                    Some(dir) => CachedSource::open(dir.path(), &entry.key),
                    None => Err(CoreError::new("NOT_FOUND", "the entry is not bound")),
                };
                match opened {
                    Ok(src) => {
                        out.insert(item.asset.clone(), Box::new(src));
                        continue;
                    }
                    Err(_) => verdict = self.decode_verdict(&item.asset)?,
                }
            }
            let Verdict::Decoded(layout, share) = verdict else {
                continue;
            };
            let original = self.original(&item.asset)?.clone();
            let pool = pools.entry(item.asset.clone()).or_insert_with(|| {
                Rc::new(RefCell::new(Pool {
                    asset: item.asset.clone(),
                    mode: self.mode,
                    original,
                    layout,
                    share,
                    decoders: Vec::new(),
                    counters: self.counters.clone(),
                }))
            });
            let key = format!("{}\0{k}", item.asset);
            out.insert(
                key.clone(),
                Box::new(PooledSource {
                    pool: pool.clone(),
                    layout,
                    slot: None,
                }),
            );
            item.asset = key;
        }
        Ok((plan, out))
    }

    /// `plan`'s sources. A listen's never fail ([`Mode::Listen`]: every failure is a verdict,
    /// and an asset that cannot be read is silent); an export's answer the failure.
    #[allow(clippy::type_complexity)]
    pub(super) fn sources(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
        match self.build(plan) {
            Ok(v) => Ok(v),
            Err(e) if self.mode == Mode::Render => Err(e),
            Err(e) => {
                if cfg!(debug_assertions) {
                    unreachable!("a listen's sources failed: {e:?}");
                }
                // Release builds: the listen goes on, every asset silent.
                Ok((plan.clone(), BTreeMap::new()))
            }
        }
    }

    /// Decoders opened so far, over every mix.
    #[cfg(test)]
    pub(super) fn decoders_opened(&self) -> u32 {
        self.counters.opened.get()
    }

    /// How many of the decoders opened so far, over every mix, hold `asset`'s one table: the
    /// one its verdict's source parsed (#788).
    #[cfg(test)]
    pub(super) fn decoders_sharing(&self, asset: &str) -> usize {
        let Some(Verdict::Decoded(_, share)) = self.verdicts.get(asset) else {
            return 0;
        };
        let shares = self.counters.shares.borrow();
        shares.iter().filter(|s| s.same_table(share)).count()
    }

    /// Output frames decoded so far, over every mix.
    #[cfg(test)]
    pub(super) fn frames_decoded(&self) -> u64 {
        self.counters.decoded.get()
    }

    pub(super) fn missing(&self) -> BTreeMap<String, String> {
        self.verdicts
            .iter()
            .filter_map(|(a, v)| match v {
                Verdict::Missing(r) => Some((a.clone(), r.clone())),
                _ => None,
            })
            .collect()
    }

    pub(super) fn count(&self, cached: bool) -> u32 {
        self.verdicts
            .values()
            .filter(|v| {
                matches!(
                    (v, cached),
                    (Verdict::Cached, true) | (Verdict::Decoded(..), false)
                )
            })
            .count() as u32
    }
}

impl MixSources for Opener<'_> {
    fn open(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
        self.build(plan)
    }

    fn decoding(&self) -> (u64, &'static str) {
        let backend = self.decoded_via.map_or("none", |(_, b)| b);
        (self.counters.decode_micros.get(), backend)
    }
}
