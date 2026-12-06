//! The `codec` profile for encoders (plan 8H Task 30; media §13.5): every built-in encoder
//! passes it (the CI job), a conforming plugin encoder passes it through its helper, and each
//! check fails the fixture encoder that breaks it (`codec_encode_profile/fakes.rs`).

#[allow(
    dead_code,
    reason = "the decoder profile's fixtures; only its decoder adapter is used"
)]
#[path = "codec_profile/builtin.rs"]
mod builtin;
#[path = "codec_encode_profile/encoders.rs"]
mod encoders;
#[path = "codec_encode_profile/fakes.rs"]
mod fakes;

use std::path::Path;

use fin_codec_echo::Echo;
use fin_media::Size;
use fin_media::backend::VendorClass;
use fin_plugin_api::manifest::CodecBackendContribution;
use fin_plugin_sdk::codec::CodecHelper;
use fin_plugin_test::Finding;
use fin_plugin_test::profiles::codec::encode::{EncodeDeclared, T5_PSNR, check_encoder, t5_of};
use fin_plugin_test::profiles::codec::fixtures::{FRAMES, GOP, HEIGHT, WIDTH, picture};
use fin_plugin_test::profiles::codec::process::{self, PluginSubject};
use fin_plugin_test::profiles::codec::{Declared, Outcome, run_backends};
use fin_plugin_test::{Options, Profile};
use serde_json::json;

use fakes::{Faults, Rawd, declared};

fn rawd(faults: Faults) -> Outcome {
    check_encoder(&mut Rawd { faults }, &declared())
}

fn of<'a>(out: &'a Outcome, check: &str) -> Vec<&'a Finding> {
    out.findings.iter().filter(|f| f.check == check).collect()
}

fn assert_clean(out: &Outcome) {
    assert!(out.findings.is_empty(), "{:#?}", out.findings);
    assert_eq!(out.encoded, vec!["rawd-320x180"], "{out:?}");
}

fn echo_entry() -> CodecBackendContribution {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/codec-echo/finisher-plugin.json")).unwrap();
    serde_json::from_value(manifest["contributes"]["codecBackends"][0].clone()).unwrap()
}

fn echo() -> process::Launch {
    process::in_process(|| CodecHelper::new(fin_codec_echo::HELPER_ID, Echo))
}

/// Whether a gap in `class`'s coverage (it does not open, or has no decoder for its round trip)
/// fails: always for our software encoder; for the OS's under `FIN_REQUIRE_PLATFORM_CODECS=1`
/// (a reference host; ci.yml's hosted runners set 0 and get a notice); for a GPU vendor's MFT
/// under `FIN_REQUIRE_HW_ENCODER=1` (#493: a listed hardware MFT may not open outside an
/// interactive session, as `fin-codecs`' `mf_encode.rs` accepts).
fn required(class: VendorClass) -> (bool, &'static str) {
    let on = |k: &str| std::env::var(k).as_deref() == Ok("1");
    match class {
        VendorClass::Software => (true, "our software encoder"),
        VendorClass::Gpu => (on("FIN_REQUIRE_HW_ENCODER"), "FIN_REQUIRE_HW_ENCODER"),
        _ => (
            on("FIN_REQUIRE_PLATFORM_CODECS"),
            "FIN_REQUIRE_PLATFORM_CODECS",
        ),
    }
}

/// Every built-in encoder of AV1, H.264 and HEVC this machine lists, through every check; a gap
/// in coverage is a failure or a notice by [`required`]. SVT-AV1 must open and round-trip
/// everywhere, and under `FIN_REQUIRE_PLATFORM_CODECS=1` the OS's encoders must have run (not
/// left out of the probe or listing no codec): VideoToolbox's H.264 and HEVC on macOS, Media
/// Foundation's H.264 on Windows.
#[test]
fn codec_profile_passes_builtin_encoders() {
    let require = std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() == Ok("1");
    let probe = fin_codecs::probe::backends();
    let size = Size::new(WIDTH, HEIGHT);
    let mut tested = Vec::new();
    for backend in probe.encoders() {
        let name = backend.entry().name;
        let (must, flag) = required(backend.entry().class);
        for codec in encoders::CODECS {
            if !backend.encodes(codec.0, None) {
                continue;
            }
            let mut subject =
                encoders::BuiltinEncoder::new(backend.clone(), codec, probe.decoders());
            if let Err(e) = subject.opens(size) {
                let what = format!("{name} lists {} and does not open it", codec.1);
                assert!(!must, "{what} ({flag}): {e:?}");
                println!("notice: {what} ({flag} not set): {e}");
                continue;
            }
            let declared = subject.declared();
            let out = check_encoder(&mut subject, &declared);
            assert!(
                out.findings.is_empty(),
                "{name} {}: {:#?}",
                codec.1,
                out.findings
            );
            assert_eq!(out.encoded.len(), 1, "{name} {}: {out:?}", codec.1);
            if subject.decoded_by.is_empty() {
                let what = format!("{name} {}: no decoder for the round trip", codec.1);
                assert!(!must, "{what} ({flag}): {:?}", out.skipped);
                println!("notice: {what} ({flag} not set): {:?}", out.skipped);
            } else {
                assert!(out.skipped.is_empty(), "{name}: {:?}", out.skipped);
            }
            println!(
                "{name}: passed on {:?}, decoded by {:?}",
                out.encoded, subject.decoded_by
            );
            tested.push((name, codec.1));
        }
    }
    assert!(
        tested.contains(&("svt-av1", "av1")),
        "SVT-AV1 was not tested: {tested:?}"
    );
    let os: &[(&str, &str)] = if cfg!(target_os = "macos") {
        &[("videotoolbox", "h264"), ("videotoolbox", "hevc")]
    } else if cfg!(windows) {
        &[("mf-ms", "h264")]
    } else {
        &[]
    };
    for want in os {
        if tested.contains(want) {
            continue;
        }
        let what = format!("the OS encoder {want:?} was not tested (tested: {tested:?})");
        assert!(!require, "{what} (FIN_REQUIRE_PLATFORM_CODECS=1)");
        println!("notice: {what}");
    }
}

#[test]
fn conforming_encoder_passes() {
    assert_clean(&rawd(Faults::default()));
    // Holding frames is fine within the delay it reports.
    let held = Faults {
        hold: true,
        reported_delay: FRAMES,
        ..Faults::default()
    };
    assert_clean(&rawd(held));
}

#[test]
fn encode_round_trip_within_t5() {
    // A small loss passes: luma exact, chroma one level off (about 53 dB).
    assert_clean(&rawd(Faults {
        chroma_offset: 1,
        ..Faults::default()
    }));
    // Twelve levels off in chroma is about 31 dB: not T5, though every id still reads.
    let out = rawd(Faults {
        chroma_offset: 12,
        ..Faults::default()
    });
    let rt = of(&out, "roundTrip");
    assert_eq!(rt.len(), 1, "{:#?}", out.findings);
    assert_eq!(rt[0].code, "CODEC_ROUND_TRIP_T5");
    let worst = &rt[0].details["worst"][0];
    assert!(worst["psnr"].as_f64().unwrap() < T5_PSNR, "{worst}");
    assert_eq!(out.findings.len(), 1, "{:#?}", out.findings);
    // The measure itself: an exact frame is infinite PSNR and SSIM 1.
    let p = picture(3, WIDTH, HEIGHT);
    let (psnr, ssim) = t5_of(Size::new(WIDTH, HEIGHT), &p, &p).unwrap();
    assert!(
        psnr.is_infinite() && (ssim - 1.0).abs() < 1e-9,
        "{psnr} {ssim}"
    );
    assert!(t5_of(Size::new(WIDTH, HEIGHT), &p, &p[1..]).is_none());
}

#[test]
fn encode_frame_count_exact() {
    for (faults, what) in [
        (
            Faults {
                repeat: Some(7),
                ..Faults::default()
            },
            "repeated",
        ),
        (
            Faults {
                hold: true,
                reported_delay: FRAMES,
                lose_held: true,
                ..Faults::default()
            },
            "missing",
        ),
    ] {
        let out = rawd(faults);
        let count = of(&out, "count");
        assert!(!count.is_empty(), "{faults:?}: {:#?}", out.findings);
        assert!(
            count.iter().all(|f| f.code == "CODEC_FRAME_COUNT"),
            "{count:#?}"
        );
        let listed = count[0].details[what].as_array().unwrap();
        assert!(!listed.is_empty(), "{what}: {count:#?}");
    }
    // Holding frames past the delay it reports is untruthful.
    let out = rawd(Faults {
        hold: true,
        reported_delay: 2,
        ..Faults::default()
    });
    let caps = of(&out, "caps");
    assert_eq!(caps.len(), 1, "{:#?}", out.findings);
    assert_eq!(caps[0].details["held"], json!(FRAMES));
    // A stream that says it ended before the flush.
    let out = rawd(Faults {
        early_end: true,
        ..Faults::default()
    });
    let count = of(&out, "count");
    assert_eq!(count.len(), 1, "{:#?}", out.findings);
    assert!(count[0].message.contains("before the flush"), "{count:#?}");
}

#[test]
fn dropped_frame_fails() {
    let out = rawd(Faults {
        drop: Some(5),
        ..Faults::default()
    });
    let count = of(&out, "count");
    assert!(!count.is_empty(), "{:#?}", out.findings);
    assert_eq!(count[0].code, "CODEC_FRAME_COUNT");
    assert_eq!(count[0].details["missing"], json!([5]));
    assert_eq!(count[0].details["packets"], json!(FRAMES - 1));
    // The round trip sees it too: one frame short, the later ones off their ids.
    assert!(
        count
            .iter()
            .any(|f| f.details["decoded"] == json!(FRAMES - 1)),
        "{count:#?}"
    );
}

#[test]
fn encode_requested_gop_kept() {
    let out = rawd(Faults::default());
    assert!(of(&out, "gop").is_empty(), "{:#?}", out.findings);
    assert_eq!(GOP, 4);
    // The echo encoder through its helper keeps `config.gop` too.
    let out = run_backends(&[echo_entry()], &mut echo);
    assert!(of(&out, "gop").is_empty(), "{:#?}", out.findings);
}

#[test]
fn wrong_gop_fails() {
    // Key frames every 5 frames, honestly flagged.
    let out = rawd(Faults {
        gop: Some(5),
        ..Faults::default()
    });
    let gop = of(&out, "gop");
    assert!(!gop.is_empty(), "{:#?}", out.findings);
    assert!(gop.iter().all(|f| f.code == "CODEC_GOP_NOT_KEPT"));
    assert_eq!(gop[0].details["flagged"], json!([0, 5, 10]));
    assert_eq!(gop[0].details["bitstream"], json!([0, 5, 10]));
    // Key frames every 6 flagged every 4: the bitstream and a fresh decoder both see it.
    let out = rawd(Faults {
        gop: Some(6),
        flag_gop: Some(4),
        ..Faults::default()
    });
    let gop = of(&out, "gop");
    assert_eq!(gop.len(), 2, "{:#?}", out.findings);
    assert_eq!(gop[0].details["flagged"], json!([0, 4, 8]));
    assert_eq!(gop[0].details["bitstream"], json!([0, 6]));
    let frames = gop[1].details["frames"].as_array().unwrap();
    assert!(frames.iter().any(|f| f["frame"] == 4), "{frames:?}");
    assert!(of(&out, "roundTrip").is_empty(), "{:#?}", out.findings);
}

#[test]
fn echo_encoder_passes_through_its_helper() {
    let out = run_backends(&[echo_entry()], &mut echo);
    assert!(out.findings.is_empty(), "{:#?}", out.findings);
    assert_eq!(out.encoded, vec!["echo: hevc-320x180"]);
    assert_eq!(out.fixtures, vec!["echo: hevc-320x180"]);
    // Its own decoder is the round trip's reference: nothing about the round trip skipped.
    assert!(
        !out.skipped.iter().any(|s| s.contains("round trip")),
        "{:?}",
        out.skipped
    );
}

#[test]
fn encoder_without_decoder_skips_round_trip() {
    let mut entry = echo_entry();
    entry.decode.clear();
    entry.seek_cost = None;
    let mut subject = PluginSubject::new(echo(), process::Options::default());
    let out = check_encoder(&mut subject, &EncodeDeclared::of(&entry));
    assert!(out.findings.is_empty(), "{:#?}", out.findings);
    assert_eq!(out.encoded, vec!["hevc-320x180"]);
    assert!(
        out.skipped.iter().any(|s| s.contains("round trip")),
        "{:?}",
        out.skipped
    );
    // Given its decoder, the same subject round-trips.
    let mut subject = PluginSubject::new(echo(), process::Options::default())
        .with_decoder(Declared::of(&echo_entry()));
    let out = check_encoder(&mut subject, &EncodeDeclared::of(&entry));
    assert!(out.findings.is_empty() && out.skipped.is_empty(), "{out:?}");
}

/// The real executable through `fin_plugin_test::run`: its encoder is checked beside its
/// decoder.
#[test]
fn codec_profile_runs_the_plugin_encoder_executable() {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap().parent().unwrap();
    let mut cargo = std::process::Command::new(env!("CARGO"));
    cargo.args(["build", "-p", "fin-codec-echo", "--bin", "codec-echo"]);
    if !cfg!(debug_assertions) {
        cargo.arg("--release");
    }
    assert!(cargo.status().unwrap().success(), "build codec-echo");
    let bin = dir.join(format!("codec-echo{}", std::env::consts::EXE_SUFFIX));
    let opts = Options {
        profile: Profile::Codec,
        exec: Some(bin),
        ..Options::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/codec-echo"))
    };
    let report = fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(report.ok, "{:#?}", report.findings);
    assert_eq!(report.fixture["encoded"], json!(["echo: hevc-320x180"]));
}
