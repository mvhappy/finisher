//! The checks around an export's frames (6E plan Task 10, split from `render_video.rs` in Task
//! 19): the render manifest's (no proxy), the plan samples' contract, and the refusal a frame's
//! refusing skips fail the job with. See `render_video.rs` for the rules.

use std::collections::BTreeMap;

use fin_compositor::Skipped;
use fin_core::Rational;
use fin_jobs::JobError;
use fin_media::jobs::{PlanSample, RenderManifest, RenderRange};
use serde_json::{Value, json};

use super::job_error;

/// `PLAN_MISMATCH` with `reason` and `details` (internal: the host and the worker disagree).
pub(super) fn plan_mismatch(reason: &str, message: String, mut details: Value) -> JobError {
    details["reason"] = json!(reason);
    JobError::new("PLAN_MISMATCH", message).with_details(details)
}

/// Refuses a render manifest that lists any proxy (module docs).
pub(super) fn check_manifest(m: &RenderManifest) -> Result<(), JobError> {
    let assets: Vec<&str> = m
        .assets
        .iter()
        .filter(|a| !a.proxies.is_empty())
        .map(|a| a.asset.as_str())
        .collect();
    if assets.is_empty() {
        return Ok(());
    }
    Err(plan_mismatch(
        "proxyInRender",
        format!(
            "the render manifest lists a proxy for {} (an export reads originals only)",
            assets.join(", ")
        ),
        json!({ "assets": assets }),
    ))
}

/// The failure for frame `n`'s refusing skips (`code` is the first's). Spec §17's shape at
/// the top: the first refusing skip's own details (`CODEC_UNAVAILABLE {asset, codec,
/// direction}`, `ORIGINALS_MISSING {asset, reason}`, …), then `at`, `frame`, `items` (every
/// refusing skip of the frame) and, for `ORIGINALS_MISSING`, `assets` (each once).
pub(super) fn refusal(n: u64, t: Rational, code: &str, refusing: &[&Skipped]) -> JobError {
    let items: Vec<Value> = refusing
        .iter()
        .map(|s| json!({ "item": s.item, "kind": s.kind, "code": s.code, "details": s.details }))
        .collect();
    let mut details = match refusing.first().map(|s| &s.details) {
        Some(Value::Object(m)) => Value::Object(m.clone()),
        _ => json!({}),
    };
    details["at"] = json!(t);
    details["frame"] = json!(n);
    details["items"] = json!(items);
    if code == "ORIGINALS_MISSING" {
        let mut assets: Vec<Value> = Vec::new();
        for s in refusing.iter().filter(|s| s.code == code) {
            let a = json!({ "asset": s.details["asset"], "reason": s.details["reason"] });
            if !assets.contains(&a) {
                assets.push(a);
            }
        }
        details["assets"] = json!(assets);
    }
    let names: Vec<&str> = refusing.iter().map(|s| s.item.as_str()).collect();
    JobError::new(
        code,
        format!(
            "frame {n} at {t}: {} cannot be drawn ({code}); an export refuses what a look skips",
            names.join(", ")
        ),
    )
    .with_details(details)
}

/// The plan samples by frame index: exactly one at each of `range.sample_frames()` (module
/// docs). A sample at no frame of that set, or a second one on a frame, is
/// `PLAN_MISMATCH {reason: extraSample}`; a frame of the set without one, `noSample`.
pub(super) fn sampled_frames<'s>(
    range: &RenderRange,
    samples: &'s [PlanSample],
) -> Result<BTreeMap<u64, &'s str>, JobError> {
    let want = range.sample_frames();
    let mut by_frame = BTreeMap::new();
    for s in samples {
        let at_frame = frame_index(range, s.at);
        let n = at_frame.filter(|n| want.binary_search(n).is_ok());
        let extra = |why: &str| {
            plan_mismatch(
                "extraSample",
                format!("the plan sample at {} {why}", s.at),
                json!({ "at": s.at, "frame": at_frame }),
            )
        };
        let Some(n) = n else {
            return Err(extra("is at no sampled frame (0, every 10 s, the last)"));
        };
        if by_frame.insert(n, s.blake3.as_str()).is_some() {
            return Err(extra("is the second for its frame"));
        }
    }
    for n in want {
        if !by_frame.contains_key(&n) {
            let at = range.frame_time(n).map_err(job_error)?;
            return Err(plan_mismatch(
                "noSample",
                format!("frame {n} at {at} has no plan sample"),
                json!({ "at": at, "frame": n }),
            ));
        }
    }
    Ok(by_frame)
}

/// The output frame at `t`: `(t − from) × rate` when it is a whole number below `N`.
fn frame_index(range: &RenderRange, t: Rational) -> Option<u64> {
    let x = t
        .checked_sub(range.from)
        .ok()?
        .checked_mul(range.rate)
        .ok()?;
    if x.den() != 1 || x.is_negative() {
        return None;
    }
    u64::try_from(x.num()).ok().filter(|&n| n < range.frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range_25s() -> RenderRange {
        let r = |n| Rational::from_int(n);
        RenderRange::of(r(0), r(25), r(30), r(25)).unwrap()
    }

    fn at_frames(range: &RenderRange, frames: &[u64]) -> Vec<PlanSample> {
        frames
            .iter()
            .map(|&n| PlanSample {
                at: range.frame_time(n).unwrap(),
                blake3: format!("{n:064}"),
            })
            .collect()
    }

    fn reason(e: &JobError) -> (&str, &Value) {
        assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
        (e.details["reason"].as_str().unwrap(), &e.details["frame"])
    }

    fn skip(item: &str, code: &str, details: Value) -> Skipped {
        Skipped {
            item: item.into(),
            kind: fin_core::eval::ItemKind::Clip,
            code: code.into(),
            details,
            drawn: false,
        }
    }

    #[test]
    fn a_refusal_keeps_the_first_skips_details_at_the_top() {
        let t = Rational::new(1, 2).unwrap();
        let codec = skip(
            "c2",
            "CODEC_UNAVAILABLE",
            json!({ "asset": "a2", "codec": "h264", "direction": "decode" }),
        );
        let other = skip("c3", "LAYER_UNAVAILABLE", json!({ "reason": "notYet" }));
        let e = refusal(15, t, "CODEC_UNAVAILABLE", &[&codec, &other]);
        assert_eq!(e.code, "CODEC_UNAVAILABLE");
        let d = &e.details;
        assert_eq!(
            (&d["asset"], &d["codec"], &d["direction"]),
            (&json!("a2"), &json!("h264"), &json!("decode"))
        );
        assert_eq!((&d["at"], &d["frame"]), (&json!(t), &json!(15)));
        assert_eq!(
            d["items"][1],
            json!({ "item": "c3", "kind": "clip", "code": "LAYER_UNAVAILABLE", "details": { "reason": "notYet" } })
        );
        assert!(d.get("assets").is_none());
        // `ORIGINALS_MISSING`: the first's `{asset, reason}` on top, every asset listed once.
        let gone = |item, asset| {
            skip(
                item,
                "ORIGINALS_MISSING",
                json!({ "asset": asset, "reason": "missing" }),
            )
        };
        let (a, b, c) = (gone("c1", "a1"), gone("c2", "a1"), gone("c3", "a3"));
        let e = refusal(0, t, "ORIGINALS_MISSING", &[&a, &b, &c]);
        assert_eq!(
            (&e.details["asset"], &e.details["reason"]),
            (&json!("a1"), &json!("missing"))
        );
        assert_eq!(
            e.details["assets"],
            json!([{ "asset": "a1", "reason": "missing" }, { "asset": "a3", "reason": "missing" }])
        );
        // A skip whose details are not an object still gets the frame's facts.
        let odd = skip("c1", "LAYER_UNAVAILABLE", json!("text"));
        assert_eq!(
            refusal(3, t, "LAYER_UNAVAILABLE", &[&odd]).details["frame"],
            3
        );
    }

    #[test]
    fn samples_are_exactly_the_contract() {
        let g = range_25s();
        let good = at_frames(&g, &[0, 300, 600, 749]);
        let ok = sampled_frames(&g, &good).unwrap();
        assert_eq!(ok.keys().copied().collect::<Vec<_>>(), g.sample_frames());
        // In any order.
        let shuffled = at_frames(&g, &[749, 0, 600, 300]);
        assert!(sampled_frames(&g, &shuffled).is_ok());
        // A missing 10 s sample, a missing first or last.
        for (frames, missing) in [
            (&[0, 300, 749][..], 600),
            (&[300, 600, 749][..], 0),
            (&[0, 300, 600][..], 749),
        ] {
            let samples = at_frames(&g, frames);
            let e = sampled_frames(&g, &samples).unwrap_err();
            assert_eq!(reason(&e), ("noSample", &json!(missing)));
        }
        // Two samples on one frame, a sample on a frame outside the set, one off the grid.
        let twice = at_frames(&g, &[0, 0, 300, 600, 749]);
        let e = sampled_frames(&g, &twice).unwrap_err();
        assert_eq!(reason(&e), ("extraSample", &json!(0)));
        let extra = at_frames(&g, &[0, 1, 300, 600, 749]);
        let e = sampled_frames(&g, &extra).unwrap_err();
        assert_eq!(reason(&e), ("extraSample", &json!(1)));
        let mut off = at_frames(&g, &[0, 300, 600, 749]);
        off.push(PlanSample {
            at: Rational::new(1, 60).unwrap(),
            blake3: "0".repeat(64),
        });
        let e = sampled_frames(&g, &off).unwrap_err();
        assert_eq!(reason(&e), ("extraSample", &Value::Null));
        assert_eq!(e.details["at"], json!(Rational::new(1, 60).unwrap()));
    }
}
