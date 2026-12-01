//! The export fails closed on hardware (OD4, #544): from the job the host starts (`params` and
//! `extra`, as `prepare` hands them over) to the session `render_encode::open` gives, with
//! `fin-codecs`' fakes standing in for a Windows host whose hardware H.264 MFT (`mf-hw`) opens.
//! An export or a QA render opens it only when the plan lists it as qualified under this
//! machine's `envId`; never unlisted, never under another environment, never for a `software`
//! template.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fin_codecs::testing::fake::FakeEncoderBackend;
use fin_codecs::{DecoderBackend, EncoderBackend, EncoderSession, ProbeResult};
use fin_core::Rational;
use fin_jobs::StartJob;
use fin_media::export::template::fixture;
use fin_media::jobs::QUALITY_CHECK_VERSION;
use fin_media::{Size, VideoCodec};
use serde_json::{Value, json};

use super::{export_encoders, params};
use crate::media::render_encode;

/// A host whose hardware MFT opens, listed first as the registry lists it, then Microsoft's.
struct Host {
    hw: Arc<FakeEncoderBackend>,
    ms: Arc<FakeEncoderBackend>,
    caps: ProbeResult,
}

fn host() -> Host {
    let hw = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let encoders: Vec<Arc<dyn EncoderBackend>> = vec![hw.clone(), ms.clone()];
    let caps = ProbeResult::new(Vec::<Arc<dyn DecoderBackend>>::new(), encoders);
    Host { hw, ms, caps }
}

/// The `media.render` job the host starts: `purpose` with the H.264 template, `software`
/// forcing software encoders, and `extra` as `prepare` hands it over.
fn start(purpose: &str, software: bool, extra: Option<Value>) -> StartJob {
    let mut template = serde_json::to_value(fixture("social-9x16-1080p").unwrap()).unwrap();
    if software {
        template["video"]["encoder"] = json!("software");
    }
    StartJob {
        id: "j".into(),
        kind: "media.render".into(),
        kind_version: 1,
        params: json!({
            "projectId": "p1",
            "branch": "main",
            "rev": 1,
            "factsDigest": "0".repeat(64),
            "timeline": "tl1",
            "from": "0",
            "to": "1",
            "template": template,
            "purpose": purpose,
            "outName": "export.mp4",
        }),
        checkpoint: None,
        attempt: 1,
        extra,
    }
}

/// `mf-hw`'s row as the host's chooser hands it, kept under `env`.
fn qualified(env: &str) -> Value {
    json!([{
        "backend": "mf-hw",
        "codec": "h264",
        "checkVersion": QUALITY_CHECK_VERSION,
        "envId": env,
        "psnr": 50.4,
        "ssim": 0.997,
    }])
}

/// This machine's `envId` for an encoder bound to no adapter (the fakes are not), as the worker
/// reads it: `None` on Windows (#392), where the qualified case cannot hold for a fake.
fn here() -> Option<String> {
    fin_codecs::quality_env(None)
}

/// The session the worker opens for `job` on `host`, with the worker's own environment.
fn open(job: &StartJob, host: &Host) -> Result<EncoderSession, fin_core::CoreError> {
    let p = params(job).unwrap();
    let allowed = export_encoders(&p, &host.caps, &fin_codecs::quality_env)?;
    let cfg = render_encode::export_config(
        &p.template,
        Size::new(64, 64),
        Rational::from_int(30),
        p.purpose,
    )?;
    render_encode::open(&cfg, &allowed)
}

fn name(s: Result<EncoderSession, fin_core::CoreError>) -> &'static str {
    s.unwrap().entry().name
}

#[test]
fn unqualified_hardware_never_encodes_an_export() {
    for purpose in ["export", "qaRender"] {
        let h = host();
        // No qualification at all (an older host's job: no `extra`), an empty list, and the
        // chooser's software list: Microsoft's MFT every time.
        let empty = json!({ "qualified": [], "software": ["mf-ms"] });
        for extra in [None, Some(json!({})), Some(empty)] {
            assert_eq!(name(open(&start(purpose, false, extra), &h)), "mf-ms");
        }
        // A host that wrongly names the GPU vendor's MFT as software: still hardware.
        let named = json!({ "qualified": [], "software": ["mf-hw", "mf-ms"] });
        assert_eq!(name(open(&start(purpose, false, Some(named)), &h)), "mf-ms");
        // Qualified under another environment (a driver or OS update since): refused.
        let other = json!({ "qualified": qualified("another machine") });
        let e = open(&start(purpose, false, Some(other)), &h).err().unwrap();
        assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
        assert_eq!(
            (e.details["reason"].as_str(), e.details["stale"].as_str()),
            (Some("encoderQuality"), Some("environment"))
        );
        assert_eq!(
            h.hw.opened.load(Ordering::SeqCst),
            0,
            "{purpose}: never opened"
        );
        assert_eq!(h.ms.opened.load(Ordering::SeqCst), 4, "{purpose}");
        // Nothing but unqualified hardware: no encoder, rather than the hardware one.
        let only: Vec<Arc<dyn EncoderBackend>> = vec![h.hw.clone()];
        let bare = Host {
            caps: ProbeResult::new(Vec::<Arc<dyn DecoderBackend>>::new(), only),
            ..host()
        };
        let e = open(&start(purpose, false, None), &bare).err().unwrap();
        assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
        assert_eq!(
            h.hw.opened.load(Ordering::SeqCst),
            0,
            "{purpose}: never opened"
        );
    }
}

#[test]
fn qualified_hardware_may_encode_unless_the_template_says_software() {
    let Some(env) = here() else {
        eprintln!("notice: no envId for an unbound encoder here (#392); skipped");
        return;
    };
    for purpose in ["export", "qaRender"] {
        let h = host();
        let extra = json!({ "qualified": qualified(&env), "software": ["mf-ms"] });
        let s = open(&start(purpose, false, Some(extra.clone())), &h).unwrap();
        assert_eq!((s.entry().name, s.hw()), ("mf-hw", true), "{purpose}");
        // `video.encoder: "software"`: the qualified hardware is not opened.
        assert_eq!(name(open(&start(purpose, true, Some(extra)), &h)), "mf-ms");
        assert_eq!(h.hw.opened.load(Ordering::SeqCst), 1, "{purpose}");
    }
}

/// 6E Task 35 (re-check of 7a44c1154, finding 3, as the switch now reads): the worker holds
/// back what the export choice holds back (`fin_media::export::choose::EXPORT_HELD_BACK`, the
/// one switch), which is nothing since the mux writes the level a stream fits, so a plan that
/// qualifies Microsoft's AVC DX12 encoder opens it for an export and a QA render; one qualified
/// under another machine is refused as any other is. The switch itself still holds back what it
/// names (`render_encoders::qualified_holding`): such an encoder is never kept nor its row checked.
#[test]
fn dx12_is_an_export_encoder_again() {
    assert!(fin_media::export::choose::EXPORT_HELD_BACK.is_empty());
    let Some(env) = here() else {
        eprintln!("notice: no envId for an unbound encoder here (#392); skipped");
        return;
    };
    let dx12 = FakeEncoderBackend::new("mf-dx12", true, &[VideoCodec::H264]).arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let encoders: Vec<Arc<dyn EncoderBackend>> = vec![dx12.clone(), ms.clone()];
    let h = Host {
        hw: dx12.clone(),
        ms,
        caps: ProbeResult::new(Vec::<Arc<dyn DecoderBackend>>::new(), encoders),
    };
    let mut row = qualified(&env);
    row[0]["backend"] = json!("mf-dx12");
    let mut stale = row.clone();
    stale[0]["envId"] = json!("another machine");
    for purpose in ["export", "qaRender"] {
        let extra = json!({ "qualified": &row, "software": ["mf-ms"] });
        assert_eq!(
            name(open(&start(purpose, false, Some(extra)), &h)),
            "mf-dx12"
        );
        let extra = json!({ "qualified": &stale, "software": ["mf-ms"] });
        let e = open(&start(purpose, false, Some(extra)), &h).err().unwrap();
        assert_eq!(e.code, "PLAN_MISMATCH", "{purpose}: {e:?}");
    }
    assert_eq!(dx12.opened.load(Ordering::SeqCst), 2);
    // The switch, naming it: never kept, its stale row never checked.
    let software = ["mf-ms".to_string()];
    for rows in [&row, &stale] {
        let q: Vec<fin_media::jobs::QualifiedEncoder> =
            serde_json::from_value(rows.clone()).unwrap();
        let plan = crate::media::render_encoders::Plan {
            qualified: &q,
            software: Some(&software),
            software_only: false,
        };
        let env = &fin_codecs::quality_env;
        let kept = crate::media::render_encoders::qualified_holding(
            &h.caps,
            VideoCodec::H264,
            &plan,
            env,
            &["mf-dx12"],
        )
        .unwrap();
        let names: Vec<_> = kept.encoders().iter().map(|e| e.entry().name).collect();
        assert_eq!(names, vec!["mf-ms"]);
    }
}
