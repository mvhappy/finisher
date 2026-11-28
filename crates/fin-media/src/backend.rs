//! Codec backends, their vendor classes and the encoder policy (sub-project 6 spec §6.1–6.2,
//! §9.2; plan 6B-1 Decisions 2 and 3; owner decision 9 and follow-up F3).
//!
//! Every backend has a [`VendorClass`]: `os` (VideoToolbox, Microsoft's own MFTs), `gpu` (a
//! GPU vendor's MFT; VA-API in 6B-2, NVDEC/NVENC in 6G), `software` (dav1d, SVT-AV1) or
//! `plugin` (the codec plugin). [`encoder_allowed`] is **the one function** that decides which
//! class may encode a codec for a purpose; `fin_codecs::open_encoder` filters its candidates
//! through it and no other code opens an encoder (`scripts/check-encoder-call-sites.mjs`).

use fin_core::CoreError;
use fin_core::events::names_media::BackendClass;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::format::VideoCodec;
use crate::jobs::Direction;

/// Who provides a backend (spec §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum VendorClass {
    /// Part of the OS, from the OS vendor.
    Os,
    /// A GPU vendor's codec (fail closed: a hardware MFT that reports no vendor id is `gpu`).
    Gpu,
    /// Built from source in Finisher.
    Software,
    /// The codec plugin (spec §6.5).
    Plugin,
}

impl VendorClass {
    pub const ALL: [VendorClass; 4] = [
        VendorClass::Os,
        VendorClass::Gpu,
        VendorClass::Software,
        VendorClass::Plugin,
    ];
}

impl From<VendorClass> for BackendClass {
    fn from(c: VendorClass) -> BackendClass {
        match c {
            VendorClass::Os => BackendClass::Os,
            VendorClass::Gpu => BackendClass::Gpu,
            VendorClass::Software => BackendClass::Software,
            VendorClass::Plugin => BackendClass::Plugin,
        }
    }
}

/// What an encode is for. Exports, QA renders and mattes leave the machine or stand for what
/// would (`distributed`); proxies never leave the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EncodePurpose {
    Export,
    QaRender,
    Matte,
    /// An internal preview proxy (F3): any hardware encoder, `gpu` included.
    Proxy,
    /// The per-machine quality check of a hardware encoder (6E Task 30, OD4): a frame-id pattern
    /// encoded and decoded on this machine, never kept or distributed; any class (HEVC's rule
    /// holds). Opened only by `fin-workers`' `encoder_quality.rs` (`check-encoder-call-sites`).
    Qualify,
    /// Test clips made at test time (spec §13.3): the only purpose besides the codec plugin
    /// that may encode HEVC. Behind the `testing` feature, never in a shipped build.
    #[cfg(feature = "testing")]
    TestFixture,
}

impl EncodePurpose {
    #[cfg(not(feature = "testing"))]
    pub const ALL: [EncodePurpose; 5] = [
        EncodePurpose::Export,
        EncodePurpose::QaRender,
        EncodePurpose::Matte,
        EncodePurpose::Proxy,
        EncodePurpose::Qualify,
    ];
    #[cfg(feature = "testing")]
    pub const ALL: [EncodePurpose; 6] = [
        EncodePurpose::Export,
        EncodePurpose::QaRender,
        EncodePurpose::Matte,
        EncodePurpose::Proxy,
        EncodePurpose::Qualify,
        EncodePurpose::TestFixture,
    ];

    /// Output that leaves the machine, or stands for output that would (owner decision 9).
    pub fn distributed(self) -> bool {
        matches!(
            self,
            EncodePurpose::Export | EncodePurpose::QaRender | EncodePurpose::Matte
        )
    }

    /// A test fixture (always false without the `testing` feature): what alone may also use
    /// B-frames (`fin-codecs`' `open_encoder`, plan 6B-1 Decision 8).
    pub fn test_fixture(self) -> bool {
        #[cfg(feature = "testing")]
        {
            self == EncodePurpose::TestFixture
        }
        #[cfg(not(feature = "testing"))]
        {
            false
        }
    }
}

/// Why [`encoder_allowed`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PolicyReason {
    /// A GPU vendor's encoder for a matte (owner decision 9; OD4 allowed exports and QA renders
    /// once the export chooser finds them qualified, 6E Task 31).
    GpuForDistributed,
    /// HEVC from anything but the codec plugin (no built-in HEVC encoding, owner decision 9).
    HevcBuiltIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyRefusal {
    pub reason: PolicyReason,
    pub class: VendorClass,
    pub codec: VideoCodec,
    pub purpose: EncodePurpose,
}

impl PolicyRefusal {
    /// `CODEC_UNAVAILABLE` for an encode the policy refuses on `backend`.
    pub fn to_error(&self, backend: &str) -> CoreError {
        let name = |v: serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let (codec, purpose, reason, class) = (
            name(json!(self.codec)),
            name(json!(self.purpose)),
            name(json!(self.reason)),
            name(json!(self.class)),
        );
        let fix = match self.reason {
            PolicyReason::GpuForDistributed => {
                "mattes use the OS's own or a software encoder; the codec plugin adds more"
            }
            PolicyReason::HevcBuiltIn => "HEVC encoding comes only from the codec plugin",
        };
        CoreError::new(
            "CODEC_UNAVAILABLE",
            format!("{backend} may not encode {codec} for {purpose} ({reason})"),
        )
        .with_details(json!({
            "codec": codec, "direction": "encode", "purpose": purpose,
            "backend": backend, "class": class, "reason": reason,
        }))
        .with_fix(fix)
    }
}

/// Whether an encoder of `class` may encode `codec` for `purpose` (plan 6B-1 Decision 2, as OD4
/// amends it, 6E Task 31):
/// - `Export` and `QaRender` take every class: a hardware encoder is taken only once it passed
///   this machine's quality check, which the export chooser (`export/choose.rs`) and the
///   worker's backstop (`render_encode.rs`) decide, not this table;
/// - `Matte` takes `os`, `software` and `plugin` encoders, never `gpu` (OD4 names exports);
/// - `Proxy` and `Qualify` (the quality check, 6E Task 30) take every class;
/// - HEVC only from the `plugin` class, or for a `TestFixture`;
/// - `TestFixture` takes everything.
///
/// A `gpu` encoder for a matte is refused as such whatever the codec.
pub fn encoder_allowed(
    class: VendorClass,
    codec: VideoCodec,
    purpose: EncodePurpose,
) -> Result<(), PolicyRefusal> {
    let refuse = |reason| {
        Err(PolicyRefusal {
            reason,
            class,
            codec,
            purpose,
        })
    };
    if purpose.test_fixture() {
        return Ok(());
    }
    if class == VendorClass::Gpu && purpose == EncodePurpose::Matte {
        return refuse(PolicyReason::GpuForDistributed);
    }
    if codec == VideoCodec::Hevc && class != VendorClass::Plugin {
        return refuse(PolicyReason::HevcBuiltIn);
    }
    Ok(())
}

/// One backend: its name (a `MEDIA_BACKENDS` entry, the name diagnostics and the capability
/// report use), its class and what it can decode and encode at most (the capability probe
/// says what this machine actually has).
#[derive(Debug, PartialEq, Eq)]
pub struct BackendEntry {
    pub name: &'static str,
    pub class: VendorClass,
    pub decode: &'static [VideoCodec],
    pub encode: &'static [VideoCodec],
}

use VideoCodec::{Av1, H264, Hevc, ProRes, Vp9};

/// The backends built so far. 6B-2 adds `d3d11va` (`gpu`, Windows VP9 and AV1 decode) and
/// `libvpx` (`software`, VP9 decode on Linux x86_64 and aarch64); both are answer-only, the
/// capability probe says whether this machine has them. Reserved, not listed until built:
/// `vaapi` (`gpu`, Linux hardware decode, deferred to issue #18), `nvdec`/`nvenc` (`gpu`, 6G).
pub static BACKENDS: &[BackendEntry] = &[
    BackendEntry {
        name: "videotoolbox",
        class: VendorClass::Os,
        decode: &[H264, Hevc, Av1, Vp9, ProRes],
        // HEVC encoding is for test fixtures only (the policy refuses it otherwise).
        encode: &[H264, Hevc],
    },
    BackendEntry {
        name: "mf-ms",
        class: VendorClass::Os,
        decode: &[H264, Hevc, Av1, Vp9],
        encode: &[H264],
    },
    BackendEntry {
        name: "mf-hw",
        class: VendorClass::Gpu,
        decode: &[H264, Hevc, Av1, Vp9],
        encode: &[H264],
    },
    // Microsoft's AVC DX12 encoder MFT (`VEN_1414`, 6B-1 OD2, 6E Task 33): H.264 encode on the
    // GPU through Direct3D 12 video; proxies after the GPU vendor's MFT, exports once qualified.
    BackendEntry {
        name: "mf-dx12",
        class: VendorClass::Gpu,
        decode: &[],
        encode: &[H264],
    },
    // Stateless D3D11VA decode (6B-2): VP9 and AV1 only, no encode API in D3D11 (OD1, OD15).
    BackendEntry {
        name: "d3d11va",
        class: VendorClass::Gpu,
        decode: &[Vp9, Av1],
        encode: &[],
    },
    BackendEntry {
        name: "dav1d",
        class: VendorClass::Software,
        decode: &[Av1],
        encode: &[],
    },
    BackendEntry {
        name: "svt-av1",
        class: VendorClass::Software,
        decode: &[],
        encode: &[Av1],
    },
    // libvpx's VP9 decoder (Linux x86_64 and aarch64, 6B-2 Task 9, #376).
    BackendEntry {
        name: "libvpx",
        class: VendorClass::Software,
        decode: &[Vp9],
        encode: &[],
    },
];

/// An OS a build targets: what a build has code for differs by OS (6E plan Task 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum Os {
    #[serde(rename = "linux")]
    Linux,
    #[serde(rename = "macos")]
    MacOs,
    #[serde(rename = "windows")]
    Windows,
}

impl Os {
    pub const ALL: [Os; 3] = [Os::Linux, Os::MacOs, Os::Windows];

    /// The OS this build targets (any other target counts as Linux).
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

impl BackendEntry {
    /// Whether every build for `os` serves `codec` in `direction` through this backend, without
    /// asking the machine: what the export's encoder choice and the preflight assume with no
    /// capability answer (`CapsView::Static`). The software pair everywhere. VideoToolbox
    /// (6B-1 Tasks 4–5) **decodes** H.264, HEVC and ProRes on every Mac (VP9 and AV1 depend on
    /// the hardware); its encoder is answer-only, since the probe's test clip decides whether
    /// it is used, so no answer refuses H.264 export on macOS. Media Foundation (Windows, 6B-1
    /// Tasks 6–8) is answer-only too: its codecs depend on the edition (N, LTSC) and the Store
    /// extensions installed.
    pub fn serves_without_answer(&self, os: Os, direction: Direction, codec: VideoCodec) -> bool {
        let listed = match direction {
            Direction::Decode => self.decode.contains(&codec),
            Direction::Encode => self.encode.contains(&codec),
        };
        listed
            && match self.name {
                "dav1d" | "svt-av1" => true,
                "videotoolbox" => {
                    os == Os::MacOs
                        && direction == Direction::Decode
                        && matches!(codec, H264 | Hevc | ProRes)
                }
                _ => false,
            }
    }
}

/// The backend called `name`.
pub fn backend(name: &str) -> Option<&'static BackendEntry> {
    BACKENDS.iter().find(|b| b.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 6B-2 Task 1: the two royalty-free stateless backends are listed, VP9/AV1 only.
    #[test]
    fn stateless_backends_listed() {
        let d3d11va = backend("d3d11va").expect("d3d11va is listed");
        assert_eq!(d3d11va.class, VendorClass::Gpu);
        assert_eq!(d3d11va.decode, &[Vp9, Av1]);
        assert!(d3d11va.encode.is_empty(), "D3D11 has no encode API");
        let libvpx = backend("libvpx").expect("libvpx is listed");
        assert_eq!(libvpx.class, VendorClass::Software);
        assert_eq!(libvpx.decode, &[Vp9]);
        assert!(libvpx.encode.is_empty());
        // Answer-only: the capability probe decides, every OS serves nothing without one.
        for os in Os::ALL {
            for b in [d3d11va, libvpx] {
                for c in [Vp9, Av1, H264, Hevc] {
                    assert!(!b.serves_without_answer(os, Direction::Decode, c));
                }
            }
        }
        // No H.264 or HEVC from either (OD1).
        for b in [d3d11va, libvpx] {
            assert!(
                !b.decode.iter().any(|c| matches!(c, H264 | Hevc)),
                "{}",
                b.name
            );
        }
    }
}
