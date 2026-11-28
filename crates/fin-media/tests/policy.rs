//! The encoder policy (plan 6B-1 Decision 2, owner decision 9 and F3) and the backend table.

use fin_core::events::names_media::{BackendClass, MEDIA_BACKENDS, backend_class};
use fin_media::VideoCodec;
use fin_media::backend::{
    BACKENDS, EncodePurpose, PolicyReason, VendorClass, backend, encoder_allowed,
};

const CODECS: [VideoCodec; 7] = [
    VideoCodec::Av1,
    VideoCodec::H264,
    VideoCodec::Hevc,
    VideoCodec::Vp9,
    VideoCodec::Vp8,
    VideoCodec::ProRes,
    VideoCodec::Other,
];

/// Every class × purpose, one outcome per codec of [`CODECS`] in order: `.` allowed,
/// `G` refused `gpuForDistributed`, `H` refused `hevcBuiltIn`.
#[rustfmt::skip]
const TABLE: &[(VendorClass, EncodePurpose, &str)] = &[
    (VendorClass::Os,       EncodePurpose::Export,      "..H...."),
    (VendorClass::Os,       EncodePurpose::QaRender,    "..H...."),
    (VendorClass::Os,       EncodePurpose::Matte,       "..H...."),
    (VendorClass::Os,       EncodePurpose::Proxy,       "..H...."),
    (VendorClass::Os,       EncodePurpose::TestFixture, "......."),
    (VendorClass::Os,       EncodePurpose::Qualify,     "..H...."),
    (VendorClass::Software, EncodePurpose::Export,      "..H...."),
    (VendorClass::Software, EncodePurpose::QaRender,    "..H...."),
    (VendorClass::Software, EncodePurpose::Matte,       "..H...."),
    (VendorClass::Software, EncodePurpose::Proxy,       "..H...."),
    (VendorClass::Software, EncodePurpose::TestFixture, "......."),
    (VendorClass::Software, EncodePurpose::Qualify,     "..H...."),
    (VendorClass::Plugin,   EncodePurpose::Export,      "......."),
    (VendorClass::Plugin,   EncodePurpose::QaRender,    "......."),
    (VendorClass::Plugin,   EncodePurpose::Matte,       "......."),
    (VendorClass::Plugin,   EncodePurpose::Proxy,       "......."),
    (VendorClass::Plugin,   EncodePurpose::TestFixture, "......."),
    (VendorClass::Plugin,   EncodePurpose::Qualify,     "......."),
    (VendorClass::Gpu,      EncodePurpose::Export,      "..H...."),
    (VendorClass::Gpu,      EncodePurpose::QaRender,    "..H...."),
    (VendorClass::Gpu,      EncodePurpose::Matte,       "GGGGGGG"),
    (VendorClass::Gpu,      EncodePurpose::Proxy,       "..H...."),
    (VendorClass::Gpu,      EncodePurpose::TestFixture, "......."),
    (VendorClass::Gpu,      EncodePurpose::Qualify,     "..H...."),
];

fn outcome(class: VendorClass, codec: VideoCodec, purpose: EncodePurpose) -> char {
    match encoder_allowed(class, codec, purpose) {
        Ok(()) => '.',
        Err(r) => match r.reason {
            PolicyReason::GpuForDistributed => 'G',
            PolicyReason::HevcBuiltIn => 'H',
        },
    }
}

#[test]
fn policy_matrix() {
    assert_eq!(
        TABLE.len(),
        VendorClass::ALL.len() * EncodePurpose::ALL.len()
    );
    for class in VendorClass::ALL {
        for purpose in EncodePurpose::ALL {
            let want = TABLE
                .iter()
                .find(|(c, p, _)| *c == class && *p == purpose)
                .map(|(_, _, row)| *row)
                .unwrap_or_else(|| panic!("no row for {class:?} {purpose:?}"));
            let got: String = CODECS.iter().map(|&c| outcome(class, c, purpose)).collect();
            assert_eq!(got, want, "{class:?} {purpose:?}");
        }
    }
}

/// OD4 (6E Task 31): a GPU vendor's encoder may take an export or a QA render; whether it does
/// is the export chooser's (a passing quality check on this machine), not the policy's.
#[test]
fn gpu_allowed_for_export_by_policy() {
    for purpose in [EncodePurpose::Export, EncodePurpose::QaRender] {
        assert!(purpose.distributed());
        assert!(encoder_allowed(VendorClass::Gpu, VideoCodec::H264, purpose).is_ok());
        assert!(encoder_allowed(VendorClass::Gpu, VideoCodec::Av1, purpose).is_ok());
    }
    assert!(!EncodePurpose::Proxy.distributed());
    assert!(encoder_allowed(VendorClass::Gpu, VideoCodec::H264, EncodePurpose::Proxy).is_ok());
}

/// OD4 names exports: a matte keeps the old rule.
#[test]
fn matte_still_refuses_gpu() {
    assert!(EncodePurpose::Matte.distributed());
    for codec in CODECS {
        let r = encoder_allowed(VendorClass::Gpu, codec, EncodePurpose::Matte).unwrap_err();
        assert_eq!(r.reason, PolicyReason::GpuForDistributed);
    }
}

/// HEVC stays the codec plugin's for an export whatever the class (owner decision 9).
#[test]
fn hevc_still_refused() {
    for purpose in [EncodePurpose::Export, EncodePurpose::QaRender] {
        for class in [VendorClass::Gpu, VendorClass::Os, VendorClass::Software] {
            let r = encoder_allowed(class, VideoCodec::Hevc, purpose).unwrap_err();
            assert_eq!(r.reason, PolicyReason::HevcBuiltIn, "{class:?} {purpose:?}");
        }
        assert!(encoder_allowed(VendorClass::Plugin, VideoCodec::Hevc, purpose).is_ok());
    }
}

#[test]
fn qualify_takes_every_class_and_is_never_distributed() {
    // 6E Task 30: the per-machine quality check encodes a pattern that never leaves the machine;
    // any class may run it, and HEVC's rule holds.
    assert!(!EncodePurpose::Qualify.distributed());
    assert!(!EncodePurpose::Qualify.test_fixture());
    assert!(EncodePurpose::ALL.contains(&EncodePurpose::Qualify));
    for class in VendorClass::ALL {
        assert!(encoder_allowed(class, VideoCodec::H264, EncodePurpose::Qualify).is_ok());
    }
    let r =
        encoder_allowed(VendorClass::Gpu, VideoCodec::Hevc, EncodePurpose::Qualify).unwrap_err();
    assert_eq!(r.reason, PolicyReason::HevcBuiltIn);
}

#[test]
fn hevc_encode_only_plugin_or_test_fixture() {
    for class in VendorClass::ALL {
        for purpose in EncodePurpose::ALL {
            let ok = encoder_allowed(class, VideoCodec::Hevc, purpose).is_ok();
            let expected = class == VendorClass::Plugin || purpose == EncodePurpose::TestFixture;
            assert_eq!(ok, expected, "{class:?} {purpose:?}");
        }
    }
}

#[test]
fn a_refusal_is_a_typed_error() {
    let r = encoder_allowed(VendorClass::Gpu, VideoCodec::H264, EncodePurpose::Matte).unwrap_err();
    let e = r.to_error("mf-hw");
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["direction"], "encode");
    assert_eq!(e.details["reason"], "gpuForDistributed");
    assert_eq!(e.details["backend"], "mf-hw");
    assert_eq!(e.details["purpose"], "matte");
    assert_eq!(e.details["codec"], "h264");
    assert_eq!(
        e.message,
        "mf-hw may not encode h264 for matte (gpuForDistributed)"
    );
}

#[test]
fn backend_names_are_unique_and_in_the_journal_table() {
    let mut names: Vec<&str> = BACKENDS.iter().map(|b| b.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), BACKENDS.len(), "duplicate backend names");
    for b in BACKENDS {
        assert!(
            MEDIA_BACKENDS.get(b.name).is_some(),
            "{} is not in MEDIA_BACKENDS",
            b.name
        );
        assert_eq!(
            backend_class(b.name),
            BackendClass::from(b.class),
            "{}: the journal's class differs from the policy's",
            b.name
        );
        assert_eq!(backend(b.name).map(|x| x.name), Some(b.name));
    }
    assert!(backend("ffmpeg-lgpl").is_none());
}

/// 6E Task 33 (6B-1 OD2): Microsoft's AVC DX12 encoder MFT is its own backend, `mf-dx12`, of
/// class `gpu` (the GPU encodes through Direct3D 12 video), H.264 encode only; the journal's
/// closed table names it with the same class.
#[test]
fn dx12_encoder_is_a_gpu_backend() {
    let dx12 = backend("mf-dx12").expect("mf-dx12 is listed");
    assert_eq!(dx12.class, VendorClass::Gpu);
    assert_eq!(dx12.encode, &[VideoCodec::H264]);
    assert!(dx12.decode.is_empty());
    assert!(MEDIA_BACKENDS.get("mf-dx12").is_some());
    assert_eq!(backend_class("mf-dx12"), BackendClass::Gpu);
    // A GPU encoder: no export without the machine's check (the chooser's rule), never a matte.
    assert!(encoder_allowed(VendorClass::Gpu, VideoCodec::H264, EncodePurpose::Export).is_ok());
    assert!(encoder_allowed(VendorClass::Gpu, VideoCodec::H264, EncodePurpose::Matte).is_err());
}

#[test]
fn the_backend_table_as_planned() {
    let row = |n: &str| backend(n).unwrap_or_else(|| panic!("{n}"));
    assert_eq!(row("videotoolbox").class, VendorClass::Os);
    assert_eq!(row("mf-ms").class, VendorClass::Os);
    assert_eq!(row("mf-hw").class, VendorClass::Gpu);
    assert_eq!(row("dav1d").class, VendorClass::Software);
    assert_eq!(row("svt-av1").class, VendorClass::Software);
    assert_eq!(row("dav1d").decode, &[VideoCodec::Av1]);
    assert!(row("dav1d").encode.is_empty());
    assert_eq!(row("svt-av1").encode, &[VideoCodec::Av1]);
    // No H.264 or HEVC of our own (D13): only OS and GPU backends name them.
    for b in BACKENDS {
        if matches!(b.class, VendorClass::Software) {
            for c in b.decode.iter().chain(b.encode) {
                assert!(
                    !matches!(c, VideoCodec::H264 | VideoCodec::Hevc),
                    "{}",
                    b.name
                );
            }
        }
    }
}
