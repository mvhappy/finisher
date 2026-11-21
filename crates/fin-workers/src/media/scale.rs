//! Decoded frames to the pictures an encoder takes (plan 6B-1 Task 14): the frame as the
//! compositor reads it (the container's colour tags over the bitstream's, spec §10.1's untagged
//! rule, the track's HDR metadata), scaled on the GPU by `Compositor::scale_nv12` (tone-mapped
//! and gamut-converted to BT.709 SDR on the way: Decision 9) into tight NV12.

use fin_codecs::{DecodedFrame, RawFrame};
use fin_compositor::{Compositor, Gpu, SourceFrame};
use fin_core::CoreError;
use fin_media::colour::tonemap::Conversion;
use fin_media::jobs::ToneMapped;
use fin_media::{ColourTags, HdrInfo, Size, VideoTrackInfo};

use super::sources::merge;

/// The colour tags a reader gives `f` of `video`: a frame the decoder already tone-mapped
/// (VideoToolbox, `toneMapped: os`) keeps its own BT.709 SDR tags, so the ingest shader does
/// not map it twice (spec §10.1, §26.6); any other takes the container's over the bitstream's.
pub fn colour_of(f: &DecodedFrame, video: &VideoTrackInfo) -> ColourTags {
    if f.tone_mapped.is_some() {
        return f.colour;
    }
    merge(video.colour, f.colour).resolve_defaults(f.size.height)
}

/// The HDR metadata the compositor reads for `f`: none once the decoder tone-mapped it.
pub fn hdr_of(f: &DecodedFrame, video: &VideoTrackInfo) -> Option<HdrInfo> {
    video.hdr.filter(|_| f.tone_mapped.is_none())
}

/// How `f` was or will be brought to SDR: by the OS when the decoder did it, else by the
/// ingest shader for PQ and HLG.
pub fn tone_mapped(f: &DecodedFrame, video: &VideoTrackInfo) -> Option<ToneMapped> {
    if f.tone_mapped.is_some() {
        return f.tone_mapped;
    }
    match Conversion::for_source(&colour_of(f, video), video.hdr.as_ref()) {
        Conversion::Hdr(..) => Some(ToneMapped::Shader),
        _ => None,
    }
}

/// `f` as the compositor reads it.
pub fn source_of<'a>(f: &'a DecodedFrame, video: &VideoTrackInfo) -> SourceFrame<'a> {
    SourceFrame {
        format: f.format,
        size: f.size,
        planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
        strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
        colour: colour_of(f, video),
        hdr: hdr_of(f, video),
        rotation: video.rotation,
        pixel_aspect: video.pixel_aspect,
        display: None,
    }
}

/// `f` scaled to `out` as an NV12 picture for an encoder.
pub fn scale(
    compositor: &mut Compositor,
    gpu: &Gpu,
    f: &DecodedFrame,
    video: &VideoTrackInfo,
    out: Size,
) -> Result<RawFrame, CoreError> {
    let nv12 = compositor.scale_nv12(gpu, &source_of(f, video), out)?;
    Ok(RawFrame::nv12(nv12.size, nv12.y, nv12.uv))
}

#[cfg(test)]
mod tests {
    use fin_codecs::Plane;
    use fin_core::Rational;
    use fin_media::{
        Chroma, ContentLight, HdrInfo, Matrix, PixelFormat, Primaries, Range, Rotation, Transfer,
        VideoCodec,
    };

    use super::*;

    fn pq_track() -> VideoTrackInfo {
        let size = Size::new(16, 16);
        VideoTrackInfo {
            codec: VideoCodec::Hevc,
            fourcc: "hvc1".into(),
            profile: Some(2),
            level: None,
            bit_depth: 10,
            chroma: Chroma::Yuv420,
            coded: size,
            display: size,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags {
                primaries: Primaries::Bt2020,
                transfer: Transfer::Pq,
                matrix: Matrix::Bt2020Ncl,
                range: Range::Limited,
                siting: fin_media::ChromaSiting::Left,
            },
            icc: false,
            hdr: Some(HdrInfo {
                content_light: Some(ContentLight {
                    max_cll: 1000,
                    max_fall: 400,
                }),
                ..HdrInfo::default()
            }),
            nominal_rate: Rational::from_int(30),
            vfr: false,
            frames: 1,
        }
    }

    fn frame(tone_mapped: Option<ToneMapped>) -> DecodedFrame {
        let plane = |w: u32, h: u32, stride: usize| Plane {
            data: vec![128; stride * h as usize],
            stride,
            width: w,
            height: h,
        };
        DecodedFrame {
            pts: 0,
            format: PixelFormat::Nv12,
            size: Size::new(16, 16),
            planes: [plane(16, 16, 16), plane(8, 8, 16), plane(0, 0, 0)],
            colour: if tone_mapped.is_some() {
                ColourTags::BT709
            } else {
                ColourTags::default()
            },
            hw: true,
            tone_mapped,
        }
    }

    /// A frame VideoToolbox already tone-mapped is read as BT.709 SDR with no HDR metadata, so
    /// the ingest shader leaves it alone and the entry records `os` (spec §26.6).
    #[test]
    fn os_tone_mapped_frames_are_not_mapped_again() {
        let video = pq_track();
        let os = frame(Some(ToneMapped::Os));
        assert_eq!(colour_of(&os, &video), ColourTags::BT709);
        assert_eq!(hdr_of(&os, &video), None);
        assert_eq!(tone_mapped(&os, &video), Some(ToneMapped::Os));
        let src = source_of(&os, &video);
        assert!(matches!(
            Conversion::for_source(&src.colour, src.hdr.as_ref()),
            Conversion::None
        ));
        // A PQ frame as decoded keeps the container's tags and goes to the shader.
        let raw = frame(None);
        assert_eq!(colour_of(&raw, &video).transfer, Transfer::Pq);
        assert_eq!(hdr_of(&raw, &video), video.hdr);
        assert_eq!(tone_mapped(&raw, &video), Some(ToneMapped::Shader));
    }
}
