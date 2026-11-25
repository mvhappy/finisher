//! `render.rs`'s unit tests: the reference check and the lines it prints.
use super::*;

#[test]
fn a_pack_reference_must_be_whole() {
    assert!(check_template("av1-web").is_ok());
    assert!(check_template("@acme/pack:reel").is_ok());
    for bad in [
        "@acme/pack",
        "@acme/pack:",
        "@acme:reel",
        "@Acme/pack:reel",
        "@acme/pack:Reel",
    ] {
        let e = check_template(bad).unwrap_err();
        assert_eq!(e.code, "USAGE", "{bad}");
        assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 2);
        assert_eq!(e.details["template"], bad);
        assert!(e.details["reason"].is_string(), "{bad}: {}", e.details);
    }
}

#[test]
fn refusals_list_each_asset_on_its_own_line() {
    let refusals = json!([
        { "code": "ORIGINALS_MISSING", "message": "2 originals are missing",
          "details": { "assets": [{ "asset": "a1", "reason": "missing" }, { "asset": "a2", "reason": "link" }] } },
        { "code": "LAYER_UNAVAILABLE", "message": "m", "details": { "items": [{ "item": "c3", "code": "notYet" }] } },
        { "code": "EXPORT_DESTINATION", "message": "the destination exists", "details": { "reason": "exists" } },
    ]);
    assert_eq!(
        refusal_lines(&refusals),
        [
            "ORIGINALS_MISSING a1 (missing)",
            "ORIGINALS_MISSING a2 (link)",
            "LAYER_UNAVAILABLE c3 (notYet)",
            "EXPORT_DESTINATION: the destination exists",
        ]
    );
}

#[test]
fn a_check_with_refusals_fails_with_the_first_code() {
    let answer = json!({ "preflight": { "refusals": [
        { "code": "ORIGINALS_MISSING", "message": "missing", "details": { "assets": [{ "asset": "a1", "reason": "missing" }] }, "fix": "relink a1" },
        { "code": "CAPTIONS_UNMEASURED", "message": "m", "details": { "items": ["c1"] } },
    ], "warnings": [] }, "picked": { "template": "av1-web", "why": "no template named" } });
    let e = checked(answer).unwrap_err();
    assert_eq!(e.code, "ORIGINALS_MISSING");
    assert_eq!(e.message, "missing (and 1 more)");
    assert_eq!(e.fix.as_deref(), Some("relink a1"));
    assert_eq!(
        e.details["lines"],
        json!([
            "template av1-web: no template named",
            "ORIGINALS_MISSING a1 (missing)",
            "CAPTIONS_UNMEASURED c1"
        ])
    );
    let fine = checked(json!({ "preflight": { "refusals": [], "warnings": [] } })).unwrap();
    assert_eq!(fine["lines"], json!([]));
}

#[test]
fn a_refusal_fin_does_not_know_exits_by_the_class_the_server_stamped() {
    // #323 Task 3b: the first refusal's class goes with its code to the exit.
    let answer = |class: Value| {
        json!({ "preflight": { "refusals": [
        { "code": "A_NEWER_REFUSAL", "message": "m", "details": {}, "class": class },
    ], "warnings": [] } })
    };
    let e = checked(answer(json!("unavailable"))).unwrap_err();
    assert_eq!(e.class.as_deref(), Some("unavailable"));
    assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 5);
    let e = checked(answer(Value::Null)).unwrap_err();
    assert_eq!(
        (e.class.as_deref(), crate::output::exit_code(&e.code, None)),
        (None, 6)
    );
}

#[test]
fn the_report_as_lines() {
    let report = json!({
        "file": { "external": false, "path": "workspace/shared/exports/tl1-av1-web.mp4" },
        "bytes": 1200, "frames": 15, "duration": "1/2", "rate": "30", "size": { "width": 160, "height": 90 },
        "template": { "name": "av1-web", "version": 1 }, "purpose": "export",
        "video": { "codec": "av1", "profile": "main", "encoder": "svt-av1", "class": "software", "hw": false, "bitrate": 2_000_000 },
        "audio": { "codec": "opus", "encoder": "libopus", "rate": 48000, "channels": 2, "bitrate": 160_000,
                   "loudness": { "before": { "integrated": -20.04 }, "after": { "integrated": -14.0 }, "gainDb": 6.04, "limited": true } },
        "verify": { "frames": 15, "samples": 24000, "first": { "psnr": 45.12, "ssim": 0.99 }, "last": { "psnr": null, "ssim": 1.0 }, "loudnessLu": 0.031 },
        "fellBack": [{ "from": "videotoolbox", "to": "svt-av1", "code": "ENCODER_HUNG" }],
        "warnings": [{ "code": "EXPORT_ASPECT_FIT", "message": "bars added" }],
    });
    assert_eq!(
        report_lines(&report),
        [
            "file workspace/shared/exports/tl1-av1-web.mp4 (1200 bytes, 15 frames, 1/2 s at 30 fps, 160x90)",
            "template av1-web v1; export",
            "video av1 main by svt-av1 (software) at 2000 kb/s",
            "audio opus by libopus at 160 kb/s, 48000 Hz, 2 ch; loudness -20.0 → -14.0 LUFS (gain 6.0 dB, limited)",
            "verified 15 frames, 24000 samples; first frame 45.1 dB / SSIM 0.99, last ? dB / SSIM 1.0; loudness off by 0.03 LU",
            "fell back from videotoolbox to svt-av1 (ENCODER_HUNG)",
            "warning EXPORT_ASPECT_FIT: bars added",
        ]
    );
}

#[test]
fn templates_say_whether_they_are_supported_here() {
    let answer = json!({ "templates": [
        { "name": "social-9x16-1080p", "title": "Social 9:16", "templateVersion": 1, "videoCodec": "h264", "audioCodec": "aac",
          "supported": false, "note": "needs the codec plugin; try av1-web" },
        { "name": "@acme/pack:reel", "title": "Reel", "templateVersion": 2, "videoCodec": "av1", "audioCodec": "opus",
          "pack": { "id": "@acme/pack", "version": "1.0.0" }, "supported": true },
    ] });
    assert_eq!(
        template_lines(&answer),
        [
            "social-9x16-1080p v1 (Social 9:16): h264/aac; not supported here: needs the codec plugin; try av1-web",
            "@acme/pack:reel v2 (Reel): av1/opus, from @acme/pack 1.0.0; supported here",
        ]
    );
}

#[test]
fn templates_show_a_software_encoder() {
    // 6E Task 32: a template that forces a software encoder says so; `auto` says nothing.
    let answer = json!({ "templates": [
        { "name": "@acme/pack:same", "title": "Same everywhere", "templateVersion": 1, "videoCodec": "av1", "audioCodec": "opus",
          "encoder": "software", "pack": { "id": "@acme/pack", "version": "1.0.0" }, "supported": true },
        { "name": "av1-web", "title": "AV1 web", "templateVersion": 1, "videoCodec": "av1", "audioCodec": "opus", "supported": true },
    ] });
    assert_eq!(
        template_lines(&answer),
        [
            "@acme/pack:same v1 (Same everywhere): av1/opus, software encoder, from @acme/pack 1.0.0; supported here",
            "av1-web v1 (AV1 web): av1/opus; supported here",
        ]
    );
}
