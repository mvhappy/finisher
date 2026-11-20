//! The A0 corpus's generated sources (6C Task 11), shared by `tests/a0.rs` and the worklet
//! build's corpus runs (6F Task 7): a source spec of a corpus plan is per-channel lists of signal
//! components from [`super::signals`], summed in order, `secs` long; a source at a `rate` other
//! than 48,000 is generated at that rate and converted by [`Resampler`] fed `block` frames at a
//! time, as `fin-workers`' `DecodedSource` does.

use std::collections::BTreeMap;

use serde_json::Value;

use super::signals::{db_to_amp, noise, pink, sine, sweep, tone_burst};
use crate::channels::Canonical;
use crate::{RATE, Resampler, Stereo};

fn num(v: &Value, key: &str) -> f64 {
    v[key]
        .as_f64()
        .unwrap_or_else(|| panic!("signal {v}: no number `{key}`"))
}

/// One signal component, `secs` long at `rate`.
fn component(c: &Value, secs: f64, rate: u32) -> Vec<f32> {
    let db = num(c, "db");
    let scaled = |x: Vec<f32>| -> Vec<f32> {
        let a = db_to_amp(db) as f32;
        x.into_iter().map(|v| v * a).collect()
    };
    let seed = || c["seed"].as_u64().expect("a noise seed");
    match c["kind"].as_str() {
        Some("sine") => sine(num(c, "hz"), db, secs, rate),
        Some("sweep") => scaled(sweep(num(c, "from"), num(c, "to"), secs, rate)),
        Some("noise") => scaled(noise(seed(), secs, rate)),
        Some("pink") => scaled(pink(seed(), secs, rate)),
        Some("burst") => tone_burst(
            num(c, "hz"),
            db,
            num(c, "start"),
            num(c, "burst"),
            secs,
            rate,
        ),
        _ => panic!("unknown signal component {c}"),
    }
}

/// The components of one channel, summed in order.
fn channel(list: &Value, secs: f64, rate: u32) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::new();
    for c in list.as_array().expect("a list of signal components") {
        let x = component(c, secs, rate);
        if out.is_empty() {
            out = x;
        } else {
            for (o, v) in out.iter_mut().zip(x) {
                *o += v;
            }
        }
    }
    out
}

/// `x` at `rate` converted to 48 kHz, fed to the resampler `block` frames at a time.
fn to_48k(x: Vec<f32>, rate: u32, block: usize) -> Vec<f32> {
    if rate == RATE {
        return x;
    }
    let mut rs = Resampler::new(rate, RATE).unwrap();
    let mut out = Vec::new();
    for part in x.chunks(block) {
        rs.process(part, &mut out);
    }
    rs.finish(&mut out);
    out
}

/// The plan's sources; one at another rate is resampled in chunks of `block` frames.
pub fn sources(spec: &Value, block: usize) -> BTreeMap<String, Canonical> {
    let spec = spec.as_object().expect("`sources` maps assets to signals");
    spec.iter()
        .map(|(asset, s)| {
            let secs = num(s, "secs");
            let rate = s["rate"].as_u64().map_or(RATE, |r| r as u32);
            let ch = |list: &Value| to_48k(channel(list, secs, rate), rate, block);
            let c = match s.get("mono") {
                Some(m) => Canonical::Mono(ch(m)),
                None => Canonical::Stereo(Stereo {
                    l: ch(&s["l"]),
                    r: ch(&s["r"]),
                }),
            };
            (asset.clone(), c)
        })
        .collect()
}
