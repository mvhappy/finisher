//! `media.render` v1 types and the range arithmetic (6E plan Task 6; Decisions 1, 2, 6, 20).

use fin_core::{CoreError, Rational};
use fin_media::backend::{EncodePurpose, VendorClass};
use fin_media::export::fit::H264Level;
use fin_media::export::template::{self, LoudnessTarget};
use fin_media::jobs::{
    ExportFile, ExportReport, FellBack, FrameQuality, LoudnessMeasured, PlanSample, Profile,
    RenderParams, RenderPurpose, RenderRange, RenderResult, ReportAudio, ReportDigests,
    ReportLoudness, ReportRange, ReportVerify, ReportVideo, TemplatePack, TemplateRef,
    audio_sample_at,
};
use fin_media::{AudioCodec, Size, VideoCodec};
use serde_json::{Value, json};

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

fn ntsc() -> Rational {
    r(30000, 1001)
}

/// `round_half_up(t × 48000)` in exact integers, independently of the crate.
fn exact_sample(t: Rational) -> i128 {
    let n = i128::from(t.num()) * 48_000;
    let d = i128::from(t.den());
    (2 * n + d).div_euclid(2 * d)
}

// --- the range -------------------------------------------------------------------------------

#[test]
fn frames_ceil_exact() {
    let end = r(3600, 1);
    let of = |from, to, rate| RenderRange::of(from, to, rate, end).unwrap();
    // 10 s at 29.97 is 299.7 frames: the last, partial frame is rendered.
    assert_eq!(of(Rational::zero(), r(10, 1), ntsc()).frames, 300);
    // 5/3 s at 24 is exactly 40.
    assert_eq!(of(r(1, 3), r(2, 1), r(24, 1)).frames, 40);
    // Whole numbers have no extra frame; one tick past adds one.
    assert_eq!(of(Rational::zero(), r(1, 1), r(30, 1)).frames, 30);
    assert_eq!(of(Rational::zero(), r(30001, 30000), r(30, 1)).frames, 31);
    // A range shorter than a frame is one frame.
    assert_eq!(of(r(1, 2), r(1_000_001, 2_000_000), r(24, 1)).frames, 1);
}

#[test]
fn frame_times_are_from_plus_n_over_rate() {
    let g = RenderRange::of(r(1, 3), r(2, 1), r(24, 1), r(10, 1)).unwrap();
    assert_eq!(g.frame_time(0).unwrap(), r(1, 3));
    assert_eq!(
        g.frame_time(1).unwrap(),
        r(1, 3).checked_add(r(1, 24)).unwrap()
    );
    assert_eq!(
        g.frame_time(39).unwrap(),
        r(1, 3).checked_add(r(39, 24)).unwrap()
    );
    // The video lasts N / rate, not to − from.
    assert_eq!(g.duration().unwrap(), r(40, 24));
    let h = RenderRange::of(Rational::zero(), r(10, 1), ntsc(), r(10, 1)).unwrap();
    assert_eq!(h.duration().unwrap(), r(300 * 1001, 30000));
}

#[test]
fn audio_samples_from_rationals() {
    // One hour at 29.97 starting on frame 7: the count is the exact rounding at both ends.
    let from = r(7 * 1001, 30000);
    let to = from.checked_add(r(3600, 1)).unwrap();
    let g = RenderRange::of(from, to, ntsc(), r(7200, 1)).unwrap();
    assert_eq!(i128::from(g.first_sample), exact_sample(from));
    assert_eq!(i128::from(g.samples), exact_sample(to) - exact_sample(from));
    assert_eq!(g.samples, 3600 * 48_000);
    // Chunks between frame boundaries, each from its own rational time, add up exactly.
    let mut total = 0u64;
    let mut prev = g.samples_before(0).unwrap();
    assert_eq!(prev, 0);
    for n in 1..=g.frames {
        // Each boundary is within half a sample of its exact time (an independent bound).
        let t = g.frame_time(n).unwrap();
        let unclamped = i128::from(g.first_sample) + i128::from(g.samples_before(n).unwrap());
        let (tn, td) = (i128::from(t.num()), i128::from(t.den()));
        assert!(
            2 * (unclamped * td - tn * 48_000).abs() <= td,
            "frame {n} off by more than ½ sample"
        );
        let at = g.samples_before(n).unwrap().min(g.samples);
        assert!(at >= prev);
        total += at - prev;
        prev = at;
    }
    assert_eq!(total, g.samples, "no accumulated drift over an hour");

    // A 10 min range at 29.97 starting off the sample grid: every frame boundary is within
    // half a sample of its exact time.
    let from = r(1, 7);
    let to = from.checked_add(r(600, 1)).unwrap();
    let g = RenderRange::of(from, to, ntsc(), r(3600, 1)).unwrap();
    let half = r(1, 2);
    for n in 0..g.frames {
        let t = g.frame_time(n).unwrap();
        let at = audio_sample_at(t).unwrap();
        assert_eq!(i128::from(at), exact_sample(t));
        let exact = t.checked_mul(Rational::from_int(48_000)).unwrap();
        let off = Rational::from_int(at).checked_sub(exact).unwrap();
        let off = if off.is_negative() {
            off.checked_neg().unwrap()
        } else {
            off
        };
        assert!(off <= half, "frame {n}: {off}");
    }
    // The start offset: |sample_at(from) − from × 48000| = |6857 − 6857.142…| = 1/7.
    assert_eq!(g.start_offset().unwrap(), r(1, 7));
    assert!((g.av_offset_samples() - 1.0 / 7.0).abs() < 1e-12);
    assert_eq!(
        RenderRange::of(Rational::zero(), r(1, 1), r(30, 1), r(1, 1))
            .unwrap()
            .start_offset()
            .unwrap(),
        Rational::zero()
    );
}

#[test]
fn sample_rounding_halves_up() {
    // 1/96000 s is half a sample: up, as fin_audio::time::sample_at.
    assert_eq!(audio_sample_at(r(1, 96_000)).unwrap(), 1);
    assert_eq!(audio_sample_at(r(1, 96_001)).unwrap(), 0);
    assert_eq!(audio_sample_at(r(-1, 96_000)).unwrap(), 0);
    assert_eq!(audio_sample_at(r(3, 1)).unwrap(), 144_000);
}

fn refusal(e: CoreError) -> (String, Value) {
    (e.code.clone(), e.details["reason"].clone())
}

#[test]
fn ranges_are_refused_invalid_range() {
    let end = r(10, 1);
    let of = |from, to| refusal(RenderRange::of(from, to, r(24, 1), end).unwrap_err());
    let code = |reason: &str| ("INVALID_RANGE".to_string(), json!(reason));
    assert_eq!(of(r(2, 1), r(2, 1)), code("empty"));
    assert_eq!(of(r(3, 1), r(2, 1)), code("empty"));
    assert_eq!(of(r(-1, 24), r(2, 1)), code("negative"));
    // Task 5 as built: `references` answers empty refs past the end; the range refuses it.
    assert_eq!(of(r(9, 1), r(21, 2)), code("pastEnd"));
    assert_eq!(of(r(11, 1), r(12, 1)), code("pastEnd"));
    // The end itself is in: `[from, end)`.
    assert!(RenderRange::of(r(9, 1), end, r(24, 1), end).is_ok());
    // An empty timeline has no range.
    assert_eq!(
        refusal(
            RenderRange::of(Rational::zero(), r(1, 1), r(24, 1), Rational::zero()).unwrap_err()
        ),
        code("pastEnd")
    );
    let e = RenderRange::of(r(9, 1), r(21, 2), r(24, 1), end).unwrap_err();
    assert_eq!(e.details["end"], json!("10"));
    assert!(e.fix.is_some());
    // A rate that is not positive.
    let e = RenderRange::of(Rational::zero(), r(1, 1), Rational::zero(), end).unwrap_err();
    assert_eq!(e.code, "INVALID_RANGE");
}

// --- params ----------------------------------------------------------------------------------

const PACK_TEMPLATE: &str = r#"{
  "name": "warm-reel", "version": 3, "title": "Warm reel", "container": "mp4",
  "video": { "codec": "av1", "profile": "main", "size": { "fixed": { "width": 1080, "height": 1920 } },
             "rc": { "vbr": { "bps": 8000000 } }, "gop": { "secondsMilli": 2000, "closed": true }, "preset": 8 },
  "audio": { "codec": "opus", "bitrate": 128000, "channels": 2, "rate": 48000 },
  "loudness": { "integrated": -16.0, "truePeak": -1.5 }
}"#;

fn params(purpose: RenderPurpose) -> RenderParams {
    RenderParams {
        project_id: "p1".into(),
        branch: "main".into(),
        rev: 42,
        facts_digest: "ab".repeat(32),
        timeline: "tl1".into(),
        from: Rational::zero(),
        to: r(10, 1),
        template: template::find("av1-web").unwrap().clone(),
        pack: None,
        purpose,
        out_name: "export.mp4".into(),
        out: None,
        overwrite: false,
        resolution: None,
        rate: None,
        confine: None,
        plan_samples: vec![],
        qualified: vec![],
        software: None,
        audio_plan: None,
    }
}

#[test]
fn params_carry_template_copy() {
    // A content-pack template, not in the first-party table: the job replays from
    // `in/params.json` alone.
    let t = template::parse(PACK_TEMPLATE).unwrap();
    assert!(template::find(&t.name).is_none());
    let mut p = params(RenderPurpose::Export);
    p.template = t.clone();
    p.pack = Some(TemplatePack {
        id: "@acme/reels".into(),
        version: "1.4.0".into(),
    });
    let text = serde_json::to_string(&p).unwrap();
    let back: RenderParams = serde_json::from_str(&text).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.template, t);
    assert!(back.check().is_ok());
    assert_eq!(
        back.template_ref(),
        TemplateRef {
            name: "@acme/reels:warm-reel".into(),
            version: 3,
            pack: Some(TemplatePack {
                id: "@acme/reels".into(),
                version: "1.4.0".into()
            }),
        }
    );
    // A first-party template is named bare, with no pack.
    let fp = params(RenderPurpose::Export);
    assert_eq!(
        fp.template_ref(),
        TemplateRef {
            name: "av1-web".into(),
            version: fp.template.version,
            pack: None
        }
    );
    let v = serde_json::to_value(&fp).unwrap();
    assert_eq!(v["template"]["name"], "av1-web");
    assert_eq!(v["outName"], "export.mp4");
    assert_eq!(v["rev"], 42);
    assert!(v.get("pack").is_none());
    assert!(v.get("planSamples").is_none());
    assert!(v.get("audioPlan").is_none());
}

#[test]
fn params_are_checked() {
    let mut v = serde_json::to_value(params(RenderPurpose::Export)).unwrap();
    v["surprise"] = json!(1);
    assert!(serde_json::from_value::<RenderParams>(v).is_err());

    let bad = |f: &dyn Fn(&mut RenderParams)| {
        let mut p = params(RenderPurpose::Export);
        f(&mut p);
        let e = p.check().unwrap_err();
        (
            e.code,
            e.details["field"].as_str().unwrap_or_default().to_string(),
        )
    };
    let field = |f: &str| ("JOB_PARAMS_INVALID".to_string(), f.to_string());
    assert_eq!(bad(&|p| p.from = r(-1, 1)), field("from"));
    assert_eq!(bad(&|p| p.to = Rational::zero()), field("to"));
    for name in [
        "",
        "export.mov",
        "a/b.mp4",
        "a\\b.mp4",
        ".mp4",
        "x\u{1}.mp4",
        "..mp4",
        "CON.mp4",
        "nul.mp4",
        "a*?.mp4",
        "a<b>.mp4",
        "a b.mp4",
        "export.MP4",
        &format!("{}.mp4", "a".repeat(65)),
    ] {
        assert_eq!(
            bad(&|p| p.out_name = name.into()),
            field("outName"),
            "{name:?}"
        );
    }
    assert_eq!(
        bad(&|p| p.facts_digest = "xyz".into()),
        field("factsDigest")
    );
    // A pack template's id is `@<pub>/<pack>` by the plugin id grammar, with a bounded version.
    for (id, version) in [
        ("acme", "1.0.0"),
        ("@-/-", "1.0.0"),
        ("@a/b", "1.0.0"),
        ("@con/pack", "1.0.0"),
        ("@acme/pa--ck", "1.0.0"),
        ("@acme/pack-", "1.0.0"),
        ("@Acme/pack", "1.0.0"),
        ("@acme/pack", ""),
        ("@acme/pack", "1 0"),
    ] {
        assert_eq!(
            bad(&|p| p.pack = Some(TemplatePack {
                id: id.into(),
                version: version.into()
            })),
            field("pack"),
            "{id:?} {version:?}"
        );
    }
    let mut ok = params(RenderPurpose::Export);
    ok.out_name = "My_reel-2.mp4".into();
    ok.pack = Some(TemplatePack {
        id: "@finisher/captions-basic".into(),
        version: "1.2.0+build.1".into(),
    });
    ok.check().unwrap();
    // The destination (Task 13): `out` is a path the host resolves; `overwrite` defaults off and
    // is left out of the JSON when off.
    for out in ["", "a\0b.mp4", &"a".repeat(4097)] {
        assert_eq!(bad(&|p| p.out = Some(out.into())), field("out"), "{out:?}");
    }
    ok.out = Some("/elsewhere/cut.mp4".into());
    ok.overwrite = true;
    ok.check().unwrap();
    let v = serde_json::to_value(&ok).unwrap();
    assert_eq!(
        (v["out"].as_str(), v["overwrite"].as_bool()),
        (Some("/elsewhere/cut.mp4"), Some(true))
    );
    let plain = serde_json::to_value(params(RenderPurpose::Export)).unwrap();
    assert!(plain.get("out").is_none() && plain.get("overwrite").is_none());
    // The timeline's resolution (review 1: the memory rule of a `size: timeline` template): a
    // pixel count when named, absent from the JSON when not.
    for (w, h) in [(0, 1080), (1920, 0), (16385, 1080)] {
        assert_eq!(
            bad(&|p| p.resolution = Some(fin_media::Size::new(w, h))),
            field("resolution"),
            "{w}x{h}"
        );
    }
    ok.resolution = Some(fin_media::Size::new(3840, 2160));
    ok.check().unwrap();
    assert_eq!(
        serde_json::to_value(&ok).unwrap()["resolution"],
        json!({ "width": 3840, "height": 2160 })
    );
    assert!(
        serde_json::to_value(params(RenderPurpose::Export))
            .unwrap()
            .get("resolution")
            .is_none()
    );
    // The template inside the params goes through the same checks as any other.
    assert_eq!(bad(&|p| p.template.audio.rate = 44_100), field("template"));
}

#[test]
fn confine_is_project_or_absent() {
    // Task 14 review B1: an agent's or an MCP principal's export is confined to its project.
    let mut p = params(RenderPurpose::Export);
    assert!(serde_json::to_value(&p).unwrap().get("confine").is_none());
    p.confine = Some(fin_media::jobs::render::ExportConfine::Project);
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["confine"], json!("project"));
    let back: RenderParams = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back, p);
    let mut other = v;
    other["confine"] = json!("anywhere");
    assert!(serde_json::from_value::<RenderParams>(other).is_err());
}

#[test]
fn qa_purpose_maps_to_qa_render() {
    assert_eq!(
        RenderPurpose::QaRender.encode_purpose(),
        EncodePurpose::QaRender
    );
    assert_eq!(
        RenderPurpose::Export.encode_purpose(),
        EncodePurpose::Export
    );
    assert_eq!(
        serde_json::to_value(RenderPurpose::QaRender).unwrap(),
        "qaRender"
    );
    assert_eq!(
        serde_json::to_value(RenderPurpose::Export).unwrap(),
        "export"
    );
    let v = serde_json::to_value(params(RenderPurpose::QaRender)).unwrap();
    assert_eq!(v["purpose"], "qaRender");
}

// --- the report ------------------------------------------------------------------------------

fn measured(integrated: Option<f64>) -> LoudnessMeasured {
    LoudnessMeasured {
        integrated,
        range: 4.5,
        true_peak: integrated.map(|_| -1.2),
        sample_peak: integrated.map(|_| -1.9),
    }
}

fn report() -> ExportReport {
    ExportReport {
        file: ExportFile::inside("workspace/shared/exports/tl1-av1-web.mp4"),
        bytes: 1_234_567,
        blake3: "cd".repeat(32),
        duration: r(300 * 1001, 30000),
        frames: 300,
        rate: ntsc(),
        size: Size {
            width: 1920,
            height: 1080,
        },
        range: ReportRange {
            from: Rational::zero(),
            to: r(10, 1),
        },
        template: TemplateRef {
            name: "av1-web".into(),
            version: 1,
            pack: None,
        },
        purpose: RenderPurpose::Export,
        video: ReportVideo {
            codec: VideoCodec::Av1,
            profile: Profile::Main,
            level: None,
            encoder: "svt-av1".into(),
            class: VendorClass::Software,
            hw: false,
            bitrate: 6_220_800,
            qualified: None,
        },
        audio: ReportAudio {
            codec: AudioCodec::Opus,
            encoder: "libopus".into(),
            rate: 48_000,
            channels: 2,
            bitrate: 160_000,
            priming: 312,
            loudness: ReportLoudness {
                target: Some(LoudnessTarget {
                    integrated: Some(-14.0),
                    true_peak: Some(-1.0),
                }),
                before: measured(Some(-20.5)),
                after: measured(Some(-14.0)),
                gain_db: 6.5,
                limited: true,
                ceiling: Some(-1.0),
            },
        },
        av_offset_samples: 0.0,
        fell_back: vec![],
        verify: ReportVerify {
            frames: 300,
            samples: 480_000,
            first: FrameQuality::new(f64::INFINITY, 1.0),
            last: FrameQuality::new(41.25, 0.985),
            loudness_lu: Some(0.03),
        },
        digests: ReportDigests {
            plan: "01".repeat(32),
            render: "02".repeat(32),
            mix: "03".repeat(32),
        },
        warnings: vec![],
        render_version: fin_media::RENDER_VERSION,
        audio_version: fin_media::AUDIO_VERSION,
        text_engine: None,
        plan_samples: vec![PlanSample {
            at: Rational::zero(),
            blake3: "04".repeat(32),
        }],
        rev: 42,
        branch: "main".into(),
    }
}

fn schema_defs() -> Value {
    fin_core::json_schema_with(|g| {
        g.subschema_for::<RenderParams>();
        g.subschema_for::<RenderResult>();
        g.subschema_for::<ExportReport>();
    })["$defs"]
        .clone()
}

/// A structural check of `v` against `s`: `$ref`, `allOf`, `anyOf`/`oneOf`, object
/// `required`/`properties`/`additionalProperties`, arrays, scalar types and `enum`/`const`.
fn conforms(v: &Value, s: &Value, defs: &Value, at: &str) -> Result<(), String> {
    if s == &json!(true) {
        return Ok(());
    }
    if let Some(name) = s["$ref"].as_str() {
        let def = &defs[name.trim_start_matches("#/$defs/")];
        if def.is_null() {
            return Err(format!("{at}: no definition {name}"));
        }
        conforms(v, def, defs, at)?;
    }
    if let Some(all) = s["allOf"].as_array() {
        for part in all {
            conforms(v, part, defs, at)?;
        }
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(any) = s[key].as_array()
            && !any.iter().any(|part| conforms(v, part, defs, at).is_ok())
        {
            return Err(format!("{at}: {v} matches no {key} branch"));
        }
    }
    if let Some(c) = s.get("const")
        && c != v
    {
        return Err(format!("{at}: {v} is not {c}"));
    }
    if let Some(e) = s["enum"].as_array()
        && !e.contains(v)
    {
        return Err(format!("{at}: {v} not in {e:?}"));
    }
    let types: Vec<&str> = match &s["type"] {
        Value::String(t) => vec![t.as_str()],
        Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if !types.is_empty() {
        let ok = types.iter().any(|t| match *t {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "integer" => v.is_i64() || v.is_u64(),
            "number" => v.is_number(),
            "boolean" => v.is_boolean(),
            "null" => v.is_null(),
            _ => false,
        });
        if !ok {
            return Err(format!("{at}: {v} is not {types:?}"));
        }
    }
    if let Some(o) = v.as_object()
        && s.get("properties").is_some()
    {
        for req in s["required"].as_array().into_iter().flatten() {
            let req = req.as_str().unwrap();
            if !o.contains_key(req) {
                return Err(format!("{at}: missing required {req}"));
            }
        }
        for (k, x) in o {
            match s["properties"].get(k) {
                Some(p) => conforms(x, p, defs, &format!("{at}/{k}"))?,
                None if s["additionalProperties"] == json!(false) => {
                    return Err(format!("{at}: unknown property {k}"));
                }
                None => {}
            }
        }
    }
    if let (Some(items), Some(a)) = (s.get("items"), v.as_array()) {
        for (i, x) in a.iter().enumerate() {
            conforms(x, items, defs, &format!("{at}/{i}"))?;
        }
    }
    Ok(())
}

#[test]
fn report_round_trips() {
    let defs = schema_defs();
    let full = {
        let mut rep = report();
        rep.file = ExportFile::external("reel.mp4");
        rep.template = TemplateRef {
            name: "@acme/reels:warm-reel".into(),
            version: 3,
            pack: Some(TemplatePack {
                id: "@acme/reels".into(),
                version: "1.4.0".into(),
            }),
        };
        rep.video.codec = VideoCodec::H264;
        rep.video.profile = Profile::High;
        rep.video.level = Some(H264Level { idc: 42 });
        rep.av_offset_samples = 1.0 / 7.0;
        rep.fell_back = vec![FellBack {
            from: "videotoolbox".into(),
            to: "codec-plugin".into(),
            code: "ENCODER_HUNG".into(),
        }];
        rep.warnings = vec![
            CoreError::new("EXPORT_ASPECT_FIT", "bars")
                .with_details(json!({
                    "timeline": [1920, 1080],
                    "frame": [1080, 1920],
                    "template": "av1-vertical",
                    "viewport": { "x": 0, "y": 656, "width": 1080, "height": 608 },
                })),
        ];
        rep.text_engine = Some("fin-text 1 / swash".into());
        rep
    };
    for rep in [report(), full] {
        let result = RenderResult {
            report: rep,
            media: None,
        };
        let v = serde_json::to_value(&result).unwrap();
        conforms(&v, &defs["RenderResult"], &defs, "").unwrap();
        let back: RenderResult = serde_json::from_value(v).unwrap();
        assert_eq!(back, result);
    }
    for p in [params(RenderPurpose::QaRender), {
        let mut p = params(RenderPurpose::Export);
        p.pack = Some(TemplatePack {
            id: "@acme/reels".into(),
            version: "1.4.0".into(),
        });
        p.plan_samples = vec![PlanSample {
            at: r(10, 1),
            blake3: "05".repeat(32),
        }];
        p.audio_plan = Some("06".repeat(32));
        p
    }] {
        let v = serde_json::to_value(&p).unwrap();
        conforms(&v, &defs["RenderParams"], &defs, "").unwrap();
    }
}

#[test]
fn report_optional_fields_absent_when_none() {
    let mut rep = report();
    rep.audio.loudness.target = None;
    rep.audio.loudness.before = measured(None);
    rep.verify.loudness_lu = None;
    let v = serde_json::to_value(&rep).unwrap();
    assert_eq!(
        v["file"],
        json!({ "external": false, "path": "workspace/shared/exports/tl1-av1-web.mp4" })
    );
    assert!(v["video"].get("level").is_none());
    assert!(v["template"].get("pack").is_none());
    assert!(v.get("textEngine").is_none());
    assert!(v["audio"]["loudness"].get("target").is_none());
    let before = &v["audio"]["loudness"]["before"];
    for k in ["integrated", "truePeak", "samplePeak"] {
        assert!(before.get(k).is_none(), "{k}");
    }
    assert_eq!(before["range"], 4.5);
    assert!(v["verify"].get("loudnessLu").is_none());
    // An identical frame's PSNR is infinite: absent, never `null` or a string.
    assert!(v["verify"]["first"].get("psnr").is_none());
    assert_eq!(v["verify"]["last"]["psnr"], 41.25);
    assert_eq!(v["avOffsetSamples"], 0.0);
    assert_eq!(v["fellBack"], json!([]));
    assert_eq!(v["warnings"], json!([]));
    assert_eq!(v["duration"], json!("1001/100"));
    assert_eq!(v["rate"], json!("30000/1001"));
    assert_eq!(serde_json::from_value::<ExportReport>(v).unwrap(), rep);
    let ext = serde_json::to_value(ExportFile::external("reel.mp4")).unwrap();
    assert_eq!(ext, json!({ "external": true, "name": "reel.mp4" }));
}

#[test]
fn frame_quality_keeps_finite_psnr_only() {
    assert_eq!(FrameQuality::new(f64::INFINITY, 1.0).psnr, None);
    assert_eq!(FrameQuality::new(f64::NAN, 0.5).psnr, None);
    assert_eq!(FrameQuality::new(38.5, 0.97).psnr, Some(38.5));
}

#[test]
fn the_schema_names_the_render_types() {
    let defs = schema_defs();
    for name in [
        "RenderParams",
        "RenderPurpose",
        "RenderResult",
        "ExportReport",
        "ExportFile",
        "TemplateRef",
        "TemplatePack",
        "ReportVideo",
        "ReportAudio",
        "ReportLoudness",
        "LoudnessMeasured",
        "ReportVerify",
        "FrameQuality",
        "ReportDigests",
        "FellBack",
        "FormatTemplate",
    ] {
        assert!(defs.get(name).is_some(), "{name}");
    }
}

// --- the plan samples (Decision 8) ------------------------------------------------------------

#[test]
fn sample_frames_first_last_every_10s() {
    let of = |to: Rational, rate: Rational| {
        RenderRange::of(Rational::zero(), to, rate, r(7200, 1))
            .unwrap()
            .sample_frames()
    };
    // 25 s at 30 fps: N = 750.
    assert_eq!(of(r(25, 1), r(30, 1)), [0, 300, 600, 749]);
    // 29.97: ⌊10k × 30000/1001⌋ = 299, 599, 899; N = ⌈30 × 30000/1001⌉ = 900.
    assert_eq!(of(r(30, 1), ntsc()), [0, 299, 599, 899]);
    // A 10 s multiple that is the last frame is listed once; 20 s at 30 fps: N = 600.
    assert_eq!(of(r(20, 1), r(30, 1)), [0, 300, 599]);
    // ⌊10 × 30⌋ = 300 = N − 1 at N = 301: not below N − 1, so the last frame alone.
    assert_eq!(of(r(301, 30), r(30, 1)), [0, 300]);
    // One frame: frame 0 is also the last.
    assert_eq!(of(r(1, 30), r(30, 1)), [0]);
    assert_eq!(
        of(r(1, 100), r(30, 1)),
        [0],
        "a range shorter than a frame is one frame"
    );
    // The offset of `from` does not move them: they count output frames.
    let g = RenderRange::of(r(1, 3), r(25, 1), r(24, 1), r(7200, 1)).unwrap();
    assert_eq!(g.frames, 592);
    assert_eq!(g.sample_frames(), [0, 240, 480, 591]);
    // Below 0.1 fps (a frame every 20 s) ⌊10k / 20⌋ repeats: 0, 1, 1, 2, 2, …, each once.
    let slow = RenderRange::of(Rational::zero(), r(100, 1), r(1, 20), r(7200, 1)).unwrap();
    assert_eq!(
        (slow.frames, slow.sample_frames()),
        (5, vec![0, 1, 2, 3, 4])
    );
}

/// The release's own tables, spelled out: the frozen v1 presets, zones and base style. A test
/// that needs a catalogue zone runs under this one, so retuning the live catalogue does not
/// fail it.
fn baseline() -> fin_core::captions::presets::Catalogue {
    use fin_core::captions::frozen_v1;
    fin_core::captions::presets::Catalogue {
        presets: frozen_v1::presets().to_vec(),
        zones: frozen_v1::zones().to_vec(),
        default: frozen_v1::default_style(),
    }
}

/// A first-party render job checks its template's zone against the frozen v1 zones (arch D48):
/// a release whose catalogue dropped that zone still prepares it. A pack's template is checked
/// against the catalogue.
#[test]
fn first_party_job_reads_the_frozen_zones() {
    use fin_core::captions::presets::{Catalogue, default_style, presets, with_catalogue};
    let mut first = params(RenderPurpose::Export);
    first.template = template::find("social-9x16-1080p").unwrap().clone();
    assert!(first.template.safe_zone.is_some());
    let mut pack = first.clone();
    pack.pack = Some(TemplatePack {
        id: "@acme/reels".into(),
        version: "1.4.0".into(),
    });
    let (a, b) = with_catalogue(baseline(), || (first.check(), pack.check()));
    assert!(a.is_ok() && b.is_ok(), "{a:?} {b:?}");
    let empty = Catalogue {
        presets: presets().to_vec(),
        zones: Vec::new(),
        default: default_style(),
    };
    let (first, pack) = with_catalogue(empty, || (first.check(), pack.check()));
    assert!(first.is_ok(), "{first:?}");
    assert_eq!(pack.unwrap_err().details["field"], "template");
}

/// The inverse: a zone a later catalogue adds (not a frozen v1 name) is a pack template's to
/// name, never a first-party one's.
#[test]
fn catalogue_only_zone_is_a_packs_alone() {
    use fin_core::captions::frozen_v1;
    use fin_core::captions::presets::with_catalogue;
    const NEW: &str = "test-only-4x5";
    assert!(frozen_v1::zone(NEW).is_none());
    let mut catalogue = baseline();
    catalogue.zones.push(fin_core::captions::SafeZone {
        name: NEW,
        ..catalogue.zones[0]
    });
    let mut first = params(RenderPurpose::Export);
    first.template = template::find("social-9x16-1080p").unwrap().clone();
    first.template.safe_zone = Some(NEW.into());
    let mut pack = first.clone();
    pack.pack = Some(TemplatePack {
        id: "@acme/reels".into(),
        version: "1.4.0".into(),
    });
    let (first, pack) = with_catalogue(catalogue, || (first.check(), pack.check()));
    assert!(pack.is_ok(), "{pack:?}");
    let e = first.unwrap_err();
    assert_eq!(e.details["field"], "template", "{e:?}");
}
