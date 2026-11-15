//! Test fixtures encoded by the machine's own VideoToolbox encoder (spec §13.3: H.264 and HEVC
//! fixtures come from the OS encoder; no media files are committed). **Temporary and
//! test-only:** a minimal `VTCompressionSession` driver until plan 6B-1 Task 5's
//! `apple/encode.rs` (through `open_encoder` and `EncodePurpose::TestFixture`) replaces it.
//! The frame-id pattern of `fin_media::testing` is encoded and muxed by `fin-container`.

use std::ffi::c_void;
use std::io::Cursor;
use std::ptr::{self, NonNull};
use std::sync::Mutex;

use fin_codecs::fixture::timing;
use fin_container::{CodecConfig, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::Rational;
use fin_media::testing::pattern;
use fin_media::{ColourTags, HdrInfo, Rotation, Size};
use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    CMSampleBuffer, CMTime, CMTimeFlags,
    kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms, kCMSampleAttachmentKey_NotSync,
    kCMTimeInvalid,
};
use objc2_core_video::{
    CVBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_video_toolbox::{
    VTCompressionSession, VTEncodeInfoFlags, VTSessionSetProperty,
    kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AverageBitRate,
    kVTCompressionPropertyKey_MaxKeyFrameInterval, kVTCompressionPropertyKey_ProfileLevel,
    kVTCompressionPropertyKey_RealTime, kVTProfileLevel_H264_High_AutoLevel,
    kVTProfileLevel_HEVC_Main_AutoLevel, kVTProfileLevel_HEVC_Main10_AutoLevel,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtCodec {
    H264,
    Hevc,
    /// HEVC Main 10 from P010 input.
    Hevc10,
    /// ProRes 422 (`apcn`).
    ProRes,
}

#[derive(Debug, Clone)]
pub struct VtSpec {
    pub codec: VtCodec,
    pub frames: u32,
    pub size: Size,
    pub keyint: u32,
    /// B-frames (decode order differs from presentation order).
    pub reorder: bool,
    pub colour: ColourTags,
    pub hdr: Option<HdrInfo>,
    pub seed: u64,
}

impl VtSpec {
    pub fn new(codec: VtCodec) -> VtSpec {
        VtSpec {
            codec,
            frames: 30,
            size: Size::new(320, 180),
            keyint: 10,
            reorder: false,
            colour: ColourTags::BT709,
            hdr: None,
            seed: 1,
        }
    }
}

const RATE: i32 = 30;

struct Packet {
    data: Vec<u8>,
    /// Presentation index (the pts the frame was sent with).
    index: i64,
    key: bool,
}

#[derive(Default)]
struct Sink {
    packets: Vec<Packet>,
    config: Option<Vec<u8>>,
    failed: Option<i32>,
}

/// The `avcC`/`hvcC` atom of a sample's format description.
fn config_atom(sample: &CMSampleBuffer, name: &str) -> Option<Vec<u8>> {
    // SAFETY: a valid sample buffer; the extension is a CF dictionary of CFData values.
    unsafe {
        let desc = sample.format_description()?;
        let atoms =
            desc.extension(kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms)?;
        let atoms = atoms.downcast::<CFDictionary>().ok()?;
        let atoms: &CFDictionary<CFString, CFType> = atoms.cast_unchecked();
        let value = atoms.get(&CFString::from_str(name))?;
        Some(value.downcast::<CFData>().ok()?.to_vec())
    }
}

unsafe extern "C-unwind" fn on_encoded(
    sink: *mut c_void,
    _frame: *mut c_void,
    status: i32,
    _flags: VTEncodeInfoFlags,
    sample: *mut CMSampleBuffer,
) {
    // SAFETY: `sink` is the `Mutex<Sink>` the session was made with; it outlives the session.
    let sink = unsafe { &*sink.cast::<Mutex<Sink>>() };
    let mut sink = sink.lock().unwrap();
    let Some(sample) = NonNull::new(sample) else {
        sink.failed.get_or_insert(status);
        return;
    };
    // SAFETY: a valid sample buffer for the call.
    let sample = unsafe { sample.as_ref() };
    if status != 0 {
        sink.failed.get_or_insert(status);
        return;
    }
    if sink.config.is_none() {
        sink.config = config_atom(sample, "avcC").or_else(|| config_atom(sample, "hvcC"));
    }
    // SAFETY: a valid sample buffer; its block buffer holds `len` bytes, copied into `data`.
    let (data, index, key) = unsafe {
        let block = sample.data_buffer().expect("encoded data");
        let len = block.data_length();
        let mut data = vec![0u8; len];
        let s = block.copy_data_bytes(0, len, NonNull::from(&mut data[0]).cast());
        assert_eq!(s, 0);
        let index = sample.presentation_time_stamp().value;
        let key = match sample.sample_attachments_array(false) {
            Some(arr) if arr.count() > 0 => {
                let d = arr.value_at_index(0) as *const CFDictionary;
                let d: &CFDictionary<CFString, CFType> = (*d).cast_unchecked();
                !d.get(kCMSampleAttachmentKey_NotSync)
                    .and_then(|v| v.downcast::<CFBoolean>().ok())
                    .is_some_and(|b| b.as_bool())
            }
            _ => true,
        };
        (data, index, key)
    };
    sink.packets.push(Packet { data, index, key });
}

fn set(session: &VTCompressionSession, key: &CFString, value: &CFType) {
    // SAFETY: a valid session, key and value.
    let s = unsafe { VTSessionSetProperty(session, key, Some(value)) };
    assert_eq!(s, 0, "VTSessionSetProperty");
}

/// A pattern frame as an NV12 (or P010) pixel buffer.
fn picture(spec: &VtSpec, i: u32) -> CFRetained<CVBuffer> {
    let (w, h) = (spec.size.width as usize, spec.size.height as usize);
    let deep = spec.codec == VtCodec::Hevc10;
    let format = u32::from_be_bytes(if deep { *b"x420" } else { *b"420v" });
    let p = pattern(i, w as u32, h as u32, spec.seed);
    let mut out: *mut CVBuffer = ptr::null_mut();
    // SAFETY: `out` is writable; the buffer is filled under its lock, row by row within the
    // stride and plane heights CoreVideo reports.
    unsafe {
        let s = CVPixelBufferCreate(None, w, h, format, None, NonNull::from(&mut out));
        assert_eq!(s, 0, "CVPixelBufferCreate");
        let buf = CFRetained::from_raw(NonNull::new(out).unwrap());
        assert_eq!(
            CVPixelBufferLockBaseAddress(&buf, CVPixelBufferLockFlags(0)),
            0
        );
        let bps = if deep { 2 } else { 1 };
        let put = |plane: usize, row: usize, x: usize, v: u8| {
            let base = CVPixelBufferGetBaseAddressOfPlane(&buf, plane).cast::<u8>();
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&buf, plane);
            let at = base.add(row * stride + x * bps);
            if deep {
                at.cast::<u16>().write_unaligned((v as u16) << 8);
            } else {
                at.write(v);
            }
        };
        for y in 0..h {
            for x in 0..w {
                put(0, y, x, p.y[y * w + x]);
            }
        }
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        for y in 0..ch {
            for x in 0..cw {
                put(1, y, 2 * x, p.u[y * cw + x]);
                put(1, y, 2 * x + 1, p.v[y * cw + x]);
            }
        }
        CVPixelBufferUnlockBaseAddress(&buf, CVPixelBufferLockFlags(0));
        buf
    }
}

/// Encodes `spec` with VideoToolbox and muxes it as MP4, or `None` (with a notice) when this
/// machine has no such encoder.
pub fn vt_clip(spec: &VtSpec) -> Option<Vec<u8>> {
    let codec = u32::from_be_bytes(match spec.codec {
        VtCodec::H264 => *b"avc1",
        VtCodec::Hevc | VtCodec::Hevc10 => *b"hvc1",
        VtCodec::ProRes => *b"apcn",
    });
    let sink: Box<Mutex<Sink>> = Box::default();
    let mut out: *mut VTCompressionSession = ptr::null_mut();
    // SAFETY: `on_encoded` gets the boxed sink, which lives until after the session is
    // invalidated below; `out` is writable.
    let s = unsafe {
        VTCompressionSession::create(
            None,
            spec.size.width as i32,
            spec.size.height as i32,
            codec,
            None,
            None,
            None,
            Some(on_encoded),
            (&raw const *sink).cast_mut().cast(),
            NonNull::from(&mut out),
        )
    };
    let Some(session) = NonNull::new(out).filter(|_| s == 0) else {
        eprintln!(
            "notice: no VideoToolbox {:?} encoder here (status {s})",
            spec.codec
        );
        return None;
    };
    // SAFETY: returned at +1.
    let session = unsafe { CFRetained::from_raw(session) };
    // SAFETY: VideoToolbox's constant keys and values.
    unsafe {
        set(
            &session,
            kVTCompressionPropertyKey_RealTime,
            CFBoolean::new(false),
        );
        if spec.codec != VtCodec::ProRes {
            set(
                &session,
                kVTCompressionPropertyKey_AllowFrameReordering,
                CFBoolean::new(spec.reorder),
            );
            set(
                &session,
                kVTCompressionPropertyKey_MaxKeyFrameInterval,
                &CFNumber::new_i32(spec.keyint as i32),
            );
            let bps = (spec.size.width * spec.size.height * 30 * 4) as i64;
            set(
                &session,
                kVTCompressionPropertyKey_AverageBitRate,
                &CFNumber::new_i64(bps),
            );
            let level = match spec.codec {
                VtCodec::H264 => kVTProfileLevel_H264_High_AutoLevel,
                VtCodec::Hevc => kVTProfileLevel_HEVC_Main_AutoLevel,
                _ => kVTProfileLevel_HEVC_Main10_AutoLevel,
            };
            set(&session, kVTCompressionPropertyKey_ProfileLevel, level);
        }
    }
    for i in 0..spec.frames {
        let pic = picture(spec, i);
        let at = CMTime {
            value: i as i64,
            timescale: RATE,
            flags: CMTimeFlags(1),
            epoch: 0,
        };
        let one = CMTime { value: 1, ..at };
        // SAFETY: a valid session and pixel buffer.
        let s =
            unsafe { session.encode_frame(&pic, at, one, None, ptr::null_mut(), ptr::null_mut()) };
        assert_eq!(s, 0, "VTCompressionSessionEncodeFrame");
    }
    // SAFETY: a valid session; flushes every frame, then tears the session down so no callback
    // runs after the sink is read.
    unsafe {
        assert_eq!(session.complete_frames(kCMTimeInvalid), 0);
        session.invalidate();
    }
    let sink = sink.into_inner().unwrap();
    assert_eq!(sink.failed, None, "VideoToolbox encode failed");
    assert_eq!(
        sink.packets.len(),
        spec.frames as usize,
        "one packet a frame"
    );
    Some(mux(spec, sink))
}

fn mux(spec: &VtSpec, sink: Sink) -> Vec<u8> {
    let config = match spec.codec {
        VtCodec::H264 => CodecConfig::Avc {
            avcc: sink.config.expect("avcC"),
        },
        VtCodec::Hevc | VtCodec::Hevc10 => CodecConfig::Hevc {
            hvcc: sink.config.expect("hvcC"),
        },
        VtCodec::ProRes => CodecConfig::Other { fourcc: *b"apcn" },
    };
    let (timescale, tick) = timing(Rational::from_int(RATE as i64));
    let tick = tick as i64;
    // Decode order k, presentation index i: shift pts so it never precedes dts (the muxer's
    // edit list starts the presentation at the first frame).
    let delay = sink
        .packets
        .iter()
        .enumerate()
        .map(|(k, p)| k as i64 - p.index)
        .max()
        .unwrap_or(0)
        .max(0);
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let track = w
        .add_video(VideoTrackConfig {
            config,
            coded: spec.size,
            timescale,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: spec.colour,
            hdr: spec.hdr,
        })
        .unwrap();
    for (k, p) in sink.packets.iter().enumerate() {
        let pts = (p.index + delay) * tick;
        w.write(track, &p.data, pts, k as i64 * tick, tick as u32, p.key)
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}
