//! The preflight's per-asset and per-item refusals: originals, changed files, codecs, captions
//! and layer verdicts. Each is one refusal listing every asset or item it is about.

use std::collections::BTreeSet;

use fin_core::CoreError;
use serde_json::{Map, Value, json};

use super::{LayerFact, PreflightFacts};
use crate::backend::{BACKENDS, Os};
use crate::export::choose::CapsView;
use crate::export::facts::OriginalState;
use crate::export::severity::{self, Severity};
use crate::jobs::{CapLevel, Direction, audio_decoder_for};
use crate::{AudioCodec, VideoCodec};

/// How many ids a message names before "and N more" (the details list them all).
const NAMED: usize = 5;

fn names<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    let ids: Vec<&str> = ids.into_iter().collect();
    let shown = ids
        .iter()
        .take(NAMED)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    match ids.len().saturating_sub(NAMED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

fn state_name(s: OriginalState) -> &'static str {
    match s {
        OriginalState::Ok => "ok",
        OriginalState::Missing => "missing",
        OriginalState::Link => "link",
        OriginalState::CloudOnly => "cloudOnly",
        OriginalState::Escapes => "escapes",
        OriginalState::Changed => "changed",
        OriginalState::Io => "io",
        OriginalState::Unmapped => "unmapped",
    }
}

/// `ORIGINALS_MISSING {assets: [{asset, reason, proxy?}]}`: every original that cannot be read,
/// whether or not a proxy of it exists (owner answer 4).
pub(super) fn originals(f: &PreflightFacts) -> Option<CoreError> {
    let mut gone: Vec<(&str, &str)> = f
        .render
        .originals
        .iter()
        .filter(|o| o.state != OriginalState::Ok)
        .map(|o| (o.asset.as_str(), state_name(o.state)))
        .collect();
    // An asset the range reaches with no row at all is never a silent pass (Decision 8).
    for a in &f.render.refs.assets {
        if !f.render.originals.iter().any(|o| &o.asset == a) {
            gone.push((a.as_str(), "notInManifest"));
        }
    }
    if gone.is_empty() {
        return None;
    }
    let mut proxied = false;
    let rows: Vec<Value> = gone
        .iter()
        .map(|(asset, reason)| {
            let mut row = json!({ "asset": asset, "reason": reason });
            if f.proxies.iter().any(|p| p.as_str() == *asset) {
                row["proxy"] = json!(true);
                proxied = true;
            }
            row
        })
        .collect();
    let listed = names(gone.iter().map(|(a, _)| *a));
    let mut message = format!(
        "{} original file{} the range needs cannot be read: {listed}",
        gone.len(),
        if gone.len() == 1 { "" } else { "s" },
    );
    if proxied {
        message.push_str(" (an export never uses a proxy in place of an original)");
    }
    // A file the host refused as `changed` is there, but not the one the asset was added from.
    let fix = if gone.iter().any(|(_, r)| *r == "changed") {
        "a file changed since it was added: re-add the asset, or restore the file; reconnect \
         or restore any other original, then run fin render again"
    } else {
        "reconnect or restore the original files (bring an offline library back), then run fin \
         render again"
    };
    Some(
        CoreError::new("ORIGINALS_MISSING", message)
            .with_details(json!({ "assets": rows }))
            .with_fix(fix),
    )
}

/// `ASSET_CHANGED {asset, assets: [{asset}]}`: an original whose fast fingerprint is not the
/// model's (a fact without the comparison counts as changed).
pub(super) fn changed(f: &PreflightFacts) -> Option<CoreError> {
    let moved: Vec<&str> = f
        .render
        .originals
        .iter()
        .filter(|o| o.state == OriginalState::Ok && o.fingerprint_matches != Some(true))
        .map(|o| o.asset.as_str())
        .collect();
    let first = *moved.first()?;
    let rows: Vec<Value> = moved.iter().map(|a| json!({ "asset": a })).collect();
    Some(
        CoreError::new(
            "ASSET_CHANGED",
            format!(
                "the file of {} changed since it was added: {}",
                if moved.len() == 1 {
                    "an asset"
                } else {
                    "assets"
                },
                names(moved.iter().copied())
            ),
        )
        .with_details(json!({ "asset": first, "assets": rows }))
        .with_fix(
            "restore the original file, or add the changed file as a new asset and use it in the \
             timeline",
        ),
    )
}

fn video_decodes(view: &CapsView, os: Os, codec: VideoCodec) -> bool {
    match view {
        // Every row of the codec counts: the facts name a source's profile number but not its
        // depth or chroma, which pick a row (`Profile::of`); the worker refuses typed when the
        // source's own row does not decode.
        CapsView::V2(c) => c.rows(codec).any(|r| r.decode.available()),
        CapsView::Static => BACKENDS
            .iter()
            .any(|b| b.serves_without_answer(os, Direction::Decode, codec)),
    }
}

/// A v2 audio row when the answer has one (6C Task 17), else this build's decoders (the
/// worker is the same build).
/// Whether the answer is unsure of `codec`'s decode: a row of it `unknown` (the probe ran out of
/// time on a busy machine, #1018: the answer is provisional and asked for again).
fn video_unknown(view: &CapsView, codec: VideoCodec) -> bool {
    match view {
        CapsView::V2(c) => c.rows(codec).any(|r| r.decode == CapLevel::Unknown),
        CapsView::Static => false,
    }
}

fn audio_decodes(view: &CapsView, codec: AudioCodec) -> bool {
    let row = match view {
        // The codec's base row (AAC: AAC-LC), not a profile's (HE-AAC).
        CapsView::V2(c) => c
            .audio
            .iter()
            .find(|r| r.codec == codec && r.profile.is_none()),
        CapsView::Static => None,
    };
    match row {
        Some(r) => r.decode.available(),
        None => audio_decoder_for(Some(codec)).is_some(),
    }
}

/// `CODEC_UNAVAILABLE {asset, codec, direction: decode, assets: [{asset, track, codec,
/// direction} | {asset, reason: probe, probeError}]}`: every source nothing here decodes, and
/// every media original whose shallow probe failed.
pub(super) fn codecs(f: &PreflightFacts) -> Option<CoreError> {
    let os = f.os.unwrap_or_else(Os::current);
    let view = f.caps_view();
    let mut rows: Vec<Value> = Vec::new();
    for o in &f.render.originals {
        if let (OriginalState::Ok, Some(code)) = (o.state, &o.probe_error) {
            rows.push(json!({ "asset": o.asset, "reason": "probe", "probeError": code }));
        }
    }
    let mut unsure = false;
    for c in &f.render.codecs {
        if let Some(v) = c.video.filter(|v| !video_decodes(&view, os, v.codec)) {
            unsure |= video_unknown(&view, v.codec);
            rows.push(json!({ "asset": c.asset, "track": "video", "codec": v.codec, "direction": "decode" }));
        }
        if let Some(a) = c.audio.filter(|a| !audio_decodes(&view, a.codec)) {
            rows.push(json!({ "asset": c.asset, "track": "audio", "codec": a.codec, "direction": "decode" }));
        }
    }
    let first = rows.first()?.clone();
    let mut seen = BTreeSet::new();
    let assets: Vec<&str> = rows
        .iter()
        .filter_map(|r| r["asset"].as_str())
        .filter(|a| seen.insert(*a))
        .collect();
    let mut details = json!({ "asset": first["asset"], "direction": "decode", "assets": rows });
    if let Some(codec) = first.get("codec") {
        details["codec"] = codec.clone();
    }
    Some(
        CoreError::new(
            "CODEC_UNAVAILABLE",
            format!(
                "nothing on this machine decodes the sources {}",
                names(assets)
            ),
        )
        .with_details(details)
        .with_fix(if unsure {
            // Review N2: no decoder confirmed only because the probe ran out of time.
            "the capability check ran out of time on a busy machine and runs again within \
             minutes: run fin render again then; see fin media caps for what this machine \
             decodes"
        } else {
            "see fin media caps for what this machine decodes; the codec plugin adds more, or \
             transcode the sources"
        }),
    )
}

/// `CAPTIONS_UNMEASURED {items, keys, captions}`: every caption block in the range without a
/// layout, the font keys concerned (sorted, once each) and each block's reason.
pub(super) fn captions(f: &PreflightFacts) -> Option<CoreError> {
    let u = &f.render.refs.unmeasured;
    if u.is_empty() {
        return None;
    }
    let items: Vec<&str> = u.iter().map(|c| c.item.as_str()).collect();
    let keys: BTreeSet<&str> = u
        .iter()
        .flat_map(|c| c.keys.iter().map(String::as_str))
        .collect();
    Some(
        CoreError::new(
            "CAPTIONS_UNMEASURED",
            format!(
                "captions in the range have no layout: {}",
                names(items.iter().copied())
            ),
        )
        .with_details(json!({ "items": items, "keys": keys, "captions": u }))
        .with_fix("fetch the fonts the captions use (fin fonts fetch), then run fin render again"),
    )
}

/// The layer codes with a refusal of their own, in this order; any other refusing code
/// follows, in the order first met.
const LAYER_ORDER: [&str; 8] = [
    "LAYER_UNAVAILABLE",
    "MATTE_MISSING",
    "LUT_INVALID",
    "TEMPLATE_INVALID",
    "TEMPLATE_UNCHECKED",
    "SVG_UNSAFE",
    "SVG_INVALID",
    "MEDIA_LIMIT",
];

/// The layer verdicts grouped by code: the refusing ones (by `export::severity`) and the
/// warning ones, each code once listing every entry.
pub(super) fn layers(f: &PreflightFacts) -> (Vec<CoreError>, Vec<CoreError>) {
    let mut groups: Vec<(&str, Vec<&LayerFact>)> = Vec::new();
    for l in &f.layers {
        match groups.iter_mut().find(|(c, _)| *c == l.code) {
            Some((_, facts)) => facts.push(l),
            None => groups.push((l.code.as_str(), vec![l])),
        }
    }
    let rank = |code: &str| {
        LAYER_ORDER
            .iter()
            .position(|c| *c == code)
            .unwrap_or(LAYER_ORDER.len())
    };
    // Stable: codes outside the table keep the order first met.
    groups.sort_by_key(|(c, _)| rank(c));
    let (mut refuse, mut warn) = (Vec::new(), Vec::new());
    for (code, facts) in groups {
        let e = layer_error(code, &facts);
        match severity::of(code) {
            Severity::Refuse => refuse.push(e),
            Severity::Warn => warn.push(e),
        }
    }
    (refuse, warn)
}

/// One entry of a layer refusal's `items` (the catalogue's `ExportSkipRow`): its code, item and
/// asset, and its details, beside them for `LAYER_UNAVAILABLE` (spec 6 §17: `{items: [{item,
/// code}]}`, with its `reason`, `kind` or `transition`), else nested, as the worker lists a
/// frame's skips.
fn skip_row(l: &LayerFact) -> Value {
    let mut row = Map::new();
    row.insert("code".into(), json!(l.code));
    if let Some(i) = &l.item {
        row.insert("item".into(), json!(i));
    }
    if let Some(a) = &l.asset {
        row.insert("asset".into(), json!(a));
    }
    if l.code == "LAYER_UNAVAILABLE" {
        for (k, v) in &l.details {
            row.entry(k.clone()).or_insert_with(|| v.clone());
        }
    } else if !l.details.is_empty() {
        row.insert("details".into(), Value::Object(l.details.clone()));
    }
    Value::Object(row)
}

/// A code's refusal (or warning) for its layer verdicts: `LAYER_UNAVAILABLE {items}`; any other
/// code in its own shape, the first entry's (`item`, `asset` and its details), listing every
/// entry as `items` (so a verdict of a code another check raised merges into it,
/// `merge_same_code`).
fn layer_error(code: &str, facts: &[&LayerFact]) -> CoreError {
    let rows: Vec<Value> = facts.iter().map(|l| skip_row(l)).collect();
    // A list entry's matte names the entry too (arch D47); a frame's limit names no layer.
    let ids: Vec<String> = facts
        .iter()
        .filter_map(|l| {
            let id = l.item.as_deref().or(l.asset.as_deref());
            let mask = l.details.get("mask").and_then(Value::as_str);
            match (id, mask) {
                (Some(id), Some(mask)) if code == "MATTE_MISSING" => {
                    Some(format!("{id} (mask {mask})"))
                }
                (Some(id), _) => Some(id.to_string()),
                (None, _) if code == "MEDIA_LIMIT" => None,
                (None, _) => Some("?".to_string()),
            }
        })
        .collect();
    let listed = names(ids.iter().map(String::as_str));
    let mut details = match (code, facts.first()) {
        ("LAYER_UNAVAILABLE", _) | (_, None) => Map::new(),
        (_, Some(first)) => {
            let mut own = Map::new();
            if let Some(i) = &first.item {
                own.insert("item".into(), json!(i));
            }
            if let Some(a) = &first.asset {
                own.insert("asset".into(), json!(a));
            }
            for (k, v) in &first.details {
                own.entry(k.clone()).or_insert_with(|| v.clone());
            }
            own
        }
    };
    // A side of a transition of a kind this build does not draw (a pack's, arch D47, until 8H).
    let transition = facts.iter().any(|l| l.details.contains_key("transition"));
    details.insert("items".into(), Value::Array(rows));
    let (message, fix) = match code {
        "LAYER_UNAVAILABLE" => (
            format!("layers in the range cannot be drawn in an export: {listed}"),
            Some(if transition {
                "set the pack transitions to dissolve (fin transition set --kind dissolve) or \
                 remove them, remove or replace any other layers, or export a range without them \
                 (fin look shows what is skipped)"
            } else {
                "remove or replace those layers, or export a range without them (fin look shows what is skipped)"
            }),
        ),
        "MATTE_MISSING" => (
            format!(
                "the matte of {listed} is missing (a look draws it unmasked; an export refuses)"
            ),
            Some("restore the matte or remove the mask"),
        ),
        "LUT_INVALID" => (
            format!("the LUT {listed} cannot be read"),
            Some("fix or replace the .cube file, or remove the effect that uses it"),
        ),
        "TEMPLATE_INVALID" => (
            format!("the graphic template {listed} is invalid"),
            Some("fix or replace the template, or remove the graphics that use it"),
        ),
        // The template checks the preflight ran (Task 19): one that could not run, or not in time.
        "TEMPLATE_UNCHECKED" => (
            format!("the graphic template {listed} could not be checked here"),
            Some("run fin render again when media workers are available (fin status)"),
        ),
        // The SVG checks the preflight ran (Task 19): the check's own refusal.
        "SVG_UNSAFE" | "SVG_INVALID" => (
            format!("the SVG {listed} cannot be drawn ({code})"),
            Some("fix or replace the SVG, or remove the layers that use it"),
        ),
        "MEDIA_LIMIT" => {
            let (message, fix) = mask_limits(facts, &listed);
            return error(code, message, details, Some(fix));
        }
        _ => (format!("{code} for {listed} in the range"), None),
    };
    error(code, message, details, fix.map(str::to_string))
}

fn error(
    code: &str,
    message: String,
    details: Map<String, Value>,
    fix: Option<String>,
) -> CoreError {
    CoreError {
        code: code.to_string(),
        message,
        details: Value::Object(details),
        fix,
        class: None,
    }
}

/// `MEDIA_LIMIT`'s message and fix for the mask list's limits (arch D47): `masks` names the
/// layers (`listed`), `matteTracks` the frame's most composites; any other limit its own.
fn mask_limits(facts: &[&LayerFact], listed: &str) -> (String, String) {
    let limit = |l: &&&LayerFact| {
        l.details
            .get("limit")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let number = |l: &LayerFact, k: &str| l.details.get(k).and_then(Value::as_u64).unwrap_or(0);
    let (mut said, mut fixes) = (Vec::new(), Vec::new());
    if let Some(l) = facts.iter().find(|l| limit(l).as_deref() == Some("masks")) {
        said.push(format!("more than {} masks on {listed}", number(l, "max")));
        fixes.push(format!(
            "remove masks (at most {} a layer)",
            number(l, "max")
        ));
    }
    if let Some(l) = facts
        .iter()
        .find(|l| limit(l).as_deref() == Some("matteTracks"))
    {
        said.push(format!(
            "a frame of the range needs {} track matte composites, more than {}",
            number(l, "count"),
            number(l, "max")
        ));
        fixes.push(format!(
            "use fewer matte tracks at once (at most {} a frame)",
            number(l, "max")
        ));
    }
    let others: BTreeSet<String> = facts
        .iter()
        .filter_map(|l| limit(&l))
        .filter(|k| k != "masks" && k != "matteTracks")
        .collect();
    if !others.is_empty() {
        let others: Vec<String> = others.into_iter().collect();
        said.push(format!("past the limit {} in the range", others.join(", ")));
    }
    let fix = if fixes.is_empty() {
        "export a shorter or simpler range".to_string()
    } else {
        fixes.join(", and ")
    };
    (said.join("; "), fix)
}
