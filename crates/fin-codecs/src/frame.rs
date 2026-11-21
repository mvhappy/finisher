//! Frames and packets.

use fin_media::jobs::ToneMapped;
use fin_media::{ColourTags, PixelFormat, Size};

/// One plane: `height` rows of `stride` bytes, the first `width` samples of each in use
/// (2 bytes a sample for 10-bit formats).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plane {
    pub data: Vec<u8>,
    pub stride: usize,
    pub width: u32,
    pub height: u32,
}

impl Plane {
    /// Row `y`'s samples in use.
    pub fn row(&self, y: u32, bytes_per_sample: usize) -> &[u8] {
        let at = y as usize * self.stride;
        &self.data[at..at + self.width as usize * bytes_per_sample]
    }
}

/// A decoded picture: `pts` as sent with its packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    pub pts: i64,
    pub format: PixelFormat,
    pub size: Size,
    /// `I420`/`I444` (and 10-bit) three planes; `Nv12`/`P010` the Y plane and the
    /// interleaved UV plane, the third empty.
    pub planes: [Plane; 3],
    pub colour: ColourTags,
    /// Decoded on hardware.
    pub hw: bool,
    /// An HDR source already brought to SDR by the decoder (VideoToolbox's pixel transfer,
    /// `Os`): `colour` is then BT.709 SDR and is what a reader uses, over the container's tags,
    /// so the compositor does not tone-map it again (spec §10.1, §26.6). `None` for every frame
    /// as decoded.
    pub tone_mapped: Option<ToneMapped>,
}

/// A picture for an encoder: 8-bit 4:2:0 as `I420` (three planes) or `Nv12` (Y, then
/// interleaved UV; the third plane empty), or 10-bit 4:2:0 as `P010` (NV12's layout with
/// 16-bit little-endian samples, the value in the top 10 bits). Hardware encoders take NV12
/// and P010 (VideoToolbox converts I420 itself); SVT-AV1 takes I420 and NV12.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFrame {
    pub format: PixelFormat,
    pub size: Size,
    pub planes: [Plane; 3],
}

impl RawFrame {
    /// Tight 8-bit 4:2:0 planes.
    pub fn i420(size: Size, y: Vec<u8>, u: Vec<u8>, v: Vec<u8>) -> RawFrame {
        let (cw, ch) = (size.width.div_ceil(2), size.height.div_ceil(2));
        RawFrame {
            format: PixelFormat::I420,
            size,
            planes: [
                Plane {
                    data: y,
                    stride: size.width as usize,
                    width: size.width,
                    height: size.height,
                },
                Plane {
                    data: u,
                    stride: cw as usize,
                    width: cw,
                    height: ch,
                },
                Plane {
                    data: v,
                    stride: cw as usize,
                    width: cw,
                    height: ch,
                },
            ],
        }
    }

    /// Tight 8-bit NV12 planes: `y` is `width × height`, `uv` is `⌈width/2⌉ × ⌈height/2⌉` pairs.
    pub fn nv12(size: Size, y: Vec<u8>, uv: Vec<u8>) -> RawFrame {
        let (cw, ch) = (size.width.div_ceil(2), size.height.div_ceil(2));
        RawFrame {
            format: PixelFormat::Nv12,
            size,
            planes: [
                Plane {
                    data: y,
                    stride: size.width as usize,
                    width: size.width,
                    height: size.height,
                },
                Plane {
                    data: uv,
                    stride: 2 * cw as usize,
                    width: cw,
                    height: ch,
                },
                Plane {
                    data: Vec::new(),
                    stride: 0,
                    width: 0,
                    height: 0,
                },
            ],
        }
    }

    /// Tight P010 planes: `y` is `width × height` samples of 2 bytes, `uv` `⌈width/2⌉ ×
    /// ⌈height/2⌉` pairs of them.
    pub fn p010(size: Size, y: Vec<u8>, uv: Vec<u8>) -> RawFrame {
        let mut f = RawFrame::nv12(size, y, uv);
        f.format = PixelFormat::P010;
        f.planes[0].stride *= 2;
        f.planes[1].stride *= 2;
        f
    }
}

/// One encoded access unit (an AV1 temporal unit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedPacket {
    pub data: Vec<u8>,
    /// The pts its frame was sent with.
    pub pts: i64,
    /// Its decode time, in `pts`'s units: equal to `pts` from every encoder that does not
    /// reorder (all but test fixtures, Decision 8). VideoToolbox and Media Foundation with
    /// B-frames (test fixtures) count it in frames back from `pts`, right only when `pts` counts
    /// frames (0, 1, 2 …).
    pub dts: i64,
    pub keyframe: bool,
}
