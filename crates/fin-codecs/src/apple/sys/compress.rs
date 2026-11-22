//! The compression session (`VTCompressionSession`, plan 6B-1 Task 5): pictures in, samples
//! into a sink of its own (the output callback runs on a VideoToolbox thread). Part of `sys`,
//! the only `unsafe` code of `apple/`; **the only place a compression session is created**
//! (`scripts/check-encoder-call-sites.mjs`), and [`VtCompressor::new`] is called only by
//! `apple/encode.rs`, which `open_encoder` reaches through the policy.

use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::Mutex;

use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    CMSampleBuffer, CMTime, CMTimeFlags,
    kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms, kCMSampleAttachmentKey_NotSync,
    kCMTimeInvalid,
};
use objc2_core_video::{
    CVBuffer, CVPixelBufferPool, kCVPixelBufferHeightKey, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
};
use objc2_video_toolbox::{
    VTCompressionSession, VTEncodeInfoFlags, kVTCompressionPropertyKey_AllowFrameReordering,
    kVTCompressionPropertyKey_AllowOpenGOP, kVTCompressionPropertyKey_AllowTemporalCompression,
    kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_ColorPrimaries,
    kVTCompressionPropertyKey_DataRateLimits, kVTCompressionPropertyKey_ExpectedFrameRate,
    kVTCompressionPropertyKey_MaxAllowedFrameQP, kVTCompressionPropertyKey_MaxKeyFrameInterval,
    kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration,
    kVTCompressionPropertyKey_MinAllowedFrameQP, kVTCompressionPropertyKey_ProfileLevel,
    kVTCompressionPropertyKey_Quality, kVTCompressionPropertyKey_RealTime,
    kVTCompressionPropertyKey_TransferFunction,
    kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder,
    kVTCompressionPropertyKey_YCbCrMatrix, kVTEncodeFrameOptionKey_ForceKeyFrame,
    kVTProfileLevel_H264_High_3_0, kVTProfileLevel_H264_High_3_1, kVTProfileLevel_H264_High_3_2,
    kVTProfileLevel_H264_High_4_0, kVTProfileLevel_H264_High_4_1, kVTProfileLevel_H264_High_4_2,
    kVTProfileLevel_H264_High_5_0, kVTProfileLevel_H264_High_5_1, kVTProfileLevel_H264_High_5_2,
    kVTProfileLevel_H264_High_AutoLevel, kVTProfileLevel_HEVC_Main_AutoLevel,
    kVTProfileLevel_HEVC_Main10_AutoLevel,
    kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
};

use super::{
    CvColour, Image, Status, bool_property, boolean, dict, matrix_value, number, primaries_value,
    set_property, string, transfer_value,
};

/// One sample a compression session gave back.
pub(crate) struct Encoded {
    pub status: Status,
    /// The encoder dropped the frame (`kVTEncodeInfo_FrameDropped`) or gave no sample.
    pub dropped: bool,
    /// The tag its picture was sent with.
    pub tag: u64,
    /// The sample's bytes: length-prefixed NAL units.
    pub data: Vec<u8>,
    /// A sample whose bytes could not be read (`status` is 0: no OS status says so).
    pub unreadable: bool,
    /// A sync sample (no `NotSync` attachment).
    pub key: bool,
    /// The decode time stamp as `(value, timescale)`, when the sample has one.
    pub dts: Option<(i64, i32)>,
    /// The `avcC`/`hvcC` atom of the sample's format description.
    pub config: Option<Vec<u8>>,
}

type Sink = Mutex<Vec<Encoded>>;

/// The `avcC` or `hvcC` atom of a sample's format description.
fn config_atom(sample: &CMSampleBuffer) -> Option<Vec<u8>> {
    // SAFETY: a valid sample buffer; CoreMedia's constant key.
    let desc = unsafe { sample.format_description() }?;
    // SAFETY: a valid format description and CoreMedia's constant key.
    let atoms =
        unsafe { desc.extension(kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms) }?;
    let atoms = atoms.downcast::<CFDictionary>().ok()?;
    // SAFETY: the sample description extension atoms are a dictionary of atom names (strings)
    // to their payloads (data); values are type-checked below.
    let atoms: &CFDictionary<CFString, CFType> = unsafe { atoms.cast_unchecked() };
    ["avcC", "hvcC"].iter().find_map(|name| {
        let v = atoms.get(&string(name))?;
        Some(v.downcast::<CFData>().ok()?.to_vec())
    })
}

/// Whether a sample is a sync sample: its first attachment dictionary has no true `NotSync`.
fn is_sync(sample: &CMSampleBuffer) -> bool {
    // SAFETY: a valid sample buffer; no array is created.
    let Some(arr) = (unsafe { sample.sample_attachments_array(false) }) else {
        return true;
    };
    if arr.count() < 1 {
        return true;
    }
    // SAFETY: index 0 exists; CoreMedia's sample attachments array holds dictionaries of
    // string keys, valid while `arr` is.
    let d = unsafe { &*(arr.value_at_index(0) as *const CFDictionary) };
    // SAFETY: as above; the value is type-checked below.
    let d: &CFDictionary<CFString, CFType> = unsafe { d.cast_unchecked() };
    // SAFETY: CoreMedia's constant key.
    let not_sync = d.get(unsafe { kCMSampleAttachmentKey_NotSync });
    !not_sync
        .and_then(|v| v.downcast::<CFBoolean>().ok())
        .is_some_and(|b| b.as_bool())
}

fn copy_out(sample: &CMSampleBuffer) -> Option<Vec<u8>> {
    // SAFETY: a valid sample buffer.
    let block = unsafe { sample.data_buffer() }?;
    // SAFETY: a valid block buffer.
    let len = unsafe { block.data_length() };
    let mut data = vec![0u8; len];
    if len == 0 {
        return Some(data);
    }
    // SAFETY: `data` has room for the block's `len` bytes.
    let s = unsafe { block.copy_data_bytes(0, len, NonNull::from(&mut data[0]).cast()) };
    (s == 0).then_some(data)
}

unsafe extern "C-unwind" fn on_encoded(
    sink: *mut c_void,
    tag: *mut c_void,
    status: Status,
    flags: VTEncodeInfoFlags,
    sample: *mut CMSampleBuffer,
) {
    // SAFETY: `sink` is the `Box<Sink>` the session was made with, alive until the session is
    // invalidated (`VtCompressor::drop`), after which no callback runs.
    let sink = unsafe { &*sink.cast::<Sink>() };
    // SAFETY: a non-null sample is valid for the call.
    let sample = NonNull::new(sample).map(|p| unsafe { p.as_ref() });
    let mut out = Encoded {
        status,
        dropped: flags.contains(VTEncodeInfoFlags::FrameDropped) || sample.is_none(),
        tag: tag as u64,
        data: Vec::new(),
        unreadable: false,
        key: false,
        dts: None,
        config: None,
    };
    if let Some(sample) = sample.filter(|_| status == 0) {
        match copy_out(sample) {
            Some(d) => out.data = d,
            None => out.unreadable = true,
        }
        out.key = is_sync(sample);
        // SAFETY: a valid sample buffer.
        let dts = unsafe { sample.decode_time_stamp() };
        out.dts = dts
            .flags
            .contains(CMTimeFlags::Valid)
            .then_some((dts.value, dts.timescale));
        out.config = config_atom(sample);
    }
    sink.lock().unwrap_or_else(|e| e.into_inner()).push(out);
}

/// The profiles VideoToolbox is asked for: H.264 High at a level (its `level_idc`, one of
/// [`H264_LEVELS`]) or its auto level (`None`); HEVC at its auto level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileLevel {
    H264High(Option<u8>),
    HevcMain,
    HevcMain10,
}

/// The H.264 High levels VideoToolbox names (`kVTProfileLevel_H264_High_3_0` … `_5_2`), as
/// `level_idc`.
pub(crate) const H264_LEVELS: [u8; 9] = [30, 31, 32, 40, 41, 42, 50, 51, 52];

/// The data-rate limit: at most `bytes` in any `seconds`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RateLimit {
    pub bytes: i64,
    pub seconds: f64,
}

/// A compression session property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Prop {
    RealTime(bool),
    AllowFrameReordering(bool),
    AllowTemporalCompression(bool),
    AllowOpenGop(bool),
    MaxKeyFrameInterval(i64),
    MaxKeyFrameIntervalDuration(f64),
    ExpectedFrameRate(f64),
    AverageBitRate(i64),
    DataRateLimits(RateLimit),
    Quality(f64),
    MinFrameQp(i64),
    MaxFrameQp(i64),
    ProfileLevel(ProfileLevel),
    Colour(CvColour),
}

impl Prop {
    /// The property's name in errors (`details.property`).
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Prop::RealTime(_) => "realTime",
            Prop::AllowFrameReordering(_) => "allowFrameReordering",
            Prop::AllowTemporalCompression(_) => "allowTemporalCompression",
            Prop::AllowOpenGop(_) => "allowOpenGop",
            Prop::MaxKeyFrameInterval(_) => "maxKeyFrameInterval",
            Prop::MaxKeyFrameIntervalDuration(_) => "maxKeyFrameIntervalDuration",
            Prop::ExpectedFrameRate(_) => "expectedFrameRate",
            Prop::AverageBitRate(_) => "averageBitRate",
            Prop::DataRateLimits(_) => "dataRateLimits",
            Prop::Quality(_) => "quality",
            Prop::MinFrameQp(_) => "minAllowedFrameQp",
            Prop::MaxFrameQp(_) => "maxAllowedFrameQp",
            Prop::ProfileLevel(_) => "profileLevel",
            Prop::Colour(_) => "colour",
        }
    }
}

/// Sets `p` on `s`.
fn apply(s: &VTCompressionSession, p: Prop) -> Result<(), Status> {
    let f64n = objc2_core_foundation::CFNumber::new_f64;
    // SAFETY: VideoToolbox's constant keys and values, valid for the process.
    let k = unsafe {
        match p {
            Prop::RealTime(_) => kVTCompressionPropertyKey_RealTime,
            Prop::AllowFrameReordering(_) => kVTCompressionPropertyKey_AllowFrameReordering,
            Prop::AllowTemporalCompression(_) => kVTCompressionPropertyKey_AllowTemporalCompression,
            Prop::AllowOpenGop(_) => kVTCompressionPropertyKey_AllowOpenGOP,
            Prop::MaxKeyFrameInterval(_) => kVTCompressionPropertyKey_MaxKeyFrameInterval,
            Prop::MaxKeyFrameIntervalDuration(_) => {
                kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration
            }
            Prop::ExpectedFrameRate(_) => kVTCompressionPropertyKey_ExpectedFrameRate,
            Prop::AverageBitRate(_) => kVTCompressionPropertyKey_AverageBitRate,
            Prop::DataRateLimits(_) => kVTCompressionPropertyKey_DataRateLimits,
            Prop::Quality(_) => kVTCompressionPropertyKey_Quality,
            Prop::MinFrameQp(_) => kVTCompressionPropertyKey_MinAllowedFrameQP,
            Prop::MaxFrameQp(_) => kVTCompressionPropertyKey_MaxAllowedFrameQP,
            Prop::ProfileLevel(_) => kVTCompressionPropertyKey_ProfileLevel,
            Prop::Colour(_) => kVTCompressionPropertyKey_ColorPrimaries,
        }
    };
    match p {
        Prop::RealTime(v)
        | Prop::AllowFrameReordering(v)
        | Prop::AllowTemporalCompression(v)
        | Prop::AllowOpenGop(v) => set_property(s, k, boolean(v)),
        Prop::MaxKeyFrameInterval(v)
        | Prop::AverageBitRate(v)
        | Prop::MinFrameQp(v)
        | Prop::MaxFrameQp(v) => set_property(s, k, &number(v)),
        Prop::MaxKeyFrameIntervalDuration(v) | Prop::ExpectedFrameRate(v) | Prop::Quality(v) => {
            set_property(s, k, &f64n(v))
        }
        Prop::DataRateLimits(l) => {
            let (bytes, seconds) = (number(l.bytes), f64n(l.seconds));
            let pair = CFArray::<CFType>::from_objects(&[&bytes, &seconds]);
            set_property(s, k, &pair)
        }
        Prop::ProfileLevel(l) => {
            // SAFETY: VideoToolbox's constant values.
            let v = unsafe {
                match l {
                    ProfileLevel::H264High(None) => kVTProfileLevel_H264_High_AutoLevel,
                    ProfileLevel::H264High(Some(30)) => kVTProfileLevel_H264_High_3_0,
                    ProfileLevel::H264High(Some(31)) => kVTProfileLevel_H264_High_3_1,
                    ProfileLevel::H264High(Some(32)) => kVTProfileLevel_H264_High_3_2,
                    ProfileLevel::H264High(Some(40)) => kVTProfileLevel_H264_High_4_0,
                    ProfileLevel::H264High(Some(41)) => kVTProfileLevel_H264_High_4_1,
                    ProfileLevel::H264High(Some(42)) => kVTProfileLevel_H264_High_4_2,
                    ProfileLevel::H264High(Some(50)) => kVTProfileLevel_H264_High_5_0,
                    ProfileLevel::H264High(Some(51)) => kVTProfileLevel_H264_High_5_1,
                    ProfileLevel::H264High(Some(52)) => kVTProfileLevel_H264_High_5_2,
                    // `kVTParameterErr`: a level VideoToolbox does not name.
                    ProfileLevel::H264High(Some(_)) => return Err(-12902),
                    ProfileLevel::HevcMain => kVTProfileLevel_HEVC_Main_AutoLevel,
                    ProfileLevel::HevcMain10 => kVTProfileLevel_HEVC_Main10_AutoLevel,
                }
            };
            set_property(s, k, v)
        }
        Prop::Colour(c) => {
            // SAFETY: VideoToolbox's constant keys.
            let (kt, km) = unsafe {
                (
                    kVTCompressionPropertyKey_TransferFunction,
                    kVTCompressionPropertyKey_YCbCrMatrix,
                )
            };
            if let Some(v) = c.primaries {
                set_property(s, k, primaries_value(v))?;
            }
            if let Some(v) = c.transfer {
                set_property(s, kt, transfer_value(v))?;
            }
            match c.matrix {
                Some(v) => set_property(s, km, matrix_value(v)),
                None => Ok(()),
            }
        }
    }
}

/// A `VTCompressionSession` delivering samples into its own sink.
pub(crate) struct VtCompressor {
    session: CFRetained<VTCompressionSession>,
    sink: Box<Sink>,
    width: usize,
    height: usize,
    pixel_format: u32,
}

// SAFETY: the session may be used from any thread one call at a time (`&mut self` for encode
// and complete); the sink is a `Mutex`.
unsafe impl Send for VtCompressor {}

fn time(value: i64, timescale: i32) -> CMTime {
    CMTime {
        value,
        timescale,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

impl VtCompressor {
    /// A session encoding `codec` (a `CMVideoCodecType`) at `width × height` from
    /// `pixel_format` pictures: hardware preferred when `hardware`, else hardware disabled
    /// (`EnableHardwareAcceleratedVideoEncoder` false, VideoToolbox's software encoder).
    pub(crate) fn new(
        width: usize,
        height: usize,
        codec: u32,
        pixel_format: u32,
        hardware: bool,
    ) -> Result<VtCompressor, Status> {
        let (w, h) = (
            i32::try_from(width).map_err(|_| -12902)?,
            i32::try_from(height).map_err(|_| -12902)?,
        );
        // SAFETY: VideoToolbox's and CoreVideo's constant keys.
        let (hw, pf, wk, hk, io) = unsafe {
            (
                kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferWidthKey,
                kCVPixelBufferHeightKey,
                kCVPixelBufferIOSurfacePropertiesKey,
            )
        };
        let spec = dict(&[(hw, boolean(hardware))]);
        let attrs = dict(&[
            (pf, &number(pixel_format as i64)),
            (wk, &number(w as i64)),
            (hk, &number(h as i64)),
            (io, &dict(&[])),
        ]);
        let sink: Box<Sink> = Box::new(Mutex::new(Vec::new()));
        let mut out: *mut VTCompressionSession = ptr::null_mut();
        // SAFETY: valid dictionaries; `on_encoded` gets the boxed sink, which the session
        // outlives only after `invalidate` (Drop); `out` is writable.
        let status = unsafe {
            VTCompressionSession::create(
                None,
                w,
                h,
                codec,
                Some(&spec),
                Some(&attrs),
                None,
                Some(on_encoded),
                (&raw const *sink).cast_mut().cast(),
                NonNull::from(&mut out),
            )
        };
        // SAFETY: a session given back is at +1, whatever the status.
        let session = NonNull::new(out).map(|p| unsafe { CFRetained::from_raw(p) });
        match session {
            Some(session) if status == 0 => Ok(VtCompressor {
                session,
                sink,
                width,
                height,
                pixel_format,
            }),
            Some(session) => {
                // A session given back with an error is still ours to release, and invalidated
                // before its sink is freed (no callback may run after this function returns).
                // SAFETY: a valid session; invalidating it is always allowed.
                unsafe { session.invalidate() };
                Err(status)
            }
            None => Err(if status == 0 { -12902 } else { status }),
        }
    }

    /// Whether the session encodes on hardware (`UsingHardwareAcceleratedVideoEncoder`; asked
    /// for hardware, VideoToolbox may still give a software encoder). `None` when the session
    /// does not answer.
    pub(crate) fn hardware(&self) -> Option<bool> {
        // SAFETY: VideoToolbox's constant key.
        let key = unsafe { kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder };
        bool_property(&self.session, key)
    }

    /// Sets a property; the error names it.
    pub(crate) fn set(&self, p: Prop) -> Result<(), (&'static str, Status)> {
        apply(&self.session, p).map_err(|status| (p.name(), status))
    }

    /// A picture to fill and encode: from the session's pool, else a new IOSurface-backed
    /// buffer of the session's size and format.
    pub(crate) fn picture(&self) -> Result<Image, Status> {
        // SAFETY: a valid session; the pool is retained.
        if let Some(pool) = unsafe { self.session.pixel_buffer_pool() } {
            let mut out: *mut CVBuffer = ptr::null_mut();
            // SAFETY: a valid pool; `out` is writable.
            let s = unsafe {
                CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut out))
            };
            if let Some(p) = NonNull::new(out).filter(|_| s == 0) {
                // SAFETY: returned at +1.
                return Ok(Image(unsafe { CFRetained::from_raw(p) }));
            }
        }
        Image::create(self.width, self.height, self.pixel_format)
    }

    /// Encodes `image` at `at` for `duration` (`(value, timescale)`), as a keyframe when
    /// `key`; its sample reaches the sink tagged `tag`.
    pub(crate) fn encode(
        &mut self,
        image: &Image,
        at: (i64, i32),
        duration: (i64, i32),
        key: bool,
        tag: u64,
    ) -> Result<(), Status> {
        // SAFETY: VideoToolbox's constant key.
        let force = unsafe { kVTEncodeFrameOptionKey_ForceKeyFrame };
        let props = key.then(|| dict(&[(force, boolean(true))]));
        // SAFETY: a valid session, pixel buffer and dictionary; the tag is an integer carried
        // as a pointer, never dereferenced.
        let s = unsafe {
            self.session.encode_frame(
                &image.0,
                time(at.0, at.1),
                time(duration.0, duration.1),
                props.as_deref(),
                tag as *mut c_void,
                ptr::null_mut(),
            )
        };
        if s == 0 { Ok(()) } else { Err(s) }
    }

    /// Emits every sample up to `until` (`(value, timescale)`, all when `None`) before
    /// returning; encoding may go on afterwards.
    pub(crate) fn complete(&mut self, until: Option<(i64, i32)>) -> Result<(), Status> {
        // SAFETY: CoreMedia's constant time.
        let t = until.map_or(unsafe { kCMTimeInvalid }, |(v, s)| time(v, s));
        // SAFETY: a valid session.
        match unsafe { self.session.complete_frames(t) } {
            0 => Ok(()),
            s => Err(s),
        }
    }

    /// The samples delivered since the last call.
    pub(crate) fn take(&self) -> Vec<Encoded> {
        std::mem::take(&mut *self.sink.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for VtCompressor {
    fn drop(&mut self) {
        // SAFETY: after this no callback touches the sink, which is dropped next.
        unsafe { self.session.invalidate() }
    }
}
