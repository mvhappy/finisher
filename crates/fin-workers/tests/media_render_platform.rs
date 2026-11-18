//! H.264 export on Windows 11, the preflight half (6E plan Task 21): an N edition without the
//! Media Feature Pack (Media Foundation hidden by the test hook) answers a capability report
//! with no H.264 or AAC encoder, so the export's encoder choice refuses an H.264 template with
//! `EXPORT_TEMPLATE_UNSUPPORTED` and the `mediaFeaturePack` fix. The export rows themselves (T5
//! through Microsoft's MFT, A1 and the AAC priming) are in `media_render_t5.rs` and
//! `media_render_a1.rs`.

#![cfg(windows)]

use fin_media::export::choose::{self, CapsView, Os};
use fin_media::export::template::find;
use fin_media::jobs::{MediaCapabilities, WorkerInfo, WorkerSandbox};

fn answer(r: &fin_codecs::probe::Report) -> MediaCapabilities {
    MediaCapabilities {
        codecs: r.codecs.clone(),
        audio: r.audio.clone(),
        encoders: r.encoders.clone(),
        excluded: r.excluded.clone(),
        dropped: r.dropped.clone(),
        provisional: r.provisional,
        gpu: None,
        worker: WorkerInfo {
            version: "test".into(),
            render_version: fin_media::RENDER_VERSION,
            sandbox: WorkerSandbox::None,
            shader_digest: None,
            quality_check: None,
        },
    }
}

#[test]
fn n_edition_refused_with_feature_pack_fix() {
    // This machine's own answer exports H.264 through Microsoft's MFT and AAC through Media
    // Foundation.
    let caps = answer(&fin_codecs::probe::capabilities());
    let social = find("social-9x16-1080p").unwrap();
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::Windows).unwrap();
    assert_eq!(e.video.candidates[0].backend, "mf-ms");
    assert_eq!(e.audio.candidates[0].backend, "mediafoundation");
    // The same machine as an N edition: refused, with the Media Feature Pack as the fix.
    fin_codecs::mf::testing::hide_media_foundation(true);
    let caps = answer(&fin_codecs::probe::capabilities());
    fin_codecs::mf::testing::hide_media_foundation(false);
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::Windows).unwrap_err();
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{e:?}");
    let missing = e.details["missing"].as_array().unwrap();
    let h264 = missing
        .iter()
        .find(|m| m["codec"] == "h264")
        .expect("H.264 missing");
    assert!(
        h264["guidance"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "mediaFeaturePack"),
        "{e:?}"
    );
    assert!(
        e.fix
            .as_deref()
            .unwrap_or("")
            .contains("Media Feature Pack"),
        "{e:?}"
    );
    // AAC too: the N edition's answer lists no AAC encoder, with the same guidance.
    let aac = missing
        .iter()
        .find(|m| m["codec"] == "aac")
        .expect("AAC missing");
    assert_eq!(aac["reason"], "noEncoder", "{e:?}");
    assert!(
        (aac["guidance"].as_array().unwrap().iter()).any(|g| g == "mediaFeaturePack"),
        "{e:?}"
    );
}
