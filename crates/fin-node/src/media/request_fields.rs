//! A media RPC's own request fields (control-plane spec §4.3; #254): every refusal of one, of a
//! bad shape or out of range, is `INVALID_REQUEST {field}`, the field named by its path in the
//! RPC's request (`sample.rate.fps`), with a fix. The host checks them before it reads anything
//! (`mediaFramesCheck`, `mediaThumbsCheck`), and the plans check them again the same way.
//! Fields the host fills (a plan's `gpu`, its probe's facts) are never the client's: their
//! refusals stay the params' `JOB_PARAMS_INVALID`, or the plan's own `INVALID_REQUEST` naming
//! the plan.
//!
//! Times and rates are strict here: the canonical spelling only (`FromStr` for `Rational`), as
//! for every input from users and clients; serde's lenient decode is for stored data.

use fin_core::{CoreError, Rational};
use fin_media::frames::{MAX_FEED_SIDE, MIN_FEED_SIDE};
use fin_media::jobs::{FeedFormat, FramesRange, FramesSample, check_request_fields};
use serde_json::{Map, Value, json};

/// The request fields `media.frames` takes, as its plan and params name them.
pub(crate) const FRAMES_FIELDS: &[&str] = &["maxSide", "format", "sample", "range"];

/// `INVALID_REQUEST {field}` of `rpc`: `"{rpc}: {field}: {why}"`, with `fix` or the default one.
pub(crate) fn field_refusal(rpc: &str, field: &str, why: &str, fix: Option<String>) -> CoreError {
    CoreError::new("INVALID_REQUEST", format!("{rpc}: {field}: {why}"))
        .with_details(json!({ "field": field }))
        .with_fix(
            fix.unwrap_or_else(|| format!("correct {field} in the {rpc} request and ask again")),
        )
}

/// A plan's `JOB_PARAMS_INVALID {field}` (fin-media's params checks, which a plan shares) of one
/// of `own`, the request's own fields (or a path inside one), as the refusal of the RPC that
/// asked for the plan: `INVALID_REQUEST {field}`, its message and fix naming the field as `rpc`
/// takes it, without the params' `params.` prefix. Any other error passes through: a host-filled
/// field (`gpu.*`) is not the client's to correct.
pub(crate) fn request_refusal(rpc: &str, own: &[&str], e: CoreError) -> CoreError {
    if e.code != "JOB_PARAMS_INVALID" {
        return e;
    }
    let Some(field) = e.details.get("field").and_then(|f| f.as_str()) else {
        return e;
    };
    let ours = own.iter().any(|o| {
        field == *o
            || field
                .strip_prefix(o)
                .is_some_and(|rest| rest.starts_with('.'))
    });
    if !ours {
        return e;
    }
    let why = e
        .message
        .strip_prefix(&format!("params.{field}: "))
        .unwrap_or(&e.message);
    field_refusal(rpc, field, why, None)
}

/// A client's rational at `field`: a string in canonical form.
fn rational(rpc: &str, field: &str, v: &Value) -> Result<Rational, CoreError> {
    let Some(s) = v.as_str() else {
        return Err(field_refusal(
            rpc,
            field,
            &format!("a rational string such as \"1/2\", not {v}"),
            None,
        ));
    };
    s.parse::<Rational>()
        .map_err(|e| field_refusal(rpc, field, &e.message, e.fix))
}

/// `v` as an object of exactly `keys`, else a refusal at `field` naming them.
fn object_of<'a>(
    rpc: &str,
    field: &str,
    v: &'a Value,
    keys: &[&str],
) -> Result<&'a Map<String, Value>, CoreError> {
    let shape = || {
        let names = keys.join(", ");
        field_refusal(rpc, field, &format!("an object {{{names}}}, not {v}"), None)
    };
    let o = v.as_object().ok_or_else(shape)?;
    if o.keys().any(|k| !keys.contains(&k.as_str())) {
        return Err(shape());
    }
    Ok(o)
}

/// A present, non-null field of `o`.
fn present<'a>(o: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    o.get(key).filter(|v| !v.is_null())
}

fn required<'a>(
    rpc: &str,
    field: &str,
    o: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a Value, CoreError> {
    present(o, key).ok_or_else(|| field_refusal(rpc, field, "required", None))
}

/// `media.frames`' own fields of `request` (or of its plan's request, which holds them under the
/// same names; other keys are not looked at), each checked for its shape and then for its range:
/// `INVALID_REQUEST {field}` for the first that fails.
pub(crate) fn frames_fields(rpc: &str, request: &Value) -> Result<(), CoreError> {
    let Some(o) = request.as_object() else {
        return Err(CoreError::new(
            "INVALID_REQUEST",
            format!("{rpc}: the request is not an object"),
        ));
    };
    let max_side = match present(o, "maxSide") {
        None => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or_else(|| {
                    field_refusal(
                        rpc,
                        "maxSide",
                        &format!("a whole number from {MIN_FEED_SIDE} to {MAX_FEED_SIDE}, not {v}"),
                        None,
                    )
                })?,
        ),
    };
    if let Some(v) = present(o, "format") {
        serde_json::from_value::<FeedFormat>(v.clone())
            .map_err(|_| field_refusal(rpc, "format", &format!("rgb8 or gray8, not {v}"), None))?;
    }
    let sample = sample(rpc, required(rpc, "sample", o, "sample")?)?;
    let range = match present(o, "range") {
        None => None,
        Some(v) => {
            let r = object_of(rpc, "range", v, &["start", "end"])?;
            Some(FramesRange {
                start: rational(
                    rpc,
                    "range.start",
                    required(rpc, "range.start", r, "start")?,
                )?,
                end: rational(rpc, "range.end", required(rpc, "range.end", r, "end")?)?,
            })
        }
    };
    let side = max_side.unwrap_or(fin_media::frames::DEFAULT_FEED_SIDE);
    check_request_fields(&sample, side, range.as_ref())
        .map_err(|e| request_refusal(rpc, FRAMES_FIELDS, e))
}

fn sample(rpc: &str, v: &Value) -> Result<FramesSample, CoreError> {
    let one = || {
        field_refusal(
            rpc,
            "sample",
            &format!(
                "one of {{\"times\": {{\"times\": [t, …]}}}}, {{\"stride\": {{\"everyFrames\": n}}}} \
                 or {{\"rate\": {{\"fps\": r}}}}, not {v}"
            ),
            None,
        )
    };
    let o = v.as_object().ok_or_else(one)?;
    let mut entries = o.iter();
    let (Some((kind, inner)), None) = (entries.next(), entries.next()) else {
        return Err(one());
    };
    match kind.as_str() {
        "times" => {
            let t = object_of(rpc, "sample.times", inner, &["times"])?;
            let field = "sample.times.times";
            let list = required(rpc, field, t, "times")?;
            let items = list.as_array().ok_or_else(|| {
                field_refusal(rpc, field, &format!("a list of times, not {list}"), None)
            })?;
            let times = items
                .iter()
                .map(|t| rational(rpc, field, t))
                .collect::<Result<_, _>>()?;
            Ok(FramesSample::Times { times })
        }
        "stride" => {
            let s = object_of(rpc, "sample.stride", inner, &["everyFrames"])?;
            let field = "sample.stride.everyFrames";
            let n = required(rpc, field, s, "everyFrames")?;
            let every_frames = n
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| {
                    field_refusal(
                        rpc,
                        field,
                        &format!("a whole number, at least 1, not {n}"),
                        None,
                    )
                })?;
            Ok(FramesSample::Stride { every_frames })
        }
        "rate" => {
            let r = object_of(rpc, "sample.rate", inner, &["fps"])?;
            let field = "sample.rate.fps";
            let fps = rational(rpc, field, required(rpc, field, r, "fps")?)?;
            Ok(FramesSample::Rate { fps })
        }
        _ => Err(one()),
    }
}

/// `media.thumbs`' `at` (a list of times, each canonical): `INVALID_REQUEST {field: at}`. Its
/// count and sign are the host's own checks.
pub(crate) fn thumbs_times(rpc: &str, at: &Value) -> Result<(), CoreError> {
    let items = at
        .as_array()
        .ok_or_else(|| field_refusal(rpc, "at", &format!("a list of times, not {at}"), None))?;
    items
        .iter()
        .try_for_each(|t| rational(rpc, "at", t).map(drop))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(r: Result<(), CoreError>) -> (String, String) {
        let e = r.expect_err("refused");
        let field = e.details["field"].as_str().unwrap_or("").to_string();
        (e.code.to_string(), field)
    }

    #[test]
    fn frames_fields_name_the_rpc_s_paths() {
        let rpc = "media.frames";
        let cases = [
            (
                json!({ "sample": { "stride": { "everyFrames": 1 } }, "maxSide": 70000 }),
                "maxSide",
            ),
            (
                json!({ "sample": { "stride": { "everyFrames": 1 } }, "maxSide": 64.5 }),
                "maxSide",
            ),
            (
                json!({ "sample": { "stride": { "everyFrames": 1 } }, "maxSide": 1 }),
                "maxSide",
            ),
            (json!({ "sample": "x" }), "sample"),
            (json!({}), "sample"),
            (
                json!({ "sample": { "stride": { "everyFrames": -1 } } }),
                "sample.stride.everyFrames",
            ),
            (
                json!({ "sample": { "stride": { "everyFrames": 0 } } }),
                "sample.stride.everyFrames",
            ),
            (
                json!({ "sample": { "times": { "times": ["abc"] } } }),
                "sample.times.times",
            ),
            (
                json!({ "sample": { "times": { "times": ["+1"] } } }),
                "sample.times.times",
            ),
            (
                json!({ "sample": { "rate": { "fps": "0" } } }),
                "sample.rate.fps",
            ),
            (
                json!({ "sample": { "rate": { "fps": "1" } }, "range": { "start": "x", "end": "1" } }),
                "range.start",
            ),
            (
                json!({ "sample": { "stride": { "everyFrames": 1 } }, "range": { "start": "0", "end": "1" } }),
                "range",
            ),
        ];
        for (req, field) in cases {
            assert_eq!(
                refused(frames_fields(rpc, &req)),
                ("INVALID_REQUEST".to_string(), field.to_string()),
                "{req}"
            );
        }
        frames_fields(rpc, &json!({ "sample": { "rate": { "fps": "30000/1001" } }, "range": { "start": "0", "end": "1/2" }, "format": "gray8", "maxSide": 64 }))
            .expect("fine");
        frames_fields(
            rpc,
            &json!({ "sample": { "times": { "times": ["0", "1/5"] } }, "maxSide": null }),
        )
        .expect("fine");
    }

    #[test]
    fn request_refusal_maps_only_the_request_s_own_fields() {
        let params = |field: &str| {
            CoreError::new("JOB_PARAMS_INVALID", format!("params.{field}: bad"))
                .with_details(json!({ "field": field }))
        };
        let e = request_refusal("media.frames", FRAMES_FIELDS, params("sample.rate.fps"));
        assert_eq!(
            (e.code.as_str(), e.message.as_str()),
            ("INVALID_REQUEST", "media.frames: sample.rate.fps: bad")
        );
        assert!(e.fix.is_some());
        for host in ["gpu.driverId", "gpu.backend", "samples", "key"] {
            let e = request_refusal("media.frames", FRAMES_FIELDS, params(host));
            assert_eq!(e.code, "JOB_PARAMS_INVALID", "{host}");
        }
    }

    #[test]
    fn thumbs_times_are_canonical() {
        for at in [
            json!(["+1"]),
            json!(["abc"]),
            json!(["2/4"]),
            json!([1]),
            json!("0"),
        ] {
            let e = thumbs_times("media.thumbs", &at).expect_err("refused");
            assert_eq!(e.code, "INVALID_REQUEST");
            assert_eq!(e.details["field"], "at");
            assert!(e.message.starts_with("media.thumbs: at: "), "{}", e.message);
        }
        thumbs_times("media.thumbs", &json!(["0", "1/5"])).expect("fine");
    }
}
