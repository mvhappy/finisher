//! The `codec` profile for decoders (plan 8H Task 29; media §13.5): every built-in decoder
//! passes it (the CI job), a conforming plugin backend passes it through its helper, and each
//! check fails the fixture backend that breaks it (`codec_profile/fakes.rs`).

#[path = "codec_profile/builtin.rs"]
mod builtin;
#[path = "codec_profile/fakes.rs"]
mod fakes;

use std::time::{Duration, Instant};

use fin_codec_echo::Echo;
use fin_media::backend::VendorClass;
use fin_plugin_api::manifest::{CodecBackendContribution, SeekCost};
use fin_plugin_sdk::codec::CodecHelper;
use fin_plugin_test::Finding;
use fin_plugin_test::Profile;
use fin_plugin_test::profiles::codec::process::{self, PluginSubject};
use fin_plugin_test::profiles::codec::{Outcome, check, run_backends};

use fakes::{Faults, PastSlot, Raw, declared, raw_set};

/// The raw decoder with `faults`, declaring `bit_exact` and `seek`, over the raw fixture.
fn raw(faults: Faults, bit_exact: bool, seek: SeekCost) -> Outcome {
    let mut subject = Raw {
        faults,
        declared_bit_exact: bit_exact,
    };
    check(&mut subject, &declared(bit_exact, seek), &raw_set())
}

fn of<'a>(out: &'a Outcome, check: &str) -> Vec<&'a Finding> {
    out.findings.iter().filter(|f| f.check == check).collect()
}

fn assert_clean(out: &Outcome) {
    assert!(out.findings.is_empty(), "{:#?}", out.findings);
    assert!(!out.fixtures.is_empty(), "nothing was decoded: {out:?}");
}

/// The echo fixture's manifest entry.
fn echo_entry() -> CodecBackendContribution {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/codec-echo/finisher-plugin.json")).unwrap();
    serde_json::from_value(manifest["contributes"]["codecBackends"][0].clone()).unwrap()
}

fn echo() -> process::Launch {
    process::in_process(|| CodecHelper::new(fin_codec_echo::HELPER_ID, Echo))
}

fn helper_run(entry: CodecBackendContribution, launch: fn() -> process::Launch) -> Outcome {
    run_backends(&[entry], &mut || launch())
}

#[test]
fn codec_profile_passes_builtin_decoders() {
    let require = std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() == Ok("1");
    let mut sources = vec![builtin::av1()];
    sources.extend(builtin::vp9());
    let fixtures: Vec<_> = sources.iter().map(|s| s.fixture.clone()).collect();
    let probe = fin_codecs::probe::backends();
    let mut tested = Vec::new();
    for backend in probe.decoders() {
        let name = backend.entry().name;
        let mut subject = builtin::Builtin::new(backend.clone(), true);
        let mine: Vec<_> = sources
            .iter()
            .filter(|s| subject.add(&s.track, &s.fixture))
            .map(|s| s.fixture.clone())
            .collect();
        if mine.is_empty() {
            println!("{name}: decodes none of the fixtures; skipped");
            continue;
        }
        let declared = subject.declared(&fixtures);
        let out = check(&mut subject, &declared, &mine);
        let software = backend.entry().class == VendorClass::Software;
        if !out.findings.is_empty() && !software && !require {
            // Hosted runners lack the OS's codecs (FIN_REQUIRE_PLATFORM_CODECS=0, ci.yml).
            println!(
                "notice: {name} (platform) failed the codec profile: {:#?}",
                out.findings
            );
            continue;
        }
        assert!(out.findings.is_empty(), "{name}: {:#?}", out.findings);
        println!(
            "{name}: passed on {:?}; skipped {:?}",
            out.fixtures, out.skipped
        );
        tested.push(name);
    }
    assert!(
        tested.contains(&"dav1d"),
        "dav1d was not tested: {tested:?}"
    );
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    assert!(
        tested.contains(&"libvpx"),
        "libvpx was not tested: {tested:?}"
    );
}

#[test]
fn echo_plugin_passes_through_its_helper() {
    let out = helper_run(echo_entry(), echo);
    assert_clean(&out);
    // Its declared HEVC decoder is fixtured with its own encoder; T3 has no reference here.
    assert_eq!(out.fixtures, vec!["echo: hevc-320x180"]);
    assert!(
        out.skipped.iter().any(|s| s.contains("T3")),
        "{:?}",
        out.skipped
    );
}

#[test]
fn conforming_raw_backend_passes() {
    for seek in [SeekCost::Frame, SeekCost::Keyframe, SeekCost::Stream] {
        assert_clean(&raw(Faults::default(), true, seek));
    }
    // Holding packets is fine within the delay it reports.
    let held = Faults {
        hold: 2,
        reported_delay: 2,
        ..Faults::default()
    };
    assert_clean(&raw(held, true, SeekCost::Keyframe));
}

#[test]
fn decode_frame_ids_exact() {
    let swap = Faults {
        swap: true,
        ..Faults::default()
    };
    let out = raw(swap, false, SeekCost::Frame);
    let ids = of(&out, "ids");
    assert_eq!(ids.len(), 1, "{:#?}", out.findings);
    assert_eq!(ids[0].code, "CODEC_FRAME_ID");
    let wrong = ids[0].details["wrong"].as_array().unwrap();
    assert_eq!(wrong.len(), 2, "{ids:#?}");
    assert_eq!(
        (wrong[0]["pts"].as_i64(), wrong[0]["id"].as_u64()),
        (Some(2), Some(3))
    );
}

#[test]
fn bit_exact_claim_checked_at_t3() {
    let perturb = Faults {
        perturb: true,
        ..Faults::default()
    };
    // Claimed: every frame differs from the reference by one sample, and the ids still read.
    let out = raw(perturb, true, SeekCost::Frame);
    let t3 = of(&out, "bitExact");
    assert!(!t3.is_empty(), "{:#?}", out.findings);
    assert!(t3.iter().all(|f| f.code == "CODEC_NOT_BIT_EXACT"));
    assert!(of(&out, "ids").is_empty(), "{:#?}", out.findings);
    // Not claimed: the same frames pass.
    assert_clean(&raw(perturb, false, SeekCost::Frame));
}

#[test]
fn seek_within_declared_cost() {
    // A decoder that needs the whole stream passes when it declares so.
    let from_start = Faults {
        from_start: true,
        ..Faults::default()
    };
    assert_clean(&raw(from_start, true, SeekCost::Stream));
    // A decoder whose frames stand alone passes at every cost.
    assert_clean(&raw(Faults::default(), true, SeekCost::Frame));
}

#[test]
fn seek_over_cost_fails() {
    let from_start = Faults {
        from_start: true,
        ..Faults::default()
    };
    for cost in [SeekCost::Keyframe, SeekCost::Frame] {
        let out = raw(from_start, true, cost);
        let seek = of(&out, "seek");
        assert_eq!(seek.len(), 1, "{cost:?}: {:#?}", out.findings);
        assert_eq!(seek[0].code, "CODEC_SEEK_OVER_COST");
        // Frame 0 decodes from where any cost starts; frame 5 does not.
        let frames = seek[0].details["frames"].as_array().unwrap();
        assert!(frames.iter().any(|f| f["frame"] == 5), "{frames:?}");
        assert!(of(&out, "ids").is_empty());
    }
}

#[test]
fn untruthful_caps_fail() {
    let cases = [
        // It declares the stream and does not open it.
        Faults {
            refuse_open: true,
            ..Faults::default()
        },
        // Its session says it is not bit-exact; its manifest says it is.
        Faults {
            report_bit_exact: Some(false),
            ..Faults::default()
        },
        // It holds two packets and reports no delay.
        Faults {
            hold: 2,
            reported_delay: 0,
            ..Faults::default()
        },
    ];
    for faults in cases {
        let out = raw(faults, true, SeekCost::Keyframe);
        let caps = of(&out, "caps");
        assert!(!caps.is_empty(), "{faults:?}: {:#?}", out.findings);
        assert!(
            caps.iter().all(|f| f.code == "CODEC_CAPS_UNTRUTHFUL"),
            "{caps:#?}"
        );
    }
}

#[test]
fn truncated_input_typed_error() {
    // A typed `DECODE_FAILED` for a cut packet is survival.
    assert_clean(&raw(Faults::default(), true, SeekCost::Frame));
    let panics = Faults {
        panic_on_short: true,
        ..Faults::default()
    };
    let out = raw(panics, true, SeekCost::Frame);
    let robust = of(&out, "robust");
    assert_eq!(robust.len(), 1, "{:#?}", out.findings);
    assert_eq!(robust[0].code, "WORKER_CRASHED");
    assert!(
        robust[0]
            .command
            .as_deref()
            .unwrap()
            .ends_with("/truncated")
    );
    // The plugin path: the echo backend answers a cut packet with a typed error too.
    assert!(of(&helper_run(echo_entry(), echo), "robust").is_empty());
}

#[test]
fn corrupt_input_typed_error() {
    let panics = Faults {
        panic_on_noise: true,
        ..Faults::default()
    };
    let out = raw(panics, true, SeekCost::Frame);
    let robust = of(&out, "robust");
    assert_eq!(robust.len(), 1, "{:#?}", out.findings);
    assert_eq!(robust[0].code, "WORKER_CRASHED");
    assert!(robust[0].command.as_deref().unwrap().ends_with("/corrupt"));
}

#[test]
fn ring_rule_breach_fails() {
    let mut subject = PluginSubject::new(
        process::in_process(|| PastSlot),
        process::Options::default(),
    );
    let set = raw_set();
    let out = check(&mut subject, &declared(true, SeekCost::Frame), &set);
    let ring = of(&out, "ring");
    assert!(!ring.is_empty(), "{:#?}", out.findings);
    assert!(ring.iter().all(|f| f.code == "SHM_REFUSED"), "{ring:#?}");
    // Both the client's read and the audit of the ring saw the slot past its size.
    assert!(
        ring.iter().any(|f| f.details["reason"] == "protocol"),
        "{ring:#?}"
    );
    assert!(
        ring.iter().any(|f| f.message.contains("past its slot")),
        "{ring:#?}"
    );
    // Nothing else is blamed on it as a decode failure.
    assert!(of(&out, "ids").is_empty() && of(&out, "caps").is_empty());
}

#[test]
fn cancel_over_2s_fails() {
    let slow = Faults {
        slow_cancel: Some(Duration::from_millis(2500)),
        ..Faults::default()
    };
    let t = Instant::now();
    let out = raw(slow, true, SeekCost::Frame);
    let cancel = of(&out, "cancel");
    assert_eq!(cancel.len(), 1, "{:#?}", out.findings);
    assert_eq!(cancel[0].code, "JOB_NOT_CANCELLED");
    assert!(out.findings.len() == 1, "{:#?}", out.findings);
    // wall-clock: the profile waits out the slow read, and no longer.
    assert!(t.elapsed() < Duration::from_secs(10));
    // The echo helper answers a cancel at once and stops within 2 s of its shutdown.
    assert!(of(&helper_run(echo_entry(), echo), "cancel").is_empty());
}

#[test]
fn codec_profile_is_available() {
    assert_eq!(Profile::parse("codec").unwrap(), Profile::Codec);
    assert_eq!(Profile::Codec.name(), "codec");
}
