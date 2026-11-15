//! The decompression session (`VTDecompressionSession`): frames into a sink of its own,
//! synchronously. Part of `sys`, the only `unsafe` code of `apple/`.

use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::Mutex;

use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMBlockBuffer, CMSampleBuffer, kCMBlockBufferAssureMemoryNowFlag};
use objc2_core_video::{
    CVBuffer, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey,
};
use objc2_video_toolbox::{
    VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord,
    VTDecompressionSession, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder,
    kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder,
};

use super::{FormatDesc, Image, Status, bool_property, boolean, dict, number};

/// One frame a decompression session gave back.
pub(crate) struct Output {
    pub status: Status,
    /// The decoder dropped the frame (`kVTDecodeInfo_FrameDropped`).
    pub dropped: bool,
    /// The tag its packet was sent with.
    pub tag: u64,
    pub image: Option<Image>,
}

/// Where the output callback puts frames (it may run on a VideoToolbox thread).
type Sink = Mutex<Vec<Output>>;

unsafe extern "C-unwind" fn on_output(
    sink: *mut c_void,
    tag: *mut c_void,
    status: Status,
    flags: VTDecodeInfoFlags,
    image: *mut CVBuffer,
    _pts: objc2_core_media::CMTime,
    _duration: objc2_core_media::CMTime,
) {
    // SAFETY: `sink` is the `Box<Sink>` the session was made with, alive until the session is
    // invalidated (`Decompressor::drop`), after which no callback runs.
    let sink = unsafe { &*sink.cast::<Sink>() };
    // SAFETY: a non-null image is a pixel buffer valid for the call; retaining keeps it.
    let image = NonNull::new(image).map(|p| Image(unsafe { CFRetained::retain(p) }));
    let out = Output {
        status,
        dropped: flags.contains(VTDecodeInfoFlags::FrameDropped),
        tag: tag as u64,
        image,
    };
    sink.lock().unwrap_or_else(|e| e.into_inner()).push(out);
}

/// A `VTDecompressionSession` delivering frames into its own sink, synchronously.
pub(crate) struct Decompressor {
    session: CFRetained<VTDecompressionSession>,
    sink: Box<Sink>,
}

// SAFETY: the session may be used from any thread one call at a time (`&mut self` for decode
// and flush); the sink is a `Mutex`.
unsafe impl Send for Decompressor {}

impl Decompressor {
    /// A session for `desc` emitting `pixel_format` buffers, hardware preferred.
    pub(crate) fn new(desc: &FormatDesc, pixel_format: u32) -> Result<Decompressor, Status> {
        // SAFETY: VideoToolbox's and CoreVideo's constant keys.
        let (hw, pf, io) = unsafe {
            (
                kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder,
                kCVPixelBufferPixelFormatTypeKey,
                kCVPixelBufferIOSurfacePropertiesKey,
            )
        };
        let spec = dict(&[(hw, boolean(true))]);
        let attrs = dict(&[(pf, &number(pixel_format as i64)), (io, &dict(&[]))]);
        let sink: Box<Sink> = Box::new(Mutex::new(Vec::new()));
        let record = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(on_output),
            decompressionOutputRefCon: (&raw const *sink).cast_mut().cast(),
        };
        let mut out: *mut VTDecompressionSession = ptr::null_mut();
        // SAFETY: valid description and dictionaries; `record` points at the sink, which the
        // session outlives only after `invalidate` (Drop); `out` is writable.
        let status = unsafe {
            VTDecompressionSession::create(
                None,
                &desc.0,
                Some(&spec),
                Some(&attrs),
                &record,
                NonNull::from(&mut out),
            )
        };
        match NonNull::new(out) {
            Some(p) if status == 0 => Ok(Decompressor {
                // SAFETY: returned at +1.
                session: unsafe { CFRetained::from_raw(p) },
                sink,
            }),
            _ => Err(if status == 0 { -12902 } else { status }),
        }
    }

    /// Decodes one sample synchronously (its frame, if any, reaches the sink before this
    /// returns unless the decoder holds it for reordering).
    pub(crate) fn decode(
        &mut self,
        desc: &FormatDesc,
        bytes: &[u8],
        tag: u64,
    ) -> Result<(), Status> {
        if bytes.is_empty() {
            return Err(-12909); // kVTVideoDecoderBadDataErr
        }
        let mut block: *mut CMBlockBuffer = ptr::null_mut();
        // SAFETY: CoreMedia allocates `bytes.len()` bytes now (`AssureMemoryNow`); `block` is
        // writable.
        let s = unsafe {
            CMBlockBuffer::create_with_memory_block(
                None,
                ptr::null_mut(),
                bytes.len(),
                None,
                ptr::null(),
                0,
                bytes.len(),
                kCMBlockBufferAssureMemoryNowFlag,
                NonNull::from(&mut block),
            )
        };
        let Some(block) = NonNull::new(block).filter(|_| s == 0) else {
            return Err(if s == 0 { -12700 } else { s });
        };
        // SAFETY: returned at +1.
        let block = unsafe { CFRetained::from_raw(block) };
        // SAFETY: `bytes` is readable for its length; the block holds that many bytes.
        let s = unsafe {
            CMBlockBuffer::replace_data_bytes(
                NonNull::from(&bytes[0]).cast(),
                &block,
                0,
                bytes.len(),
            )
        };
        if s != 0 {
            return Err(s);
        }
        let size = bytes.len();
        let mut sample: *mut CMSampleBuffer = ptr::null_mut();
        // SAFETY: one sample of `size` bytes, no timing; `sample` is writable.
        let s = unsafe {
            CMSampleBuffer::create_ready(
                None,
                Some(&block),
                Some(&desc.0),
                1,
                0,
                ptr::null(),
                1,
                &size,
                NonNull::from(&mut sample),
            )
        };
        let Some(sample) = NonNull::new(sample).filter(|_| s == 0) else {
            return Err(if s == 0 { -12730 } else { s });
        };
        // SAFETY: returned at +1.
        let sample = unsafe { CFRetained::from_raw(sample) };
        let mut info = VTDecodeInfoFlags(0);
        // SAFETY: a valid session and sample; the tag is an integer carried as a pointer, never
        // dereferenced; `info` is writable.
        let s = unsafe {
            self.session.decode_frame(
                &sample,
                VTDecodeFrameFlags(0),
                tag as *mut c_void,
                &mut info,
            )
        };
        if s == 0 { Ok(()) } else { Err(s) }
    }

    /// Emits every frame the decoder holds, then waits for them.
    pub(crate) fn finish(&mut self) -> Result<(), Status> {
        // SAFETY: a valid session.
        let s = unsafe { self.session.finish_delayed_frames() };
        // SAFETY: a valid session.
        let w = unsafe { self.session.wait_for_asynchronous_frames() };
        match (s, w) {
            (0, 0) => Ok(()),
            (0, e) | (e, _) => Err(e),
        }
    }

    /// The frames delivered since the last call.
    pub(crate) fn take(&self) -> Vec<Output> {
        std::mem::take(&mut *self.sink.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Whether the session decodes on hardware.
    pub(crate) fn hardware(&self) -> Option<bool> {
        // SAFETY: VideoToolbox's constant key.
        let key = unsafe { kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder };
        bool_property(&self.session, key)
    }

    #[cfg(feature = "testing")]
    /// Tears the session down now: later calls answer `kVTInvalidSessionErr` (what a GPU change
    /// or sleep does; tests use it).
    pub(crate) fn invalidate(&self) {
        // SAFETY: a valid session; invalidating twice is allowed.
        unsafe { self.session.invalidate() }
    }
}

impl Drop for Decompressor {
    fn drop(&mut self) {
        // SAFETY: after this no callback touches the sink, which is dropped next.
        unsafe { self.session.invalidate() }
    }
}
