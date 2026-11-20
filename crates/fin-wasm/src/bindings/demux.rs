//! The demux surface for the render worker's GOP fetcher (Decision 9): a proxy held as fetched
//! byte ranges. A call that needs bytes it does not hold answers them as `[from, to)` (a
//! `Float64Array` of two numbers); the caller fetches the range, `insert`s it and calls again.
//! Offsets are JS numbers (exact below 2⁵³ bytes).

use fin_core::{CoreError, Rational};
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::core::demux::{self, NeedBytes, ProxyIndex, SparseFile, Step};
use crate::core::frames::SourceTable;
use crate::core::gop::{self, Ahead};

/// `{code, message, details, fix?}` as a JS `Error` (details parsed from JSON).
fn js_error(e: CoreError) -> JsValue {
    let err = js_sys::Error::new(&e.message);
    let set = |k: &str, v: &JsValue| {
        let _ = js_sys::Reflect::set(&err, &JsValue::from_str(k), v);
    };
    set("code", &JsValue::from_str(&e.code));
    let details = js_sys::JSON::parse(&e.details.to_string()).unwrap_or(JsValue::NULL);
    set("details", &details);
    if let Some(fix) = &e.fix {
        set("fix", &JsValue::from_str(fix));
    }
    err.into()
}

fn offset(v: f64, what: &str) -> Result<u64, JsValue> {
    if v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= 9_007_199_254_740_991.0 {
        Ok(v as u64)
    } else {
        Err(js_error(
            CoreError::new("INVALID_RANGE", format!("{what} is not a byte offset"))
                .with_details(serde_json::json!({ "what": what, "value": v })),
        ))
    }
}

fn need(n: NeedBytes) -> Option<Box<[f64]>> {
    Some(vec![n.from as f64, n.to as f64].into_boxed_slice())
}

/// One encoded sample for `EncodedVideoChunk`/`EncodedAudioChunk`.
#[wasm_bindgen]
pub struct ProxyChunk {
    data: Vec<u8>,
    key: bool,
    pts_us: f64,
    dur_us: f64,
}

#[wasm_bindgen]
impl ProxyChunk {
    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        self.data.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn key(&self) -> bool {
        self.key
    }
    #[wasm_bindgen(getter, js_name = ptsUs)]
    pub fn pts_us(&self) -> f64 {
        self.pts_us
    }
    #[wasm_bindgen(getter, js_name = durUs)]
    pub fn dur_us(&self) -> f64 {
        self.dur_us
    }
}

/// A proxy file being demuxed from byte ranges, and its index once the `moov` is read.
#[wasm_bindgen]
pub struct ProxyDemux {
    file: SparseFile,
    index: Option<ProxyIndex>,
    last: Option<ProxyChunk>,
}

#[wasm_bindgen]
impl ProxyDemux {
    /// A proxy of `len` bytes (from the range answer's `Content-Range`), nothing held yet.
    #[wasm_bindgen(constructor)]
    pub fn new(len: f64) -> Result<ProxyDemux, JsValue> {
        Ok(ProxyDemux {
            file: SparseFile::new(offset(len, "len")?),
            index: None,
            last: None,
        })
    }

    /// Holds fetched bytes at `from` (at most 64 MiB are kept, least recently used first).
    pub fn insert(&mut self, from: f64, bytes: &[u8]) -> Result<(), JsValue> {
        self.file
            .insert(offset(from, "from")?, bytes)
            .map_err(js_error)
    }

    /// Whether `[from, to)` is held.
    pub fn covers(&self, from: f64, to: f64) -> Result<bool, JsValue> {
        Ok(self.file.covers(offset(from, "from")?, offset(to, "to")?))
    }

    /// Reads the `moov`: `undefined` once ready, else the `[from, to)` to fetch first.
    pub fn open(&mut self) -> Result<Option<Box<[f64]>>, JsValue> {
        if self.index.is_some() {
            return Ok(None);
        }
        match demux::open_proxy(&mut self.file).map_err(js_error)? {
            Step::Ready(i) => {
                self.index = Some(i);
                Ok(None)
            }
            Step::Need(n) => Ok(need(n)),
        }
    }

    fn idx(&self) -> Result<&ProxyIndex, JsValue> {
        self.index.as_ref().ok_or_else(|| {
            js_error(CoreError::new(
                "INVALID_REQUEST",
                "open() has not answered ready yet",
            ))
        })
    }

    #[wasm_bindgen(getter)]
    pub fn codec(&self) -> Result<String, JsValue> {
        Ok(self.idx()?.video.codec.clone())
    }
    #[wasm_bindgen(getter)]
    pub fn description(&self) -> Result<Vec<u8>, JsValue> {
        Ok(self.idx()?.video.description.clone())
    }
    #[wasm_bindgen(getter)]
    pub fn samples(&self) -> Result<f64, JsValue> {
        Ok(self.idx()?.video.samples as f64)
    }
    #[wasm_bindgen(getter, js_name = codedWidth)]
    pub fn coded_width(&self) -> Result<u32, JsValue> {
        Ok(self.idx()?.coded.width)
    }
    #[wasm_bindgen(getter, js_name = codedHeight)]
    pub fn coded_height(&self) -> Result<u32, JsValue> {
        Ok(self.idx()?.coded.height)
    }
    /// The Opus track's codec (`opus`), `undefined` without one.
    #[wasm_bindgen(getter, js_name = audioCodec)]
    pub fn audio_codec(&self) -> Result<Option<String>, JsValue> {
        Ok(self.idx()?.audio.as_ref().map(|a| a.track.codec.clone()))
    }
    /// The `OpusHead` for `AudioDecoderConfig.description`.
    #[wasm_bindgen(getter, js_name = audioDescription)]
    pub fn audio_description(&self) -> Result<Option<Vec<u8>>, JsValue> {
        Ok(self
            .idx()?
            .audio
            .as_ref()
            .map(|a| a.track.description.clone()))
    }
    /// `[sampleRate, channels, priming, segment, packets]` of the Opus track.
    #[wasm_bindgen(getter, js_name = audioTiming)]
    pub fn audio_timing(&self) -> Result<Option<Box<[f64]>>, JsValue> {
        Ok(self.idx()?.audio.as_ref().map(|a| {
            vec![
                a.sample_rate as f64,
                a.channels as f64,
                a.priming as f64,
                a.segment as f64,
                a.track.samples as f64,
            ]
            .into_boxed_slice()
        }))
    }

    /// The keyframe a decode of video sample `sample` starts from.
    #[wasm_bindgen(js_name = keyframeAtOrBefore)]
    pub fn keyframe_at_or_before(&self, sample: f64) -> Result<f64, JsValue> {
        Ok(self.idx()?.keyframe_at_or_before(offset(sample, "sample")?) as f64)
    }

    /// The fetches ahead of video sample `from_sample` for `tier` (`540` or `1080`): flat
    /// `[from, to, firstSample, lastSample, …]`.
    pub fn plan(&self, from_sample: f64, tier: &str) -> Result<Box<[f64]>, JsValue> {
        let ahead = match tier {
            "540" => Ahead::for_tier(fin_media::jobs::ProxyTier::Scrub),
            "1080" => Ahead::for_tier(fin_media::jobs::ProxyTier::Preview),
            other => {
                return Err(js_error(
                    CoreError::new("INVALID_REQUEST", format!("no proxy tier {other:?}"))
                        .with_details(serde_json::json!({ "tier": other })),
                ));
            }
        };
        let spans = gop::plan(self.idx()?, offset(from_sample, "fromSample")?, ahead);
        Ok(spans
            .iter()
            .flat_map(|s| {
                [
                    s.from as f64,
                    s.to as f64,
                    s.first_sample as f64,
                    s.last_sample as f64,
                ]
            })
            .collect())
    }

    /// Reads video sample `sample` (or audio packet with `audio`): `undefined` when ready (take
    /// it with `take()`), else the `[from, to)` to fetch.
    pub fn chunk(&mut self, sample: f64, audio: bool) -> Result<Option<Box<[f64]>>, JsValue> {
        let n = offset(sample, "sample")?;
        let idx = self.index.as_ref().ok_or_else(|| {
            js_error(CoreError::new(
                "INVALID_REQUEST",
                "open() has not answered ready yet",
            ))
        })?;
        let step = if audio {
            demux::audio_chunk(&mut self.file, idx, n)
        } else {
            demux::chunk(&mut self.file, idx, n)
        };
        match step.map_err(js_error)? {
            Step::Ready(c) => {
                self.last = Some(ProxyChunk {
                    data: c.data,
                    key: c.key,
                    pts_us: c.pts_us as f64,
                    dur_us: c.dur_us as f64,
                });
                Ok(None)
            }
            Step::Need(n) => Ok(need(n)),
        }
    }

    /// The chunk the last ready `chunk()` read.
    pub fn take(&mut self) -> Option<ProxyChunk> {
        self.last.take()
    }
}

/// An asset's original sample table (`table.bin`): the one sampling rule (spec §10.2).
#[wasm_bindgen]
pub struct SourceFrames {
    table: SourceTable,
}

#[wasm_bindgen]
impl SourceFrames {
    #[wasm_bindgen(constructor)]
    pub fn new(table_bin: &[u8]) -> Result<SourceFrames, JsValue> {
        Ok(SourceFrames {
            table: SourceTable::from_bin(table_bin).map_err(js_error)?,
        })
    }

    /// The original frame (= the proxy's video sample) shown at source time `num/den` s, and
    /// whether the time is out of the source's range: `[index, outOfRange ? 1 : 0]`.
    #[wasm_bindgen(js_name = frameAt)]
    pub fn frame_at(&self, num: f64, den: f64) -> Result<Box<[f64]>, JsValue> {
        let whole = |v: f64| v.is_finite() && v.fract() == 0.0 && v.abs() <= 9.0e15;
        if !whole(num) || !whole(den) {
            return Err(js_error(CoreError::new(
                "INVALID_TIME",
                "the time is not a rational",
            )));
        }
        let t = Rational::new(num as i64, den as i64).map_err(js_error)?;
        let f = self.table.frame(t);
        Ok(vec![f.index as f64, f.out_of_range as u8 as f64].into_boxed_slice())
    }
}
