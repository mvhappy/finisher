//! The export preflight (6E plan Task 8a; Decisions 5, 7, 9, 10, 11; review focus 1 and 2):
//! one pure function over the pre-submit facts, every refusal collected, each listing all its
//! assets or items, in the order template → range → destination → originals → changed →
//! codecs → captions → layers.

use fin_core::CoreError;
use fin_media::export::preflight::{self, PreflightFacts, PreflightReport};
use fin_media::export::severity::{self, Severity};
use fin_media::export::template;
use serde_json::{Value, json};

/// A 10 s 1080p30 timeline, one AV1 + Opus clip whose original is fine, `av1-web` on Linux
/// with no capability answer (the static tables), and a writable default destination.
fn base() -> Value {
    json!({
        "template": template::fixture("av1-web").unwrap(),
        "purpose": "export",
        "os": "linux",
        "render": {
            "branch": "main",
            "rev": 3,
            "timeline": "tl1",
            "resolution": { "width": 1920, "height": 1080 },
            "range": {
                "from": "0", "to": "10", "rate": "30", "end": "10",
                "frames": 300, "firstSample": 0, "samples": 480000
            },
            "refs": {
                "assets": ["a1"],
                "fonts": [],
                "unmeasured": [],
                "items": [{ "item": "c1", "kind": "clip", "assets": ["a1"] }]
            },
            "originals": [ok("a1")],
            "codecs": [av1_opus("a1")]
        },
        "destination": {
            "file": { "external": false, "path": "workspace/shared/exports/tl1-av1-web.mp4" },
            "freeBytes": 1_000_000_000_000u64,
            "serverDataFreeBytes": 1_000_000_000_000u64
        }
    })
}

fn ok(asset: &str) -> Value {
    json!({ "asset": asset, "kind": "media", "state": "ok",
            "fingerprint": format!("fp2:{asset}"), "fingerprintMatches": true })
}

fn state(asset: &str, s: &str) -> Value {
    json!({ "asset": asset, "kind": "media", "state": s })
}

fn av1_opus(asset: &str) -> Value {
    json!({ "asset": asset, "container": "mp4",
            "video": { "codec": "av1", "profile": 0 }, "audio": { "codec": "opus" } })
}

/// Adds clip `item` reading `asset` to the facts' refs.
fn add_asset(f: &mut Value, item: &str, asset: &str, original: Value, codec: Option<Value>) {
    let r = &mut f["render"];
    r["refs"]["assets"]
        .as_array_mut()
        .unwrap()
        .push(json!(asset));
    r["refs"]["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "item": item, "kind": "clip", "assets": [asset] }));
    r["originals"].as_array_mut().unwrap().push(original);
    if let Some(c) = codec {
        r["codecs"].as_array_mut().unwrap().push(c);
    }
}

fn check(f: &Value) -> PreflightReport {
    let facts: PreflightFacts = serde_json::from_value(f.clone()).expect("facts parse");
    preflight::check(&facts)
}

fn codes(errs: &[CoreError]) -> Vec<&str> {
    errs.iter().map(|e| e.code.as_str()).collect()
}

fn listed(e: &CoreError, key: &str, field: &str) -> Vec<String> {
    e.details[key]
        .as_array()
        .unwrap_or_else(|| panic!("{} has no {key}: {}", e.code, e.details))
        .iter()
        .map(|v| v[field].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn preflight_ok_is_empty() {
    let r = check(&base());
    assert!(r.refusals.is_empty(), "{:#?}", r.refusals);
    assert!(r.warnings.is_empty(), "{:#?}", r.warnings);
    // The report's wire shape: both lists, always present.
    assert_eq!(
        serde_json::to_value(&r).unwrap(),
        json!({ "refusals": [], "warnings": [] })
    );
}

#[test]
fn preflight_collects_all_refusals_in_order() {
    let mut f = base();
    // H.264 on Linux: no allowed encoder (owner decision 9).
    f["template"] = json!(template::fixture("master-16x9-1080p").unwrap());
    add_asset(&mut f, "c2", "a2", state("a2", "missing"), None);
    add_asset(&mut f, "c3", "a3", state("a3", "cloudOnly"), None);
    let mut changed = ok("a4");
    changed["fingerprintMatches"] = json!(false);
    add_asset(&mut f, "c4", "a4", changed, Some(av1_opus("a4")));
    f["render"]["refs"]["unmeasured"] = json!([
        { "item": "cap1", "reason": "fontMissing", "keys": ["k1"] }
    ]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        [
            "EXPORT_TEMPLATE_UNSUPPORTED",
            "ORIGINALS_MISSING",
            "ASSET_CHANGED",
            "CAPTIONS_UNMEASURED"
        ],
        "{:#?}",
        r.refusals
    );
    let t = &r.refusals[0];
    assert_eq!(t.details["template"], "master-16x9-1080p");
    assert_eq!(t.details["missing"][0]["codec"], "h264");
    assert_eq!(t.details["offer"], "av1-web");
    let m = &r.refusals[1];
    assert_eq!(
        m.details["assets"],
        json!([
            { "asset": "a2", "reason": "missing" },
            { "asset": "a3", "reason": "cloudOnly" }
        ])
    );
    assert_eq!(listed(&r.refusals[2], "assets", "asset"), ["a4"]);
    assert_eq!(r.refusals[2].details["asset"], "a4");
    let c = &r.refusals[3];
    assert_eq!(c.details["items"], json!(["cap1"]));
    assert_eq!(c.details["keys"], json!(["k1"]));
    assert!(
        c.fix.as_deref().unwrap().contains("fin fonts fetch"),
        "{c:?}"
    );
}

#[test]
fn preflight_full_order() {
    let mut f = base();
    f["template"] = json!(template::fixture("social-9x16-1080p").unwrap());
    f["render"]["range"]["to"] = json!("11");
    f["destination"]["problem"] = json!("exists");
    add_asset(&mut f, "c2", "a2", state("a2", "link"), None);
    let mut changed = ok("a3");
    changed["fingerprintMatches"] = json!(false);
    add_asset(&mut f, "c3", "a3", changed, Some(av1_opus("a3")));
    add_asset(
        &mut f,
        "c4",
        "a4",
        ok("a4"),
        Some(json!({ "asset": "a4", "container": "mov", "video": { "codec": "proRes" } })),
    );
    f["render"]["refs"]["unmeasured"] =
        json!([{ "item": "cap1", "reason": "noMeasurer", "keys": [] }]);
    f["layers"] =
        json!([{ "code": "LAYER_UNAVAILABLE", "item": "g1", "details": { "reason": "notYet" } }]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        [
            "EXPORT_TEMPLATE_UNSUPPORTED",
            "INVALID_RANGE",
            "EXPORT_DESTINATION",
            "ORIGINALS_MISSING",
            "ASSET_CHANGED",
            "CODEC_UNAVAILABLE",
            "CAPTIONS_UNMEASURED",
            "LAYER_UNAVAILABLE"
        ],
        "{:#?}",
        r.refusals
    );
    assert_eq!(r.refusals[1].details["reason"], "pastEnd");
    assert_eq!(r.refusals[2].details["reason"], "exists");
}

#[test]
fn preflight_refuses_missing_original_with_proxy_present() {
    let mut f = base();
    f["render"]["originals"] = json!([state("a1", "missing")]);
    f["render"]["codecs"] = json!([]);
    // A proxy of a1 is in the cache: it never stands in for the original (owner answer 4).
    f["proxies"] = json!(["a1"]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["ORIGINALS_MISSING"],
        "{:#?}",
        r.refusals
    );
    let e = &r.refusals[0];
    assert_eq!(e.details["assets"][0]["asset"], "a1");
    assert_eq!(e.details["assets"][0]["reason"], "missing");
    assert_eq!(e.details["assets"][0]["proxy"], true);
    assert!(e.message.contains("proxy"), "{}", e.message);
}

#[test]
fn preflight_lists_every_unreadable_original_state() {
    let mut f = base();
    let states = ["missing", "link", "cloudOnly", "escapes", "io", "changed"];
    f["render"]["refs"]["assets"] = json!([]);
    f["render"]["originals"] = json!([]);
    f["render"]["codecs"] = json!([]);
    for (i, s) in states.iter().enumerate() {
        let a = format!("b{i}");
        add_asset(&mut f, &format!("i{i}"), &a, state(&a, s), None);
    }
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["ORIGINALS_MISSING"],
        "{:#?}",
        r.refusals
    );
    let reasons: Vec<String> = listed(&r.refusals[0], "assets", "reason");
    assert_eq!(reasons, states);
}

#[test]
fn a_changed_original_says_how_to_get_it_back() {
    // A file the host refused as `changed` (its content moved since it was added, an empty file
    // reached through a link): the fix names the way back, re-add the asset or restore the file.
    let mut f = base();
    f["render"]["refs"]["assets"] = json!([]);
    f["render"]["originals"] = json!([]);
    f["render"]["codecs"] = json!([]);
    add_asset(&mut f, "i0", "b0", state("b0", "changed"), None);
    let r = check(&f);
    let e = &r.refusals[0];
    assert_eq!(e.code, "ORIGINALS_MISSING");
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(
        fix.contains("re-add the asset") && fix.contains("restore the file"),
        "{fix}"
    );
    // Without a changed one, the fix is the reconnect one.
    let mut g = base();
    g["render"]["originals"][0] = state("a1", "missing");
    let r = check(&g);
    assert!(
        !r.refusals[0]
            .fix
            .as_deref()
            .unwrap_or_default()
            .contains("re-add")
    );
}

#[test]
fn preflight_changed_is_asset_changed() {
    let mut f = base();
    f["render"]["originals"][0]["fingerprintMatches"] = json!(false);
    let mut b = ok("a2");
    b["fingerprintMatches"] = json!(false);
    add_asset(&mut f, "c2", "a2", b, Some(av1_opus("a2")));
    let r = check(&f);
    assert_eq!(codes(&r.refusals), ["ASSET_CHANGED"], "{:#?}", r.refusals);
    let e = &r.refusals[0];
    assert_eq!(e.details["asset"], "a1");
    assert_eq!(listed(e, "assets", "asset"), ["a1", "a2"]);
    assert!(e.fix.is_some());
}

#[test]
fn preflight_undecodable_source() {
    let mut f = base();
    let h264 = json!({ "asset": "a1", "container": "mp4",
                       "video": { "codec": "h264", "profile": 100 }, "audio": { "codec": "opus" } });
    f["render"]["codecs"] = json!([h264]);
    let mut v = h264.clone();
    v["asset"] = json!("a2");
    add_asset(&mut f, "c2", "a2", ok("a2"), Some(v));
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["CODEC_UNAVAILABLE"],
        "{:#?}",
        r.refusals
    );
    let e = &r.refusals[0];
    assert_eq!(e.details["asset"], "a1");
    assert_eq!(e.details["codec"], "h264");
    assert_eq!(e.details["direction"], "decode");
    assert_eq!(listed(e, "assets", "asset"), ["a1", "a2"]);
}

/// No cached answer on macOS: the static table has VideoToolbox decode (6B-1 Tasks 4–5) for
/// the codecs every Mac decodes, so an H.264, HEVC or ProRes source passes; VP9 (hardware-
/// dependent there) still refuses; Linux and Windows (Media Foundation: 6B-1 Tasks 6–7 not
/// landed) refuse H.264.
#[test]
fn preflight_static_macos_decodes_h264() {
    let mut f = base();
    for (codec, profile) in [
        ("h264", json!(100)),
        ("hevc", json!(1)),
        ("proRes", json!(null)),
    ] {
        f["os"] = json!("macos");
        f["render"]["codecs"][0]["video"] = json!({ "codec": codec, "profile": profile });
        let r = check(&f);
        assert!(r.refusals.is_empty(), "{codec}: {:#?}", r.refusals);
    }
    f["render"]["codecs"][0]["video"] = json!({ "codec": "vp9", "profile": 0 });
    assert_eq!(codes(&check(&f).refusals), ["CODEC_UNAVAILABLE"]);
    f["render"]["codecs"][0]["video"] = json!({ "codec": "h264", "profile": 100 });
    for os in ["linux", "windows"] {
        f["os"] = json!(os);
        let r = check(&f);
        assert_eq!(codes(&r.refusals), ["CODEC_UNAVAILABLE"], "{os}");
        assert_eq!(r.refusals[0].details["direction"], "decode", "{os}");
    }
}

#[test]
fn preflight_probe_error_is_codec_unavailable() {
    let mut f = base();
    f["render"]["originals"][0]["probeError"] = json!("MEDIA_CORRUPT");
    f["render"]["codecs"] = json!([]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["CODEC_UNAVAILABLE"],
        "{:#?}",
        r.refusals
    );
    let a = &r.refusals[0].details["assets"][0];
    assert_eq!(a["asset"], "a1");
    assert_eq!(a["reason"], "probe");
    assert_eq!(a["probeError"], "MEDIA_CORRUPT");
}

#[test]
fn preflight_audio_decode_follows_the_build() {
    let mut f = base();
    // Vorbis is decoded by symphonia on every target; AC-3 by nothing.
    f["render"]["codecs"][0]["audio"]["codec"] = json!("vorbis");
    assert!(check(&f).refusals.is_empty());
    f["render"]["codecs"][0]["audio"]["codec"] = json!("ac3");
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["CODEC_UNAVAILABLE"],
        "{:#?}",
        r.refusals
    );
    assert_eq!(r.refusals[0].details["codec"], "ac3");
}

#[test]
fn preflight_v2_answer_decodes_h264() {
    let mut f = base();
    f["os"] = json!("macos");
    f["render"]["codecs"][0]["video"] = json!({ "codec": "h264", "profile": 100 });
    f["caps"] = json!({
        "codecs": [{ "codec": "h264", "decode": "hw", "encode": "none",
                     "backends": [{ "name": "videotoolbox", "class": "os", "direction": "decode", "hw": true }] },
                   { "codec": "av1", "profile": "main", "bitDepth": 8, "decode": "sw", "encode": "sw",
                     "backends": [{ "name": "dav1d", "class": "software", "direction": "decode", "hw": false },
                                  { "name": "svt-av1", "class": "software", "direction": "encode", "hw": false }] }],
        "audio": [],
        "encoders": [{ "backend": "svt-av1", "class": "software", "codec": "av1", "hw": false, "intraOnly": false }],
        "gpu": null,
        "worker": { "version": "0", "renderVersion": 2, "sandbox": "none" }
    });
    let r = check(&f);
    assert!(r.refusals.is_empty(), "{:#?}", r.refusals);
}

/// #1018 review N2: a source whose codec's decode the answer says `unknown` (the probe ran out
/// of time on a busy machine) is refused as any undecodable one, but the fix says the check
/// runs again rather than pointing at a plugin.
#[test]
fn preflight_unknown_decode_says_to_try_again() {
    let mut f = base();
    f["os"] = json!("windows");
    f["render"]["codecs"][0]["video"] = json!({ "codec": "h264", "profile": 100 });
    f["caps"] = json!({
        "codecs": [{ "codec": "h264", "decode": "unknown", "encode": "unknown", "backends": [] },
                   { "codec": "av1", "profile": "main", "bitDepth": 8, "decode": "sw", "encode": "sw",
                     "backends": [{ "name": "dav1d", "class": "software", "direction": "decode", "hw": false },
                                  { "name": "svt-av1", "class": "software", "direction": "encode", "hw": false }] }],
        "audio": [],
        "encoders": [{ "backend": "svt-av1", "class": "software", "codec": "av1", "hw": false, "intraOnly": false }],
        "provisional": true,
        "gpu": null,
        "worker": { "version": "0", "renderVersion": 2, "sandbox": "none" }
    });
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["CODEC_UNAVAILABLE"],
        "{:#?}",
        r.refusals
    );
    let fix = r.refusals[0].fix.as_deref().unwrap_or_default();
    assert!(fix.contains("runs again"), "{fix}");
    // A `none` row keeps the plugin's fix.
    f["caps"]["codecs"][0]["decode"] = json!("none");
    let r = check(&f);
    let fix = r.refusals[0].fix.as_deref().unwrap_or_default();
    assert!(fix.contains("codec plugin"), "{fix}");
}

/// 6B-1 Task 8 removed the v1 answer: a v1-shaped `caps` (`codecs.video`, `encode` as
/// `hardware`/`software`) is not facts any more.
#[test]
fn preflight_v1_answer_is_not_facts() {
    let mut f = base();
    f["caps"] = json!({
        "codecs": { "video": [{ "codec": "h264", "decode": "hardware", "encode": "hardware",
                                "backends": ["videotoolbox"] }] },
        "gpu": null,
        "worker": { "version": "0", "renderVersion": 2, "sandbox": "none" }
    });
    assert!(serde_json::from_value::<PreflightFacts>(f).is_err());
}

#[test]
fn preflight_aspect_warning() {
    let mut f = base();
    // AV1 at a fixed 9:16 frame, which every OS produces.
    let mut t = serde_json::to_value(template::fixture("av1-web").unwrap()).unwrap();
    t["name"] = json!("av1-vertical");
    t["video"]["size"] = json!({ "fixed": { "width": 1080, "height": 1920 } });
    f["template"] = t;
    let r = check(&f);
    assert!(r.refusals.is_empty(), "{:#?}", r.refusals);
    assert_eq!(codes(&r.warnings), ["EXPORT_ASPECT_FIT"]);
    let w = &r.warnings[0];
    assert_eq!(w.details["timeline"], json!([1920, 1080]));
    assert_eq!(w.details["frame"], json!([1080, 1920]));
    assert_eq!(w.details["template"], "av1-vertical");
    assert_eq!(
        w.details["viewport"],
        json!({ "x": 0, "y": 656, "width": 1080, "height": 608 })
    );
    // The same aspect: no warning.
    f["render"]["resolution"] = json!({ "width": 1080, "height": 1920 });
    assert!(check(&f).warnings.is_empty());
}

#[test]
fn preflight_size_refusal_is_a_template_refusal() {
    let mut f = base();
    f["render"]["resolution"] = json!({ "width": 32, "height": 32 });
    let r = check(&f);
    assert_eq!(codes(&r.refusals), ["EXPORT_TEMPLATE_UNSUPPORTED"]);
    assert_eq!(r.refusals[0].details["reason"], "size");
    assert_eq!(r.refusals[0].details["template"], "av1-web");
}

/// A macOS v2 capability answer: AV1 in software, H.264 through VideoToolbox, AAC through
/// AudioToolbox.
fn macos_caps() -> Value {
    json!({
        "codecs": [{ "codec": "av1", "profile": "main", "bitDepth": 8, "decode": "sw", "encode": "sw",
                     "backends": [{ "name": "dav1d", "class": "software", "direction": "decode", "hw": false },
                                  { "name": "svt-av1", "class": "software", "direction": "encode", "hw": false }] },
                   { "codec": "h264", "profile": "high", "bitDepth": 8, "decode": "hw", "encode": "hw",
                     "backends": [{ "name": "videotoolbox", "class": "os", "direction": "decode", "hw": true },
                                  { "name": "videotoolbox", "class": "os", "direction": "encode", "hw": true }] }],
        "audio": [{ "codec": "aac", "decode": "sw", "encode": "hw",
                    "backends": [{ "name": "audiotoolbox", "class": "os", "direction": "encode", "hw": true }] },
                  { "codec": "opus", "decode": "sw", "encode": "sw",
                    "backends": [{ "name": "libopus", "class": "software", "direction": "decode", "hw": false }] }],
        // Qualified on this machine (OD4, 6E Task 31), so the level alone refuses.
        "encoders": [{ "backend": "videotoolbox", "class": "os", "codec": "h264", "hw": true, "intraOnly": true,
                       "exportQuality": { "pass": true, "psnr": 45.0, "ssim": 0.99, "at": "2026-11-18T16:00:00Z" } }],
        "gpu": null,
        "worker": { "version": "0", "renderVersion": 2, "sandbox": "none", "qualityCheck": 1 }
    })
}

/// H.264 through an OS encoder (a macOS v2 answer) at a size no level admits: Task 3's level
/// refusal, with the template and the highest level in its details.
#[test]
fn preflight_level_refusal_names_template_and_level() {
    let mut f = base();
    let mut t = serde_json::to_value(template::fixture("master-16x9-1080p").unwrap()).unwrap();
    t["name"] = json!("h264-huge");
    t["video"]["size"] = json!({ "fixed": { "width": 8192, "height": 8192 } });
    f["template"] = t;
    f["os"] = json!("macos");
    f["render"]["resolution"] = json!({ "width": 8192, "height": 8192 });
    f["render"]["range"]["rate"] = json!("60");
    f["render"]["range"]["frames"] = json!(600);
    f["caps"] = macos_caps();
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["EXPORT_TEMPLATE_UNSUPPORTED"],
        "{:#?}",
        r.refusals
    );
    let e = &r.refusals[0];
    assert_eq!(e.details["reason"], "level");
    assert_eq!(e.details["template"], "h264-huge");
    assert_eq!(e.details["missing"][0]["codec"], "h264");
    assert_eq!(e.details["missing"][0]["profile"], "high");
    assert_eq!(e.details["missing"][0]["level"], 62);
}

/// VideoToolbox names H.264 High 3.0 to 5.2 only (6E Task 20): an 8K export needs 6.0, which
/// Table A-1 has but no macOS encoder signals, so the preflight refuses it as a level
/// refusal naming the template, the encoder and its highest level, instead of letting the
/// worker fail at open.
#[test]
fn preflight_refuses_a_level_past_videotoolbox() {
    let mut f = base();
    let mut t = serde_json::to_value(template::fixture("master-16x9-1080p").unwrap()).unwrap();
    t["name"] = json!("h264-8k");
    t["video"]["size"] = json!({ "fixed": { "width": 7680, "height": 4320 } });
    f["template"] = t;
    f["os"] = json!("macos");
    f["caps"] = macos_caps();
    f["render"]["resolution"] = json!({ "width": 7680, "height": 4320 });
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["EXPORT_TEMPLATE_UNSUPPORTED"],
        "{:#?}",
        r.refusals
    );
    let e = &r.refusals[0];
    assert_eq!(e.details["reason"], "level");
    assert_eq!(e.details["template"], "h264-8k");
    assert_eq!(e.details["needs"], 60);
    assert_eq!(e.details["backends"], json!(["videotoolbox"]));
    let row = &e.details["missing"][0];
    assert_eq!(row["codec"], "h264");
    assert_eq!(row["profile"], "high");
    assert_eq!(row["level"], 52);
    assert!(e.message.starts_with("h264-8k: "), "{}", e.message);
    // 4K (level 5.1) is within VideoToolbox's levels.
    f["template"]["video"]["size"] = json!({ "fixed": { "width": 3840, "height": 2160 } });
    f["render"]["resolution"] = json!({ "width": 3840, "height": 2160 });
    let r = check(&f);
    assert!(r.refusals.is_empty(), "{:#?}", r.refusals);
}

/// Two template problems are one refusal listing both.
#[test]
fn preflight_template_problems_merge() {
    let mut f = base();
    f["template"] = json!(template::fixture("master-16x9-1080p").unwrap());
    // On Linux: no H.264 encoder; and the size refusal can't arise for a fixed size, so use
    // a timeline-sized H.264 template on a tiny timeline.
    let mut t = f["template"].clone();
    t["video"]["size"] = json!("timeline");
    f["template"] = t;
    f["render"]["resolution"] = json!({ "width": 32, "height": 32 });
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["EXPORT_TEMPLATE_UNSUPPORTED"],
        "{:#?}",
        r.refusals
    );
    let reasons: Vec<String> = listed(&r.refusals[0], "missing", "reason");
    assert_eq!(reasons, ["noEncoder", "size"]);
}

/// OD4 (6E Task 31): a GPU encoder this machine has not qualified is never offered.
#[test]
fn preflight_policy_never_offers_an_unqualified_gpu_encoder() {
    let mut f = base();
    f["template"] = json!(template::fixture("master-16x9-1080p").unwrap());
    f["os"] = json!("windows");
    f["caps"] = json!({
        "codecs": [{ "codec": "av1", "profile": "main", "bitDepth": 8, "decode": "sw", "encode": "sw",
                     "backends": [{ "name": "dav1d", "class": "software", "direction": "decode", "hw": false },
                                  { "name": "svt-av1", "class": "software", "direction": "encode", "hw": false }] },
                   { "codec": "h264", "profile": "high", "bitDepth": 8, "decode": "hw", "encode": "hw",
                     "backends": [{ "name": "mf-hw", "class": "gpu", "direction": "encode", "hw": true }] }],
        "audio": [],
        "encoders": [{ "backend": "mf-hw", "class": "gpu", "codec": "h264", "hw": true, "intraOnly": true }],
        "gpu": null,
        "worker": { "version": "0", "renderVersion": 2, "sandbox": "none" }
    });
    for purpose in ["export", "qaRender"] {
        f["purpose"] = json!(purpose);
        let r = check(&f);
        assert_eq!(
            codes(&r.refusals)[0],
            "EXPORT_TEMPLATE_UNSUPPORTED",
            "{purpose}"
        );
        assert_eq!(
            r.refusals[0].details["missing"][0]["reason"], "notQualified",
            "{purpose}"
        );
    }
}

#[test]
fn preflight_destination_problems() {
    for (problem, reason) in [
        ("exists", "exists"),
        ("protected", "protected"),
        ("notWritable", "notWritable"),
        ("name", "name"),
    ] {
        let mut f = base();
        f["destination"]["problem"] = json!(problem);
        let r = check(&f);
        assert_eq!(codes(&r.refusals), ["EXPORT_DESTINATION"], "{problem}");
        assert_eq!(r.refusals[0].details["reason"], reason);
        assert!(r.refusals[0].fix.is_some(), "{problem}");
    }
}

#[test]
fn preflight_free_space() {
    let mut f = base();
    // av1-web at 1080p30: 0.1 bit/pixel → 6.22 Mb/s video + 160 kb/s audio over 10 s, × 1.5,
    // + 64 MiB.
    let cap = preflight::size_cap(6_220_800 + 160_000, 300, "30".parse().unwrap());
    assert_eq!(cap, (6_380_800u64 * 10 * 3).div_ceil(16) + (64 << 20));
    f["destination"]["freeBytes"] = json!(cap - 1);
    let r = check(&f);
    assert_eq!(codes(&r.refusals), ["EXPORT_DESTINATION"]);
    let e = &r.refusals[0];
    assert_eq!(e.details["reason"], "space");
    assert_eq!(e.details["space"][0]["volume"], "destination");
    assert_eq!(e.details["space"][0]["needed"], cap);
    // The server-data volume needs twice the cap (the job's `out/` and the copy).
    f["destination"]["freeBytes"] = json!(cap);
    f["destination"]["serverDataFreeBytes"] = json!(2 * cap - 1);
    let r = check(&f);
    assert_eq!(r.refusals[0].details["space"][0]["volume"], "serverData");
    f["destination"]["serverDataFreeBytes"] = json!(2 * cap);
    assert!(check(&f).refusals.is_empty());
    // A named problem and too little space: one refusal listing both.
    f["destination"]["problem"] = json!("exists");
    f["destination"]["freeBytes"] = json!(0);
    let r = check(&f);
    assert_eq!(codes(&r.refusals), ["EXPORT_DESTINATION"]);
    assert_eq!(r.refusals[0].details["reason"], "exists");
    assert_eq!(r.refusals[0].details["reasons"], json!(["exists", "space"]));
}

/// Each refusal and warning passes its code's catalogue row (strict mode, #323 Task 4c review
/// S1), and so does a refusal as the export's first, which carries the whole report
/// (`media/render.ts`) and `fin render --check`'s lines.
fn assert_rows(list: &[CoreError]) {
    for e in list {
        let Some(row) = fin_errors::find(&e.code) else {
            continue;
        };
        (row.check)(&e.details).unwrap_or_else(|why| panic!("{} {}: {why}", e.code, e.details));
        if severity::of(&e.code) == Severity::Refuse {
            let mut first = e.details.clone();
            first["refusals"] = json!([]);
            first["warnings"] = json!([]);
            first["lines"] = json!(["a line"]);
            (row.check)(&first).unwrap_or_else(|why| panic!("{} as the first: {why}", e.code));
        }
    }
}

#[test]
fn preflight_layers_group_by_code_and_severity() {
    let mut f = base();
    f["layers"] = json!([
        { "code": "TEMPLATE_INVALID", "asset": "t1", "details": { "reason": "parse" } },
        { "code": "LAYER_UNAVAILABLE", "item": "g1", "details": { "reason": "notYet", "kind": "graphic" } },
        { "code": "SOURCE_OUT_OF_RANGE", "item": "c1", "details": { "time": "12", "at": "0" } },
        { "code": "MATTE_MISSING", "item": "c1", "details": { "matte": "m1", "reason": "missing" } },
        { "code": "LAYER_UNAVAILABLE", "item": "g2", "details": { "reason": "notYet", "kind": "image" } },
        { "code": "LUT_INVALID", "asset": "lut1", "details": { "line": 3, "reason": "size" } },
        { "code": "SOMETHING_NEW", "item": "x1" },
        { "code": "COLOUR_PROFILE_UNSUPPORTED", "item": "i1", "details": { "reason": "icc", "format": "png" } }
    ]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        [
            "LAYER_UNAVAILABLE",
            "MATTE_MISSING",
            "LUT_INVALID",
            "TEMPLATE_INVALID",
            "SOMETHING_NEW"
        ],
        "{:#?}",
        r.refusals
    );
    assert_rows(&r.refusals);
    assert_rows(&r.warnings);
    // Spec 6 §17's `LAYER_UNAVAILABLE {items: [{item, code}]}`: the entries' details beside them.
    let l = &r.refusals[0];
    assert_eq!(
        l.details,
        json!({ "items": [
            { "code": "LAYER_UNAVAILABLE", "item": "g1", "reason": "notYet", "kind": "graphic" },
            { "code": "LAYER_UNAVAILABLE", "item": "g2", "reason": "notYet", "kind": "image" }
        ] })
    );
    // Any other code keeps its own fields (the first entry's) and lists every entry as a skip
    // row, its details nested, as the worker lists a frame's skips.
    let m = &r.refusals[1];
    assert_eq!(
        m.details,
        json!({ "item": "c1", "matte": "m1", "reason": "missing", "items": [
            { "code": "MATTE_MISSING", "item": "c1", "details": { "matte": "m1", "reason": "missing" } }
        ] })
    );
    let lut = &r.refusals[2];
    assert_eq!(
        lut.details,
        json!({ "asset": "lut1", "line": 3, "reason": "size", "items": [
            { "code": "LUT_INVALID", "asset": "lut1", "details": { "line": 3, "reason": "size" } }
        ] })
    );
    assert_eq!(listed(&r.refusals[3], "items", "asset"), ["t1"]);
    assert_eq!(
        r.refusals[4].details,
        json!({ "item": "x1", "items": [{ "code": "SOMETHING_NEW", "item": "x1" }] })
    );
    assert_eq!(
        codes(&r.warnings),
        ["SOURCE_OUT_OF_RANGE", "COLOUR_PROFILE_UNSUPPORTED"]
    );
}

#[test]
fn preflight_unmeasured_captions_list_items_and_keys() {
    let mut f = base();
    f["render"]["refs"]["unmeasured"] = json!([
        { "item": "cap1", "reason": "fontMissing", "keys": ["k2", "k1"] },
        { "item": "cap2", "reason": "fontUnpinned", "keys": ["k1"] }
    ]);
    let r = check(&f);
    assert_eq!(codes(&r.refusals), ["CAPTIONS_UNMEASURED"]);
    let e = &r.refusals[0];
    assert_eq!(e.details["items"], json!(["cap1", "cap2"]));
    assert_eq!(e.details["keys"], json!(["k1", "k2"]));
    assert_eq!(
        e.details["captions"],
        json!([
            { "item": "cap1", "reason": "fontMissing", "keys": ["k2", "k1"] },
            { "item": "cap2", "reason": "fontUnpinned", "keys": ["k1"] }
        ])
    );
}

#[test]
fn preflight_is_deterministic() {
    let f = base();
    let mut g = f.clone();
    g["template"] = json!(template::fixture("social-9x16-1080p").unwrap());
    g["render"]["originals"] = json!([state("a1", "missing")]);
    assert_eq!(check(&f), check(&f));
    assert_eq!(check(&g), check(&g));
}

#[test]
fn preflight_facts_refuse_unknown_fields() {
    let mut f = base();
    f["proxy"] = json!(true);
    assert!(serde_json::from_value::<PreflightFacts>(f).is_err());
}

/// The facts and the report are generated TS types (`scripts/check-generated-types.mjs` holds
/// the generated file to the schema; this pins that both are in it).
#[test]
fn preflight_types_generated() {
    let ts = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/core-types/src/generated/index.ts"
    ));
    for t in [
        "PreflightFacts",
        "PreflightReport",
        "DestinationFact",
        "LayerFact",
    ] {
        assert!(
            ts.contains(&format!("export interface {t} "))
                || ts.contains(&format!("export type {t} ")),
            "{t} is not in the generated types"
        );
    }
}

/// An asset the range reaches with no original row is `notInManifest`, never a silent pass.
#[test]
fn preflight_ref_without_original_row_refuses() {
    let mut f = base();
    f["render"]["refs"]["assets"] = json!(["a1", "a2"]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["ORIGINALS_MISSING"],
        "{:#?}",
        r.refusals
    );
    assert_eq!(
        r.refusals[0].details["assets"],
        json!([{ "asset": "a2", "reason": "notInManifest" }])
    );
}

/// A layer verdict whose code an earlier check raised joins that refusal: each code once.
#[test]
fn preflight_layer_code_merges_with_earlier_refusal() {
    let mut f = base();
    add_asset(&mut f, "c2", "a2", state("a2", "missing"), None);
    f["layers"] = json!([{ "code": "ORIGINALS_MISSING", "item": "m1", "asset": "matte1" }]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["ORIGINALS_MISSING"],
        "{:#?}",
        r.refusals
    );
    // The check's originals stay `assets`; the layer verdicts join as `items` (skip rows).
    assert_eq!(listed(&r.refusals[0], "assets", "asset"), ["a2"]);
    assert_eq!(listed(&r.refusals[0], "items", "asset"), ["matte1"]);
    assert_rows(&r.refusals);
}

/// Arch D47 (#314): a pack transition's sides (`LAYER_UNAVAILABLE {reason: notYet, transition}`,
/// what the compositor reports until 8H draws it) refuse like any unavailable layer, each row
/// keeping the transition, and the fix names the built-in that replaces it.
#[test]
fn preflight_refuses_a_pack_transition() {
    let mut f = base();
    let issue =
        json!({ "reason": "notYet", "transition": "tr1", "transitionKind": "@acme/fx:wipe" });
    f["layers"] = json!([
        { "code": "LAYER_UNAVAILABLE", "item": "c1", "details": issue },
        { "code": "LAYER_UNAVAILABLE", "item": "c2", "details": issue }
    ]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["LAYER_UNAVAILABLE"],
        "{:#?}",
        r.refusals
    );
    let e = &r.refusals[0];
    assert_eq!(
        e.details["items"],
        json!([
            { "code": "LAYER_UNAVAILABLE", "item": "c1", "reason": "notYet", "transition": "tr1",
              "transitionKind": "@acme/fx:wipe" },
            { "code": "LAYER_UNAVAILABLE", "item": "c2", "reason": "notYet", "transition": "tr1",
              "transitionKind": "@acme/fx:wipe" }
        ])
    );
    let fix = e.fix.as_deref().unwrap();
    assert!(
        fix.contains("transition") && fix.contains("dissolve"),
        "{fix}"
    );
    // Without a transition row the fix is the layers' own.
    f["layers"] =
        json!([{ "code": "LAYER_UNAVAILABLE", "item": "g1", "details": { "reason": "notYet" } }]);
    let fix = check(&f).refusals[0].fix.clone().unwrap();
    assert!(!fix.contains("dissolve"), "{fix}");
}

/// Arch D47 (#314): the mask list's verdicts. A list entry's missing matte names the entry
/// (`mask`) in its row and message; a layer a matte track holds that an export cannot draw is
/// reported on its reader with the mask, the track and the source (`via` for a nested track,
/// as the compositor's note); a list over 16 masks and a frame over 4 composites are
/// `MEDIA_LIMIT`, after the other layer codes. Each refusal fits its catalogue row.
#[test]
fn preflight_mask_list_verdicts() {
    let mut f = base();
    f["layers"] = json!([
        { "code": "MEDIA_LIMIT", "item": "c2", "details": { "limit": "masks", "count": 17, "max": 16 } },
        { "code": "MATTE_MISSING", "item": "c1", "details": { "matte": "m1", "mask": "mk1", "reason": "missing" } },
        { "code": "LAYER_UNAVAILABLE", "item": "c1", "details": {
            "reason": "notYet", "mask": "mk2", "track": "V8", "source": "g8",
            "via": [{ "track": "V9", "source": "s9", "mask": "mkS" }] } },
        { "code": "MEDIA_LIMIT", "details": { "limit": "matteTracks", "count": 5, "max": 4 } }
    ]);
    let r = check(&f);
    assert_eq!(
        codes(&r.refusals),
        ["LAYER_UNAVAILABLE", "MATTE_MISSING", "MEDIA_LIMIT"],
        "{:#?}",
        r.refusals
    );
    assert_rows(&r.refusals);
    assert_eq!(
        r.refusals[0].details["items"],
        json!([{ "code": "LAYER_UNAVAILABLE", "item": "c1", "reason": "notYet", "mask": "mk2",
                 "track": "V8", "source": "g8",
                 "via": [{ "track": "V9", "source": "s9", "mask": "mkS" }] }])
    );
    let m = &r.refusals[1];
    assert_eq!(
        (&m.details["item"], &m.details["mask"], &m.details["matte"]),
        (&json!("c1"), &json!("mk1"), &json!("m1"))
    );
    assert!(m.message.contains("mk1"), "{}", m.message);
    let l = &r.refusals[2];
    assert_eq!(
        (&l.details["limit"], &l.details["item"], &l.details["max"]),
        (&json!("masks"), &json!("c2"), &json!(16))
    );
    assert_eq!(listed(l, "items", "code"), ["MEDIA_LIMIT", "MEDIA_LIMIT"]);
    assert_eq!(
        l.details["items"][1]["details"],
        json!({ "limit": "matteTracks", "count": 5, "max": 4 })
    );
    assert!(
        l.message.contains("c2") && l.message.contains("composites"),
        "{}",
        l.message
    );
    let fix = l.fix.as_deref().unwrap();
    assert!(
        fix.contains("remove masks") && fix.contains("fewer matte tracks"),
        "{fix}"
    );
    // A legacy mask's missing matte names no entry.
    f["layers"] = json!([{ "code": "MATTE_MISSING", "item": "c1", "details": { "matte": "m1", "reason": "missing" } }]);
    let r = check(&f);
    assert!(
        !r.refusals[0].message.contains("mask "),
        "{}",
        r.refusals[0].message
    );
    // The frame's limit alone names no layer.
    f["layers"] = json!([{ "code": "MEDIA_LIMIT", "details": { "limit": "matteTracks", "count": 5, "max": 4 } }]);
    let r = check(&f);
    assert_rows(&r.refusals);
    assert!(
        !r.refusals[0].message.contains('?'),
        "{}",
        r.refusals[0].message
    );
    assert_eq!(
        r.refusals[0].fix.as_deref(),
        Some("use fewer matte tracks at once (at most 4 a frame)")
    );
}
