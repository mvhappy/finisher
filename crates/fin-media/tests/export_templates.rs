//! Format templates as data and the export severity table (6E plan Task 2; Decisions 2–4, 11;
//! spec §9.2).

use fin_core::captions::frozen_v1;
use fin_core::captions::presets::{Catalogue, with_catalogue};
use fin_media::export::severity::{self, Severity};
use fin_media::export::template::{
    self, AudioSpec, Container, FormatTemplate, GopRule, LoudnessTarget, Profile, RcRule, SizeRule,
    VideoSpec,
};
use fin_media::{AudioCodec, VideoCodec};
use serde_json::{Value, json};

/// A valid template as JSON, to bend one field at a time.
fn base() -> Value {
    json!({
        "name": "my-template",
        "version": 1,
        "title": "Mine",
        "container": "mp4",
        "video": {
            "codec": "h264",
            "profile": "high",
            "size": { "fixed": { "width": 1080, "height": 1920 } },
            "rc": { "vbr": { "bps": 12_000_000 } },
            "gop": { "secondsMilli": 2000, "closed": true }
        },
        "audio": { "codec": "aac", "bitrate": 192_000, "channels": 2, "rate": 48_000 },
        "loudness": { "integrated": -14.0, "truePeak": -1.0 }
    })
}

fn parse(v: &Value) -> Result<FormatTemplate, fin_core::CoreError> {
    template::parse(&v.to_string())
}

/// `v` with the value at JSON pointer `at` replaced (or removed, for `None`).
fn with(at: &str, value: Option<Value>) -> Value {
    let mut v = base();
    let (parent, key) = at.rsplit_once('/').unwrap();
    let obj = v.pointer_mut(parent).unwrap().as_object_mut().unwrap();
    match value {
        Some(x) => obj.insert(key.to_string(), x),
        None => obj.remove(key),
    };
    v
}

/// The release's own tables, spelled out: the frozen v1 presets, zones and base style.
fn baseline() -> Catalogue {
    Catalogue {
        presets: frozen_v1::presets().to_vec(),
        zones: frozen_v1::zones().to_vec(),
        default: frozen_v1::default_style(),
    }
}

fn first(name: &str) -> &'static FormatTemplate {
    template::fixture(name).unwrap_or_else(|| panic!("{name} is a fixture"))
}

fn fixed(w: u32, h: u32) -> SizeRule {
    SizeRule::Fixed {
        width: w,
        height: h,
    }
}

fn gop(ms: u32) -> GopRule {
    GopRule {
        seconds_milli: ms,
        closed: true,
    }
}

fn loud(integrated: Option<f64>, true_peak: Option<f64>) -> Option<LoudnessTarget> {
    Some(LoudnessTarget {
        integrated,
        true_peak,
    })
}

/// Decision 3's table, field by field; every first-party file parses through `parse` itself.
#[test]
fn pack_templates_parse_and_validate() {
    let names: Vec<&str> = template::pack_fixtures()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "social-9x16-1080p",
            "master-16x9-1080p",
            "master-16x9-2160p",
            "av1-web"
        ]
    );
    for t in template::pack_fixtures() {
        assert_eq!(t.version, 1, "{}", t.name);
        assert_eq!(t.container, Container::Mp4, "{}", t.name);
        assert!(!t.title.is_empty(), "{}", t.name);
        assert!(t.video.gop.closed, "{}", t.name);
        assert_eq!((t.audio.channels, t.audio.rate), (2, 48_000), "{}", t.name);
        // Round trip: what is served (and copied into a job's params) parses again to itself,
        // under the release's own tables spelled out (so retuning the live catalogue does not
        // fail it; a first-party job's own check reads the frozen zones).
        let json = serde_json::to_string(t).unwrap();
        let again = with_catalogue(baseline(), || template::parse(&json)).unwrap();
        assert_eq!(&again, t);
    }
    let video = |t: &FormatTemplate| t.video.clone();
    let h264 = |size, bps, ms| VideoSpec {
        codec: VideoCodec::H264,
        profile: Profile::High,
        size,
        rc: RcRule::Vbr { bps },
        gop: gop(ms),
        preset: None,
        encoder: template::EncoderChoice::Auto,
    };
    let aac = |bitrate| AudioSpec {
        codec: AudioCodec::Aac,
        bitrate,
        channels: 2,
        rate: 48_000,
    };

    let social = first("social-9x16-1080p");
    assert_eq!(video(social), h264(fixed(1080, 1920), 12_000_000, 2000));
    assert_eq!(social.audio, aac(192_000));
    assert_eq!(social.loudness, loud(Some(-14.0), Some(-1.0)));

    // The masters: no gain, a true-peak ceiling only (owner question 11 (a)).
    let m1080 = first("master-16x9-1080p");
    assert_eq!(video(m1080), h264(fixed(1920, 1080), 20_000_000, 1000));
    assert_eq!(m1080.audio, aac(320_000));
    assert_eq!(m1080.loudness, loud(None, Some(-1.0)));
    let m2160 = first("master-16x9-2160p");
    assert_eq!(video(m2160), h264(fixed(3840, 2160), 45_000_000, 1000));
    assert_eq!(m2160.audio, aac(320_000));
    assert_eq!(m2160.loudness, loud(None, Some(-1.0)));

    // AV1 + Opus, the timeline's size, 0.1 bit a pixel a frame within 2–16 Mb/s, preset 8.
    let web = first("av1-web");
    assert_eq!(
        video(web),
        VideoSpec {
            codec: VideoCodec::Av1,
            profile: Profile::Main,
            size: SizeRule::Timeline,
            rc: RcRule::VbrPerPixel {
                bpp_milli: 100,
                min_bps: 2_000_000,
                max_bps: 16_000_000
            },
            gop: gop(2000),
            preset: Some(8),
            encoder: template::EncoderChoice::Auto,
        }
    );
    assert_eq!(
        web.audio,
        AudioSpec {
            codec: AudioCodec::Opus,
            bitrate: 160_000,
            channels: 2,
            rate: 48_000
        }
    );
    assert_eq!(web.loudness, loud(Some(-14.0), Some(-1.0)));
    assert!(template::fixture("nope").is_none());
}

/// A codec other than H.264, AV1 and HEVC is refused by the parser, as unsupported.
#[test]
fn other_codecs_refused_at_parse() {
    for codec in ["proRes", "vp9", "vp8", "other"] {
        let e = parse(&with("/video/codec", Some(json!(codec)))).unwrap_err();
        assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{codec}: {e:?}");
        assert_eq!(e.details["reason"], "codec", "{codec}");
        assert_eq!(e.details["path"], "/video/codec", "{codec}");
        assert_eq!(e.details["template"], "my-template", "{codec}");
        assert_eq!(e.details["missing"][0]["codec"], codec, "{codec}");
        assert_eq!(e.details["missing"][0]["direction"], "encode", "{codec}");
    }
    // Audio likewise: AAC-LC and Opus only.
    for codec in ["mp3", "flac", "pcm"] {
        let e = parse(&with("/audio/codec", Some(json!(codec)))).unwrap_err();
        assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{codec}: {e:?}");
        assert_eq!(e.details["path"], "/audio/codec", "{codec}");
        assert_eq!(e.details["missing"][0]["codec"], codec, "{codec}");
    }
}

/// HEVC parses (the codec plugin may produce it; the encoder choice refuses it otherwise), but
/// no first-party template names it (owner decision 9).
#[test]
fn hevc_template_parses_but_none_first_party() {
    for profile in ["main", "main10"] {
        let mut v = with("/video/codec", Some(json!("hevc")));
        v["video"]["profile"] = json!(profile);
        let t = parse(&v).unwrap();
        assert_eq!(t.video.codec, VideoCodec::Hevc);
    }
    let mut v = with("/video/codec", Some(json!("hevc")));
    v["video"]["profile"] = json!("high");
    let e = parse(&v).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("FORMAT_TEMPLATE_INVALID", &json!("profile"))
    );
    assert!(
        template::pack_fixtures()
            .iter()
            .all(|t| t.video.codec != VideoCodec::Hevc)
    );
}

/// AAC-LC up to 320 kb/s (vo-aacenc's stereo maximum, 160 kb/s a channel).
#[test]
fn aac_bitrate_bound_320() {
    assert!(parse(&with("/audio/bitrate", Some(json!(320_000)))).is_ok());
    assert!(parse(&with("/audio/bitrate", Some(json!(32_000)))).is_ok());
    for bad in [320_001, 31_999] {
        let e = parse(&with("/audio/bitrate", Some(json!(bad)))).unwrap_err();
        assert_eq!(e.details["reason"], "audioBitrate", "{bad}");
        assert_eq!(e.details["path"], "/audio/bitrate", "{bad}");
    }
}

/// The loudness target and the true-peak ceiling are separate fields; either may be absent and
/// `loudness` may be null, but not missing (spec §9.2).
#[test]
fn peak_only_loudness_parses() {
    let t = parse(&with("/loudness", Some(json!({ "truePeak": -1.0 })))).unwrap();
    assert_eq!(t.loudness, loud(None, Some(-1.0)));
    let t = parse(&with("/loudness", Some(json!({ "integrated": -23.0 })))).unwrap();
    assert_eq!(t.loudness, loud(Some(-23.0), None));
    assert_eq!(
        parse(&with("/loudness", Some(Value::Null)))
            .unwrap()
            .loudness,
        None
    );
    // Absent is refused: `null` says "no loudness processing" on purpose.
    let e = parse(&with("/loudness", None)).unwrap_err();
    assert_eq!(
        (e.details["path"].as_str(), e.details["reason"].as_str()),
        (Some("/loudness"), Some("loudness"))
    );
    // An empty object says nothing: null is the way to ask for no loudness processing.
    let e = parse(&with("/loudness", Some(json!({})))).unwrap_err();
    assert_eq!(e.details["reason"], "loudness");
}

/// `deny_unknown_fields` at every level, and a backend name is an unknown field (a template
/// names capabilities, never a backend).
#[test]
fn unknown_field_refused() {
    for at in [
        "/extra",
        "/video/backend",
        "/audio/encoder",
        "/video/gop/bFrames",
        // Inside the enum variants and the loudness block too.
        "/video/rc/vbr/encoder",
        "/video/size/fixed/depth",
        "/loudness/lra",
    ] {
        let e = parse(&with(at, Some(json!("videotoolbox")))).unwrap_err();
        assert_eq!(e.code, "FORMAT_TEMPLATE_INVALID", "{at}: {e:?}");
        assert_eq!(e.details["reason"], "shape", "{at}");
        assert!(e.message.contains("unknown field"), "{at}: {}", e.message);
        assert!(
            e.details["line"].is_u64() && e.details["column"].is_u64(),
            "{at}"
        );
    }
    let e = template::parse("{ not json").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("FORMAT_TEMPLATE_INVALID", &json!("shape"))
    );
    let e = template::parse_bytes(&[0xff, 0xfe]).unwrap_err();
    assert_eq!(e.details["reason"], "utf8");
}

/// One case per bound: each refusal names its reason and the JSON pointer of the field.
#[test]
fn bounds_refused() {
    let cases: Vec<(&str, Value, &str)> = vec![
        ("/name", json!("Bad"), "name"),
        ("/name", json!("-lead"), "name"),
        ("/name", json!(""), "name"),
        ("/name", json!("a".repeat(65)), "name"),
        ("/name", json!("av1/web"), "name"),
        ("/version", json!(0), "version"),
        ("/title", json!(""), "title"),
        ("/title", json!("a\nb"), "title"),
        ("/title", json!("t".repeat(121)), "title"),
        ("/video/profile", json!("main10"), "profile"),
        (
            "/video/size",
            json!({ "fixed": { "width": 1081, "height": 1920 } }),
            "size",
        ),
        (
            "/video/size",
            json!({ "fixed": { "width": 1080, "height": 1919 } }),
            "size",
        ),
        (
            "/video/size",
            json!({ "fixed": { "width": 62, "height": 64 } }),
            "size",
        ),
        (
            "/video/size",
            json!({ "fixed": { "width": 8194, "height": 64 } }),
            "size",
        ),
        ("/video/rc", json!({ "vbr": { "bps": 99_999 } }), "bitrate"),
        (
            "/video/rc",
            json!({ "vbr": { "bps": 400_000_001 } }),
            "bitrate",
        ),
        (
            "/video/rc",
            json!({ "vbrPerPixel": { "bppMilli": 0, "minBps": 2_000_000, "maxBps": 16_000_000 } }),
            "bitrate",
        ),
        (
            "/video/rc",
            json!({ "vbrPerPixel": { "bppMilli": 100, "minBps": 99_999, "maxBps": 16_000_000 } }),
            "bitrate",
        ),
        (
            "/video/rc",
            json!({ "vbrPerPixel": { "bppMilli": 100, "minBps": 2_000_000, "maxBps": 400_000_001 } }),
            "bitrate",
        ),
        (
            "/video/rc",
            json!({ "vbrPerPixel": { "bppMilli": 100, "minBps": 16_000_000, "maxBps": 2_000_000 } }),
            "bitrate",
        ),
        (
            "/video/gop",
            json!({ "secondsMilli": 99, "closed": true }),
            "gop",
        ),
        (
            "/video/gop",
            json!({ "secondsMilli": 10_001, "closed": true }),
            "gop",
        ),
        (
            "/video/gop",
            json!({ "secondsMilli": 2000, "closed": false }),
            "gop",
        ),
        ("/video/preset", json!(14), "preset"),
        ("/audio/channels", json!(1), "channels"),
        ("/audio/rate", json!(44_100), "rate"),
        ("/loudness", json!({ "integrated": -40.1 }), "loudness"),
        ("/loudness", json!({ "integrated": 0.1 }), "loudness"),
        ("/loudness", json!({ "truePeak": -9.1 }), "loudness"),
        ("/loudness", json!({ "truePeak": 0.1 }), "loudness"),
        ("/safeZone", json!("cinema"), "safeZone"),
    ];
    for (at, value, reason) in cases {
        let e = parse(&with(at, Some(value.clone()))).unwrap_err();
        assert_eq!(e.code, "FORMAT_TEMPLATE_INVALID", "{at} = {value}: {e:?}");
        assert_eq!(e.details["reason"], reason, "{at} = {value}: {e:?}");
        assert!(
            e.details["path"].as_str().unwrap().starts_with(at),
            "{at} = {value}: {e:?}"
        );
        assert!(e.message.contains(at), "{at}: {}", e.message);
    }
    // Opus has its own bounds: 6…510 kb/s.
    let mut v = base();
    v["audio"] = json!({ "codec": "opus", "bitrate": 510_000, "channels": 2, "rate": 48_000 });
    v["video"]["codec"] = json!("av1");
    v["video"]["profile"] = json!("main");
    assert!(parse(&v).is_ok());
    v["audio"]["bitrate"] = json!(510_001);
    assert_eq!(parse(&v).unwrap_err().details["reason"], "audioBitrate");
    v["audio"]["bitrate"] = json!(5_999);
    assert_eq!(parse(&v).unwrap_err().details["reason"], "audioBitrate");
    // The bounds themselves pass.
    for (at, value) in [
        (
            "/video/size",
            json!({ "fixed": { "width": 64, "height": 8192 } }),
        ),
        ("/video/rc", json!({ "vbr": { "bps": 100_000 } })),
        ("/video/rc", json!({ "vbr": { "bps": 400_000_000 } })),
        ("/video/gop", json!({ "secondsMilli": 100, "closed": true })),
        (
            "/video/gop",
            json!({ "secondsMilli": 10_000, "closed": true }),
        ),
        ("/video/size", json!("timeline")),
        ("/video/preset", json!(0)),
        (
            "/loudness",
            json!({ "integrated": -40.0, "truePeak": -9.0 }),
        ),
        ("/loudness", json!({ "integrated": 0.0, "truePeak": 0.0 })),
        ("/safeZone", json!("generic-9x16")),
    ] {
        // Under the baseline tables: a catalogue zone a later release drops is not a bound.
        assert!(
            with_catalogue(baseline(), || parse(&with(at, Some(value.clone())))).is_ok(),
            "{at} = {value}"
        );
    }
}

/// `test-av1-aac` (Decision 4) is never one of the pack's templates: `pack_fixtures()` is the pack's
/// four; with the `testing` feature (on in this test build) `fixture` resolves it too, for the Linux
/// AAC export tests.
#[test]
fn test_template_only_with_testing() {
    assert!(
        template::pack_fixtures()
            .iter()
            .all(|t| t.name != "test-av1-aac")
    );
    let t = template::fixture("test-av1-aac").expect("testing is on in this build");
    assert_eq!(t.video.codec, VideoCodec::Av1);
    assert_eq!(t.video.size, fixed(1080, 1920));
    assert_eq!(t.video.rc, RcRule::Vbr { bps: 6_000_000 });
    assert_eq!(t.video.gop, gop(2000));
    assert_eq!(t.audio.codec, AudioCodec::Aac);
    assert_eq!(t.audio.bitrate, 192_000);
    assert_eq!(t.loudness, loud(Some(-14.0), Some(-1.0)));
    // The file is compiled in only behind the feature.
    let src = include_str!("../src/export/template.rs");
    let at = src.find("test-av1-aac.json").unwrap();
    assert!(
        src[..at]
            .rsplit_once("#[cfg(")
            .is_some_and(|(_, tail)| tail.starts_with("feature = \"testing\")]")),
        "test-av1-aac.json is included only with the testing feature"
    );
}

/// Decision 11: every skip refuses an export but a source time past its asset, an
/// unsupported colour profile and an extreme audio stretch, which warn; an unknown code
/// (and an audio effect the engine does not know) refuses.
#[test]
fn severity_table() {
    for code in [
        "LAYER_UNAVAILABLE",
        "CODEC_UNAVAILABLE",
        "ORIGINALS_MISSING",
        "CAPTIONS_UNMEASURED",
        "MATTE_MISSING",
        "LUT_INVALID",
        "TEMPLATE_INVALID",
        "FONT_UNPINNED",
        "UNSUPPORTED_PIXEL_FORMAT",
        "AUDIO_EFFECT_UNAVAILABLE",
        "SOMETHING_NEW",
        "",
    ] {
        assert_eq!(severity::of(code), Severity::Refuse, "{code}");
    }
    for code in [
        "SOURCE_OUT_OF_RANGE",
        "COLOUR_PROFILE_UNSUPPORTED",
        "AUDIO_STRETCH_EXTREME",
        "AUDIO_NON_FINITE",
    ] {
        assert_eq!(severity::of(code), Severity::Warn, "{code}");
    }
    // A look that drew the layer anyway (6D's `LookSkipped.drawn`: a missing matte drawn
    // unmasked) changes nothing: the class is the code's alone, so an export still refuses.
    assert_eq!(severity::of("MATTE_MISSING"), Severity::Refuse);
    assert_eq!(
        severity::WARN,
        [
            "SOURCE_OUT_OF_RANGE",
            "COLOUR_PROFILE_UNSUPPORTED",
            "AUDIO_STRETCH_EXTREME",
            "AUDIO_NON_FINITE"
        ]
    );
    assert!(severity::REFUSE.contains(&"AUDIO_EFFECT_UNAVAILABLE"));
}

/// serde would take a positional array for any object; no template field is an array.
#[test]
fn positional_arrays_refused() {
    let whole = json!(["arr", 1, "Array", "mp4",
        ["h264", "high", { "fixed": [1080, 1920] }, { "vbr": [12_000_000] }, [2000, true]],
        ["aac", 192_000, 2, 48_000], [-14.0, -1.0]]);
    let e = parse(&whole).unwrap_err();
    assert_eq!(
        (e.details["path"].as_str(), e.details["reason"].as_str()),
        (Some("/"), Some("shape"))
    );
    for (at, value) in [
        ("/video/gop", json!([2000, true])),
        ("/loudness", json!([-14.0])),
        ("/video/size", json!({ "fixed": [1080, 1920] })),
    ] {
        let e = parse(&with(at, Some(value.clone()))).unwrap_err();
        assert_eq!(e.code, "FORMAT_TEMPLATE_INVALID", "{at}");
        assert_eq!(e.details["reason"], "shape", "{at}");
        assert!(
            e.details["path"].as_str().unwrap().starts_with(at),
            "{at}: {e:?}"
        );
    }
}

/// Untrusted text is echoed short; bidi controls are refused in a title; the bounds the list
/// test does not reach.
#[test]
fn untrusted_text_and_remaining_bounds() {
    let long = "x".repeat(1_000_000);
    for (at, value) in [
        ("/name", json!(long)),
        ("/safeZone", json!(long)),
        ("/video/codec", json!(long)),
    ] {
        let e = parse(&with(at, Some(value))).unwrap_err();
        assert!(e.message.len() < 1_000, "{at}: {} bytes", e.message.len());
    }
    let e = parse(&with("/title", Some(json!("Reel \u{202E}4pm.exe")))).unwrap_err();
    assert_eq!(e.details["reason"], "title");
    // AV1 is Main only.
    let mut v = base();
    v["video"]["codec"] = json!("av1");
    v["video"]["profile"] = json!("high");
    assert_eq!(parse(&v).unwrap_err().details["reason"], "profile");
    // 10 bits a pixel a frame at most.
    let e = parse(&with("/video/rc", Some(json!({ "vbrPerPixel": { "bppMilli": 10_001, "minBps": 2_000_000, "maxBps": 16_000_000 } })))).unwrap_err();
    assert_eq!(e.details["reason"], "bitrate");
}

// 6E Task 32 (OD4): `video.encoder: "auto" | "software"`; absent is `auto`.

#[test]
fn encoder_field_parses() {
    use template::EncoderChoice;
    let t = parse(&with("/video/encoder", Some(json!("software")))).unwrap();
    assert_eq!(t.video.encoder, EncoderChoice::Software);
    // It serialises back (a pack's template travels in the job's params).
    let back = serde_json::to_value(&t).unwrap();
    assert_eq!(back["video"]["encoder"], json!("software"));
    assert_eq!(parse(&back).unwrap(), t);
    let t = parse(&with("/video/encoder", Some(json!("auto")))).unwrap();
    assert_eq!(t.video.encoder, EncoderChoice::Auto);
    // Absent is `auto`, and `auto` is left out when written, so a template without it keeps
    // its bytes (and its hash) across the change.
    let t = parse(&base()).unwrap();
    assert_eq!(t.video.encoder, EncoderChoice::Auto);
    let back = serde_json::to_value(&t).unwrap();
    assert!(back["video"].get("encoder").is_none(), "{back}");
}

#[test]
fn bad_encoder_value_refused() {
    for bad in [
        json!("hardware"),
        json!("videotoolbox"),
        json!("Software"),
        json!(""),
        json!(null),
        json!(1),
        json!({ "software": true }),
    ] {
        let e = parse(&with("/video/encoder", Some(bad.clone()))).unwrap_err();
        assert_eq!(e.code, "FORMAT_TEMPLATE_INVALID", "{bad}: {e:?}");
        assert_eq!(e.details["path"], json!("/video/encoder"), "{bad}: {e:?}");
        assert_eq!(e.details["reason"], json!("encoder"), "{bad}: {e:?}");
        assert!(e.message.starts_with("/video/encoder: "), "{}", e.message);
    }
}

#[test]
fn first_party_templates_are_auto() {
    use template::EncoderChoice;
    for t in template::pack_fixtures() {
        assert_eq!(t.video.encoder, EncoderChoice::Auto, "{}", t.name);
        let v = serde_json::to_value(t).unwrap();
        assert!(v["video"].get("encoder").is_none(), "{}: {v}", t.name);
    }
}

/// The kernel compiles in no format template (P0 Task 9; fc §2.5): outside the `testing` feature
/// `template.rs` holds no `include_str!`, no `first_party` and no `find`, so a template reaches a
/// render only through a pack. `FIRST_PARTY_JSON` was the four files; `testing` keeps the pack's
/// files (read by path) and `test-av1-aac` for tests.
#[test]
fn fin_media_ships_no_template() {
    let src = include_str!("../src/export/template.rs");
    for gone in ["FIRST_PARTY_JSON", "fn first_party", "pub fn find"] {
        assert!(!src.contains(gone), "template.rs still has `{gone}`");
    }
    let lines: Vec<&str> = src.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if !line.contains("include_str!") {
            continue;
        }
        let guarded = lines[..i]
            .iter()
            .rev()
            .take_while(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//"))
            .any(|l| l.contains("cfg(feature = \"testing\")"));
        assert!(
            guarded,
            "template.rs:{} compiles a file in outside `testing`: {line}",
            i + 1
        );
    }
}

/// Every file of the bundled `@finisher/formats` pack parses with `template::parse` (what the
/// install does, 6E Task 2b), in the manifest's order, and `fixture` serves exactly those.
#[test]
#[allow(clippy::disallowed_methods)] // a test reading the repository's own pack files
fn pack_templates_parse_with_fin_media() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/plugins/bundled/formats");
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(dir.join("finisher-plugin.json")).unwrap()).unwrap();
    let paths: Vec<&str> = manifest["contributes"]["formatTemplates"]
        .as_array()
        .expect("the pack contributes templates")
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    assert_eq!(paths.len(), 4, "{paths:?}");
    let mut names = Vec::new();
    for p in &paths {
        let bytes = std::fs::read(dir.join(p)).unwrap();
        let t = template::parse_bytes(&bytes).unwrap_or_else(|e| panic!("{p}: {e:?}"));
        assert_eq!(
            template::fixture(&t.name),
            Some(&t),
            "{p}: the fixture is the pack's file"
        );
        names.push(t.name);
    }
    let served: Vec<&str> = template::pack_fixtures()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(served, names);
}
