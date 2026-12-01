//! The guidance of the capability report: **one closed table** (plan 6B-1 Task 8, spec §6.2
//! "Gaps get guidance, not failure"). Each [`Gap`] the probe can find has exactly one row (the
//! exhaustive `match` in [`row`] makes a new gap without one a compile error), and each row
//! names its `GuidanceCode`, the batch that closes a `laterBatch` gap, the direction it is about
//! (none: both; an encode refusal passes on encode lines only) and the `fix` text. The
//! journal records the code and batch only (Task 19); the text is the answer's.
//!
//! The Windows rows (HEVC Video Extensions, the AV1 extension, the Media Feature Pack, LTSC,
//! a GPU driver for decode) are emitted by the Media Foundation probe (`probe/mf.rs`). The LTSC row says "may lack" until an
//! LTSC host verifies the list (plan Task 21 row 6).

use fin_media::jobs::{Batch, Direction, Guidance, GuidanceCode};

/// A gap the probe reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Gap {
    /// Windows: HEVC decodes only with the HEVC Video Extensions (Media Foundation).
    HevcExtensions,
    /// Windows: AV1 in hardware needs the AV1 Video Extension (dav1d still decodes it).
    Av1Extension,
    /// Windows N: no Media Foundation codecs without the Media Feature Pack.
    MediaFeaturePack,
    /// Windows LTSC may lack the Store codec extensions.
    LtscStoreCodecs,
    /// The GPU has a hardware decoder for the codec but none was found (Windows).
    GpuDriverDecode,
    /// A hardware encoder failed the probe's test clip (did not open, erred, came out
    /// malformed) and is left out (every OS).
    EncoderFailedClip,
    /// A hardware encoder did not finish the probe's test clip in time and is left out until
    /// the probe runs again (a busy machine can cause it; every OS).
    EncoderHungClip,
    /// A hardware encoder did not open for the probe's test clip, twice, for a reason that
    /// may be the machine's load (`open_failure.rs`), and is left out until the probe runs
    /// again (every OS, #1018).
    EncoderBusyOpen,
    /// ProRes decode where the OS has none (off macOS).
    ProResPlugin,
    /// HEVC export: Finisher has no built-in HEVC encoder anywhere (owner decision 9).
    HevcExportPlugin,
    /// H.264 export on Linux: no OS encoder (and GPU encoders never export, F3).
    H264ExportPluginLinux,
    /// Windows AAC: the OS codec comes with 6C's Media Foundation task (16); Linux AAC-LC is
    /// built (6C Decision 9) and macOS's is AudioToolbox (6C Task 15).
    OsAacLater,
    /// HE-AAC decode on Linux: symphonia decodes AAC-LC only (6C Decision 9).
    HeAacPluginLinux,
    /// H.264 and HEVC decode on Linux: Finisher has no decoder of its own for them (6B-2 OD1);
    /// the codec plugin decodes them.
    H26xPluginLinux,
    /// VP9 decode on a Linux build without libvpx (a processor `fin-vpx-sys` does not build it
    /// for: it builds x86_64 and aarch64, #376, #588): the codec plugin decodes VP9.
    Vp9PluginLinux,
}

/// Every gap, in declaration order.
pub const GAPS: &[Gap] = &[
    Gap::HevcExtensions,
    Gap::Av1Extension,
    Gap::MediaFeaturePack,
    Gap::LtscStoreCodecs,
    Gap::GpuDriverDecode,
    Gap::EncoderFailedClip,
    Gap::EncoderHungClip,
    Gap::EncoderBusyOpen,
    Gap::ProResPlugin,
    Gap::HevcExportPlugin,
    Gap::H264ExportPluginLinux,
    Gap::OsAacLater,
    Gap::HeAacPluginLinux,
    Gap::H26xPluginLinux,
    Gap::Vp9PluginLinux,
];

/// One row of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuidanceRow {
    pub code: GuidanceCode,
    pub batch: Option<Batch>,
    /// The direction the gap is about; `None`: both.
    pub direction: Option<Direction>,
    pub fix: &'static str,
}

const DECODE: Option<Direction> = Some(Direction::Decode);
const ENCODE: Option<Direction> = Some(Direction::Encode);
const BOTH: Option<Direction> = None;

const fn r(
    code: GuidanceCode,
    batch: Option<Batch>,
    direction: Option<Direction>,
    fix: &'static str,
) -> GuidanceRow {
    GuidanceRow {
        code,
        batch,
        direction,
        fix,
    }
}

/// The row of `gap`.
pub const fn row(gap: Gap) -> GuidanceRow {
    use GuidanceCode as C;
    match gap {
        Gap::HevcExtensions => r(
            C::HevcExtensions,
            None,
            DECODE,
            "install the HEVC Video Extensions from the Microsoft Store, then restart finisherd",
        ),
        Gap::Av1Extension => r(
            C::Av1Extension,
            None,
            DECODE,
            "install the AV1 Video Extension from the Microsoft Store for hardware AV1 decoding \
             (AV1 still decodes in software)",
        ),
        Gap::MediaFeaturePack => r(
            C::MediaFeaturePack,
            None,
            BOTH,
            "this Windows N edition has no Media Foundation codecs: add the Media Feature Pack \
             (Settings, Apps, Optional features), then restart",
        ),
        Gap::LtscStoreCodecs => r(
            C::LtscStoreCodecs,
            None,
            BOTH,
            "Windows LTSC editions may lack the Store codec extensions (HEVC, AV1): install \
             them if the edition allows, or use the codec plugin",
        ),
        Gap::GpuDriverDecode => r(
            C::GpuDriver,
            None,
            DECODE,
            "the GPU decodes this codec in hardware but no hardware decoder was found: install \
             or update the GPU driver, then restart finisherd",
        ),
        Gap::EncoderFailedClip => r(
            C::GpuDriver,
            None,
            ENCODE,
            "the hardware encoder failed the capability probe's test clip and is not used \
             (this codec's proxies take another encoder or codec): update the OS or the GPU \
             driver, then restart finisherd",
        ),
        Gap::EncoderHungClip => r(
            C::GpuDriver,
            None,
            ENCODE,
            "the hardware encoder did not finish the capability probe's test clip in time and \
             is not used for now (a busy machine can cause this; the server probes again \
             shortly): if it stays out, update the OS or the GPU driver, then restart finisherd",
        ),
        Gap::EncoderBusyOpen => r(
            C::GpuDriver,
            None,
            ENCODE,
            "the hardware encoder did not open for the capability probe's test clip and is not \
             used for now (a busy machine can cause this; the server probes again shortly): if \
             it stays out, update the OS or the GPU driver, then restart finisherd",
        ),
        Gap::ProResPlugin => r(
            C::CodecPlugin,
            None,
            DECODE,
            "the codec plugin decodes ProRes on this OS",
        ),
        Gap::HevcExportPlugin => r(
            C::CodecPlugin,
            None,
            ENCODE,
            "Finisher has no built-in HEVC encoder: the codec plugin exports HEVC",
        ),
        Gap::H264ExportPluginLinux => r(
            C::CodecPlugin,
            None,
            ENCODE,
            "Linux has no OS H.264 encoder: the codec plugin exports H.264 (proxies are made \
             in AV1)",
        ),
        Gap::OsAacLater => r(
            C::LaterBatch,
            Some(Batch::B6c),
            BOTH,
            "AAC on this OS arrives with the audio batch's OS codec (sub-project 6C)",
        ),
        Gap::HeAacPluginLinux => r(
            C::CodecPlugin,
            None,
            DECODE,
            "Linux decodes AAC-LC only: the codec plugin decodes HE-AAC and HE-AAC v2",
        ),
        Gap::H26xPluginLinux => r(
            C::CodecPlugin,
            None,
            DECODE,
            "Finisher has no built-in H.264 or HEVC decoder on Linux: the codec plugin decodes them",
        ),
        Gap::Vp9PluginLinux => r(
            C::CodecPlugin,
            None,
            DECODE,
            "this Linux build has no VP9 decoder on this processor (libvpx is built for x86_64 and \
             aarch64): the codec plugin decodes VP9, or transcode the source to AV1",
        ),
    }
}

/// The guidance line of `gap`.
pub fn guidance(gap: Gap) -> Guidance {
    let r = row(gap);
    Guidance {
        code: r.code,
        batch: r.batch,
        direction: r.direction,
        fix: r.fix.to_string(),
    }
}

/// The guidance lines of `gaps`, each once, in order.
pub fn lines(gaps: &[Gap]) -> Vec<Guidance> {
    let mut seen = Vec::new();
    gaps.iter()
        .filter(|g| {
            let new = !seen.contains(*g);
            seen.push(**g);
            new
        })
        .map(|g| guidance(*g))
        .collect()
}
