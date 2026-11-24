//! What a D3D11 video device decodes (6B-2 Decision 5): the VP9 profile 0, VP9 profile 2 and
//! AV1 profile 0 DXVA profiles only, each with the output format `CheckVideoDecoderFormat`
//! accepts and an unencrypted bitstream-raw decoder config (revision 5). No other decoder
//! profile is named, queried or reported here (OD1): the device's profile list is read and
//! every GUID not in [`DxvaProfile::ALL`] is skipped before any question about it.

use fin_core::CoreError;
use fin_media::{Chroma, VideoCodec};
use serde::Serialize;
use serde_json::json;

use super::VideoDevice;
use crate::config::StreamDesc;
use crate::stateless::SurfaceFormat;

/// A GUID as its 128-bit value (`windows::core::GUID::from_u128`'s form), portable.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Guid(pub u128);

impl std::fmt::Debug for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v = self.0;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            v >> 96,
            (v >> 80) & 0xffff,
            (v >> 64) & 0xffff,
            (v >> 48) & 0xffff,
            v & 0xffff_ffff_ffff
        )
    }
}

impl Serialize for Guid {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("{self:?}"))
    }
}

/// `DXVA_NoEncrypt`: a config with this bitstream encryption GUID takes clear bitstreams.
pub const DXVA_NO_ENCRYPT: Guid = Guid(0x1b81bed0_a0c7_11d3_b984_00c04f2e73c5);

/// The size the capabilities ask a config for: a row decodes at least 1080p.
pub const PROBE_SIZE: (u32, u32) = (1920, 1080);

/// The DXVA decoder profiles `d3d11va` knows (Decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DxvaProfile {
    /// `D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0`: 8-bit 4:2:0.
    Vp9Profile0,
    /// `D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2`: 10-bit 4:2:0.
    Vp9Profile2,
    /// `D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0`: Main, 8- and 10-bit 4:2:0.
    Av1Profile0,
}

impl DxvaProfile {
    pub const ALL: [DxvaProfile; 3] = [
        DxvaProfile::Vp9Profile0,
        DxvaProfile::Vp9Profile2,
        DxvaProfile::Av1Profile0,
    ];

    /// The profile's GUID (the Windows SDK's values; `sys` checks them against the `windows`
    /// crate's constants).
    pub const fn guid(self) -> Guid {
        Guid(match self {
            DxvaProfile::Vp9Profile0 => 0x463707f8_a1d0_4585_876d_83aa6d60b89e,
            DxvaProfile::Vp9Profile2 => 0xa4c749ef_6ecf_48aa_8448_50a7a1165ff7,
            DxvaProfile::Av1Profile0 => 0xb8be4ccb_cf53_46ba_8d59_d6b8a6da5d2a,
        })
    }

    /// The known profile `g` is, else `None` (every other decoder profile).
    pub fn of(g: Guid) -> Option<DxvaProfile> {
        DxvaProfile::ALL.into_iter().find(|p| p.guid() == g)
    }

    pub fn codec(self) -> VideoCodec {
        match self {
            DxvaProfile::Vp9Profile0 | DxvaProfile::Vp9Profile2 => VideoCodec::Vp9,
            DxvaProfile::Av1Profile0 => VideoCodec::Av1,
        }
    }
}

/// One of a device's decoder configs for a profile, size and format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecoderConfigDesc {
    /// Its index for `GetVideoDecoderConfig`.
    pub index: u32,
    /// `ConfigBitstreamRaw`: 1 takes the raw bitstream (the only form 6B-2 fills).
    pub bitstream_raw: u32,
    /// `guidConfigBitstreamEncryption`.
    pub encryption: Guid,
    /// `ConfigMinRenderTargetBuffCount` (0: no minimum).
    pub min_surfaces: u16,
}

impl DecoderConfigDesc {
    /// Raw bitstreams, no encryption (revision 5: one of the bench's four configs).
    pub fn usable(&self) -> bool {
        self.bitstream_raw == 1 && self.encryption == DXVA_NO_ENCRYPT
    }
}

/// One decodable row: a codec and bit depth, the profile it decodes through and the surfaces'
/// format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapsRow {
    pub codec: VideoCodec,
    pub bit_depth: u8,
    pub profile: DxvaProfile,
    #[serde(serialize_with = "format_name")]
    pub format: SurfaceFormat,
}

/// `nv12` or `p010`.
pub(crate) fn format_name<S: serde::Serializer>(
    f: &SurfaceFormat,
    s: S,
) -> Result<S::Ok, S::Error> {
    s.serialize_str(match f {
        SurfaceFormat::Nv12 => "nv12",
        SurfaceFormat::P010 => "p010",
    })
}

/// What one device decodes, in [`DxvaProfile::ALL`]'s order (8-bit before 10-bit).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct D3d11vaCaps {
    pub rows: Vec<CapsRow>,
    /// Its VP9 decoder predicts from references of another size (the VP9 machine's
    /// `Vp9Options::ref_scaling`, Task 12). DXVA VP9 passes every slot's coded size
    /// (`ref_frame_coded_width/height`) for VP9's normative reference scaling and has no query
    /// for it, so every device with a VP9 row answers yes (bench-proven on the AMD RDNA4 dGPU
    /// and iGPU, plan revision 5); a driver that fails it fails the probe's fixtures (Task 13),
    /// which can clear it.
    pub vp9_ref_scaling: bool,
}

/// The rows a profile can give: (bit depth, surface format). VP9 profile 2 decodes to P010
/// only, though drivers list NV12 for it too (revision 5).
fn rows_of(p: DxvaProfile) -> &'static [(u8, SurfaceFormat)] {
    match p {
        DxvaProfile::Vp9Profile0 => &[(8, SurfaceFormat::Nv12)],
        DxvaProfile::Vp9Profile2 => &[(10, SurfaceFormat::P010)],
        DxvaProfile::Av1Profile0 => &[(8, SurfaceFormat::Nv12), (10, SurfaceFormat::P010)],
    }
}

impl D3d11vaCaps {
    /// Reads `dev`'s capabilities: its profile list (`GetVideoDecoderProfileCount`/
    /// `GetVideoDecoderProfile`), then, for the known profiles only, the format check
    /// (`CheckVideoDecoderFormat`) and a usable config at [`PROBE_SIZE`]
    /// (`GetVideoDecoderConfigCount`/`GetVideoDecoderConfig`).
    pub fn read(dev: &mut dyn VideoDevice) -> Result<D3d11vaCaps, CoreError> {
        let listed = dev.profiles()?;
        let mut rows = Vec::new();
        for p in DxvaProfile::ALL {
            if !listed.contains(&p.guid()) {
                continue;
            }
            for &(bit_depth, format) in rows_of(p) {
                if !dev.check_format(p.guid(), format)? {
                    continue;
                }
                let configs = dev.configs(p.guid(), PROBE_SIZE, format)?;
                if configs.iter().any(DecoderConfigDesc::usable) {
                    rows.push(CapsRow {
                        codec: p.codec(),
                        bit_depth,
                        profile: p,
                        format,
                    });
                }
            }
        }
        let vp9_ref_scaling = rows.iter().any(|r| r.codec == VideoCodec::Vp9);
        Ok(D3d11vaCaps {
            rows,
            vp9_ref_scaling,
        })
    }

    /// The profile and surface format `codec` at `bit_depth` would decode through, if any
    /// device could: VP9 8-bit (profile 0) and 10-bit (profile 2), AV1 8- and 10-bit (Main).
    pub fn wanted(codec: VideoCodec, bit_depth: u8) -> Option<(DxvaProfile, SurfaceFormat)> {
        DxvaProfile::ALL.into_iter().find_map(|p| {
            (p.codec() == codec)
                .then(|| rows_of(p).iter().find(|r| r.0 == bit_depth))
                .flatten()
                .map(|&(_, f)| (p, f))
        })
    }

    pub fn row(&self, codec: VideoCodec, bit_depth: u8) -> Option<CapsRow> {
        self.rows
            .iter()
            .copied()
            .find(|r| r.codec == codec && r.bit_depth == bit_depth)
    }

    /// The row decoding `codec` into surfaces of `format`.
    pub fn row_for(&self, codec: VideoCodec, format: SurfaceFormat) -> Option<CapsRow> {
        self.rows
            .iter()
            .copied()
            .find(|r| r.codec == codec && r.format == format)
    }

    /// Whether the device decodes `s`: 4:2:0, a VP9 profile 0/2 or AV1 Main stream at a bit
    /// depth with a row. (Profiles the stream description leaves open are judged by bit depth;
    /// the state machines refuse the rest typed.)
    pub fn decodes(&self, s: &StreamDesc) -> bool {
        use fin_media::jobs::Profile;
        let profile_ok = match (s.codec, s.profile) {
            (_, None) => true,
            (VideoCodec::Vp9, Some(p)) => matches!(p, Profile::Profile0 | Profile::Profile2),
            (VideoCodec::Av1, Some(p)) => p == Profile::Main,
            _ => false,
        };
        s.chroma == Chroma::Yuv420 && profile_ok && self.row(s.codec, s.bit_depth).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The config a decoder for `profile` at `size` into `format` is made with: the first usable
/// one (raw bitstream, no encryption). None at all for the size is `CODEC_UNAVAILABLE
/// {reason: size}` (past the decoder's limits, Decision 8); only unusable ones, `{reason:
/// profile}`.
pub fn choose_config(
    dev: &mut dyn VideoDevice,
    profile: DxvaProfile,
    format: SurfaceFormat,
    size: (u32, u32),
) -> Result<DecoderConfigDesc, CoreError> {
    let configs = dev.configs(profile.guid(), size, format)?;
    if configs.is_empty() {
        return Err(CoreError::new(
            "CODEC_UNAVAILABLE",
            "the GPU's decoder does not decode pictures of this size",
        )
        .with_details(json!({
            "reason": "size", "backend": "d3d11va", "width": size.0, "height": size.1,
        })));
    }
    configs.into_iter().find(|c| c.usable()).ok_or_else(|| {
        CoreError::new(
            "CODEC_UNAVAILABLE",
            "the GPU's decoder has no configuration for clear raw bitstreams",
        )
        .with_details(json!({
            "reason": "profile", "backend": "d3d11va", "profile": profile, "config": "noClearRaw",
        }))
    })
}
