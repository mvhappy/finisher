//! The VideoToolbox, CoreMedia and CoreVideo calls (macOS), each behind a safe function: the
//! only `unsafe` code of `apple/` (plan 6B-1 Global Constraints). Every handle is a
//! `CFRetained`, so it is released when dropped; a session is invalidated before its output
//! sink goes. Errors are the OS's `OSStatus` numbers, never its strings.
//!
//! Shared by decode and encode: the CF helpers, [`Image`] (a `CVPixelBuffer`, its planes and
//! colour attachments), [`set_property`]/[`bool_property`] on any `VTSession` and the status
//! constants; the decompression session is in `decompress`, the compression session (Task 5)
//! in `compress`.

use std::ptr::{self, NonNull};
use std::sync::Once;

use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::{
    CMFormatDescription, CMVideoFormatDescriptionCreate,
    CMVideoFormatDescriptionCreateFromH264ParameterSets,
    CMVideoFormatDescriptionCreateFromHEVCParameterSets,
};
use objc2_core_video::{
    CVAttachmentMode, CVBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth,
    CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVImageBufferCGColorSpaceKey,
    kCVImageBufferColorPrimaries_EBU_3213, kCVImageBufferColorPrimaries_ITU_R_709_2,
    kCVImageBufferColorPrimaries_ITU_R_2020, kCVImageBufferColorPrimaries_P3_D65,
    kCVImageBufferColorPrimaries_SMPTE_C, kCVImageBufferColorPrimariesKey,
    kCVImageBufferContentLightLevelInfoKey, kCVImageBufferMasteringDisplayColorVolumeKey,
    kCVImageBufferTransferFunction_ITU_R_709_2, kCVImageBufferTransferFunction_ITU_R_2100_HLG,
    kCVImageBufferTransferFunction_Linear, kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ,
    kCVImageBufferTransferFunction_sRGB, kCVImageBufferTransferFunctionKey,
    kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    kCVImageBufferYCbCrMatrix_ITU_R_2020, kCVImageBufferYCbCrMatrixKey,
    kCVPixelBufferIOSurfacePropertiesKey,
};
use objc2_video_toolbox::{
    VTIsHardwareDecodeSupported, VTPixelTransferSession,
    VTRegisterSupplementalVideoDecoderIfAvailable, VTSession, VTSessionCopyProperty,
    VTSessionSetProperty, kVTPixelTransferPropertyKey_DestinationColorPrimaries,
    kVTPixelTransferPropertyKey_DestinationTransferFunction,
    kVTPixelTransferPropertyKey_DestinationYCbCrMatrix,
};

mod compress;
mod decompress;

pub(crate) use compress::{Encoded, H264_LEVELS, ProfileLevel, Prop, RateLimit, VtCompressor};
pub(crate) use decompress::{Decompressor, Output};

/// An `OSStatus` (`noErr` is 0).
pub(crate) type Status = i32;

/// `kVTInvalidSessionErr`: the session was torn down under us (a GPU change, sleep).
pub(crate) const INVALID_SESSION: Status = -12903;
/// `kVTVideoDecoderMalfunctionErr`: the decoder stopped working (a GPU reset).
pub(crate) const MALFUNCTION: Status = -12911;

/// A CF dictionary of string keys (what VideoToolbox's options and attributes are).
pub(crate) fn dict(pairs: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary> {
    let keys: Vec<&CFString> = pairs.iter().map(|p| p.0).collect();
    let values: Vec<&CFType> = pairs.iter().map(|p| p.1).collect();
    let d = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    // SAFETY: a `CFDictionary<CFString, CFType>` is a CFDictionary; only its static key and
    // value types are erased.
    unsafe { CFRetained::cast_unchecked(d) }
}

pub(crate) fn number(v: i64) -> CFRetained<CFNumber> {
    CFNumber::new_i64(v)
}

pub(crate) fn boolean(v: bool) -> &'static CFBoolean {
    CFBoolean::new(v)
}

pub(crate) fn data(bytes: &[u8]) -> CFRetained<CFData> {
    CFData::from_bytes(bytes)
}

pub(crate) fn string(s: &str) -> CFRetained<CFString> {
    CFString::from_str(s)
}

/// A video format description (`CMVideoFormatDescription`).
pub(crate) struct FormatDesc(CFRetained<CMFormatDescription>);

// SAFETY: a format description is immutable once made and CoreMedia retains and releases
// atomically, so it may be used from any thread.
unsafe impl Send for FormatDesc {}

impl FormatDesc {
    /// From H.264 parameter sets (SPS, PPS, SPS extension NAL units, emulation prevention kept)
    /// and the length prefix's size.
    pub(crate) fn h264(sets: &[&[u8]], nal_len: i32) -> Result<FormatDesc, Status> {
        Self::from_sets(sets, nal_len, false)
    }

    /// From HEVC parameter sets (VPS, SPS, PPS and SEI NAL units).
    pub(crate) fn hevc(sets: &[&[u8]], nal_len: i32) -> Result<FormatDesc, Status> {
        Self::from_sets(sets, nal_len, true)
    }

    fn from_sets(sets: &[&[u8]], nal_len: i32, hevc: bool) -> Result<FormatDesc, Status> {
        if sets.is_empty() || sets.iter().any(|s| s.is_empty()) {
            return Err(-12710); // kCMFormatDescriptionError_InvalidParameter
        }
        let mut ptrs: Vec<NonNull<u8>> = sets
            .iter()
            .map(|s| NonNull::from(&s[0]).cast::<u8>())
            .collect();
        let mut sizes: Vec<usize> = sets.iter().map(|s| s.len()).collect();
        let mut out: *const CMFormatDescription = ptr::null();
        let (p, n, o) = (
            NonNull::from(&mut ptrs[0]),
            NonNull::from(&mut sizes[0]),
            NonNull::from(&mut out),
        );
        // SAFETY: `ptrs` and `sizes` hold `sets.len()` entries, each pointer to `sizes[i]`
        // readable bytes that outlive the call (CoreMedia copies them); `out` is writable.
        let status = unsafe {
            if hevc {
                CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                    None,
                    sets.len(),
                    p,
                    n,
                    nal_len,
                    None,
                    o,
                )
            } else {
                CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    None,
                    sets.len(),
                    p,
                    n,
                    nal_len,
                    o,
                )
            }
        };
        Self::owned(status, out)
    }

    /// For `codec` (a `CMVideoCodecType`) at `width × height`, with sample description
    /// extension atoms (`av1C`, `vpcC`) when the codec takes them.
    pub(crate) fn video(
        codec: u32,
        width: i32,
        height: i32,
        atoms: &[(&str, &[u8])],
    ) -> Result<FormatDesc, Status> {
        let keys: Vec<CFRetained<CFString>> = atoms.iter().map(|a| string(a.0)).collect();
        let values: Vec<CFRetained<CFData>> = atoms.iter().map(|a| data(a.1)).collect();
        let pairs: Vec<(&CFString, &CFType)> = keys
            .iter()
            .zip(&values)
            .map(|(k, v)| (&**k, &***v))
            .collect();
        let table = dict(&pairs);
        let key = string("SampleDescriptionExtensionAtoms");
        let ext = dict(&[(&key, &table)]);
        let mut out: *const CMFormatDescription = ptr::null();
        // SAFETY: `ext` is a valid CFDictionary of CF keys and values; `out` is writable.
        let status = unsafe {
            CMVideoFormatDescriptionCreate(
                None,
                codec,
                width,
                height,
                (!pairs.is_empty()).then_some(&*ext),
                NonNull::from(&mut out),
            )
        };
        Self::owned(status, out)
    }

    fn owned(status: Status, out: *const CMFormatDescription) -> Result<FormatDesc, Status> {
        match NonNull::new(out.cast_mut()) {
            // SAFETY: a CoreMedia Create function returned it at +1 retain count.
            Some(p) if status == 0 => Ok(FormatDesc(unsafe { CFRetained::from_raw(p) })),
            _ => Err(if status == 0 { -12710 } else { status }),
        }
    }
}

/// A `CVPixelBuffer`.
pub(crate) struct Image(CFRetained<CVBuffer>);

// SAFETY: a pixel buffer is reference counted atomically; its pixels are only read under
// `CVPixelBufferLockBaseAddress` and written by VideoToolbox, one thread at a time.
unsafe impl Send for Image {}

/// One plane of a locked [`Image`]: `height` rows of `stride` bytes.
pub(crate) struct PlaneRef<'a> {
    pub data: &'a [u8],
    pub stride: usize,
    pub width: usize,
    pub height: usize,
}

/// One plane of an [`Image`] locked for writing.
pub(crate) struct PlaneMut<'a> {
    pub data: &'a mut [u8],
    pub stride: usize,
    pub height: usize,
}

/// Colour attachments as CoreVideo names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CvPrimaries {
    Bt709,
    Bt2020,
    P3D65,
    Smpte170,
    Ebu3213,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CvTransfer {
    Bt709,
    Pq,
    Hlg,
    Srgb,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CvMatrix {
    Bt709,
    Bt601,
    Bt2020,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct CvColour {
    pub primaries: Option<CvPrimaries>,
    pub transfer: Option<CvTransfer>,
    pub matrix: Option<CvMatrix>,
}

fn primaries_value(p: CvPrimaries) -> &'static CFString {
    // SAFETY: CoreVideo's constant strings, valid for the process.
    unsafe {
        match p {
            CvPrimaries::Bt709 => kCVImageBufferColorPrimaries_ITU_R_709_2,
            CvPrimaries::Bt2020 => kCVImageBufferColorPrimaries_ITU_R_2020,
            CvPrimaries::P3D65 => kCVImageBufferColorPrimaries_P3_D65,
            CvPrimaries::Smpte170 => kCVImageBufferColorPrimaries_SMPTE_C,
            CvPrimaries::Ebu3213 => kCVImageBufferColorPrimaries_EBU_3213,
        }
    }
}

fn transfer_value(t: CvTransfer) -> &'static CFString {
    // SAFETY: CoreVideo's constant strings, valid for the process.
    unsafe {
        match t {
            CvTransfer::Bt709 => kCVImageBufferTransferFunction_ITU_R_709_2,
            CvTransfer::Pq => kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ,
            CvTransfer::Hlg => kCVImageBufferTransferFunction_ITU_R_2100_HLG,
            CvTransfer::Srgb => kCVImageBufferTransferFunction_sRGB,
            CvTransfer::Linear => kCVImageBufferTransferFunction_Linear,
        }
    }
}

fn matrix_value(m: CvMatrix) -> &'static CFString {
    // SAFETY: CoreVideo's constant strings, valid for the process.
    unsafe {
        match m {
            CvMatrix::Bt709 => kCVImageBufferYCbCrMatrix_ITU_R_709_2,
            CvMatrix::Bt601 => kCVImageBufferYCbCrMatrix_ITU_R_601_4,
            CvMatrix::Bt2020 => kCVImageBufferYCbCrMatrix_ITU_R_2020,
        }
    }
}

impl Image {
    /// A new IOSurface-backed pixel buffer of `format` (a `CVPixelFormatType`).
    pub(crate) fn create(width: usize, height: usize, format: u32) -> Result<Image, Status> {
        // SAFETY: CoreVideo's constant key.
        let io = unsafe { kCVPixelBufferIOSurfacePropertiesKey };
        let attrs = dict(&[(io, &dict(&[]))]);
        let mut out: *mut CVBuffer = ptr::null_mut();
        // SAFETY: `attrs` is a valid dictionary; `out` is writable.
        let status = unsafe {
            CVPixelBufferCreate(
                None,
                width,
                height,
                format,
                Some(&attrs),
                NonNull::from(&mut out),
            )
        };
        match NonNull::new(out) {
            // SAFETY: `CVPixelBufferCreate` returned it at +1.
            Some(p) if status == 0 => Ok(Image(unsafe { CFRetained::from_raw(p) })),
            _ => Err(if status == 0 { -6661 } else { status }), // kCVReturnInvalidArgument
        }
    }

    pub(crate) fn width(&self) -> usize {
        CVPixelBufferGetWidth(&self.0)
    }

    pub(crate) fn height(&self) -> usize {
        CVPixelBufferGetHeight(&self.0)
    }

    /// Its `CVPixelFormatType` (`'420v'`, `'x420'`, …).
    pub(crate) fn format(&self) -> u32 {
        CVPixelBufferGetPixelFormatType(&self.0)
    }

    /// Sets the colour attachments a pixel transfer reads (and the HDR metadata, in their SEI
    /// byte layouts: 24 bytes of mastering display, 4 of content light level).
    pub(crate) fn set_colour(&self, c: &CvColour, mastering: Option<&[u8]>, light: Option<&[u8]>) {
        let mode = CVAttachmentMode::ShouldPropagate;
        // A decoder that found no colour in the stream attaches a guessed colour space, which
        // ColorSync would read over the tags set here.
        // SAFETY: CoreVideo's constant key.
        self.0
            .remove_attachment(unsafe { kCVImageBufferCGColorSpaceKey });
        self.0.remove_attachment(&string("ColorInfoGuessedBy"));
        // SAFETY: CoreVideo's constant keys and values; the values are CF objects of the type
        // each key takes (strings, data), retained by the buffer.
        unsafe {
            if let Some(p) = c.primaries {
                self.0
                    .set_attachment(kCVImageBufferColorPrimariesKey, primaries_value(p), mode);
            }
            if let Some(t) = c.transfer {
                self.0
                    .set_attachment(kCVImageBufferTransferFunctionKey, transfer_value(t), mode);
            }
            if let Some(m) = c.matrix {
                self.0
                    .set_attachment(kCVImageBufferYCbCrMatrixKey, matrix_value(m), mode);
            }
            if let Some(b) = mastering {
                self.0
                    .set_attachment(kCVImageBufferMasteringDisplayColorVolumeKey, &data(b), mode);
            }
            if let Some(b) = light {
                self.0
                    .set_attachment(kCVImageBufferContentLightLevelInfoKey, &data(b), mode);
            }
        }
    }

    /// Runs `f` over the planes while the buffer is locked for reading.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&[PlaneRef<'_>]) -> T) -> Result<T, Status> {
        let flags = CVPixelBufferLockFlags::ReadOnly;
        // SAFETY: a valid pixel buffer, unlocked below with the same flags.
        let status = unsafe { CVPixelBufferLockBaseAddress(&self.0, flags) };
        if status != 0 {
            return Err(status);
        }
        let count = CVPixelBufferGetPlaneCount(&self.0);
        let mut planes = Vec::with_capacity(count);
        let mut bad = false;
        for i in 0..count {
            let base = CVPixelBufferGetBaseAddressOfPlane(&self.0, i).cast::<u8>();
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&self.0, i);
            let height = CVPixelBufferGetHeightOfPlane(&self.0, i);
            let width = CVPixelBufferGetWidthOfPlane(&self.0, i);
            if base.is_null() {
                bad = true;
                break;
            }
            // SAFETY: while locked, plane `i` is `height` rows of `stride` bytes at `base`,
            // readable until the unlock below (the slices do not outlive `f`).
            let data = unsafe { std::slice::from_raw_parts(base, stride * height) };
            planes.push(PlaneRef {
                data,
                stride,
                width,
                height,
            });
        }
        let out = (!bad).then(|| f(&planes));
        drop(planes);
        // SAFETY: locked above with these flags.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0, flags) };
        out.ok_or(-6660) // kCVReturnError
    }
}

impl Image {
    /// Runs `f` over the planes while the buffer is locked for writing.
    pub(crate) fn write<T>(&self, f: impl FnOnce(&mut [PlaneMut<'_>]) -> T) -> Result<T, Status> {
        let flags = CVPixelBufferLockFlags(0);
        // SAFETY: a valid pixel buffer, unlocked below with the same flags.
        let status = unsafe { CVPixelBufferLockBaseAddress(&self.0, flags) };
        if status != 0 {
            return Err(status);
        }
        let count = CVPixelBufferGetPlaneCount(&self.0);
        let mut planes = Vec::with_capacity(count);
        let mut bad = false;
        for i in 0..count {
            let base = CVPixelBufferGetBaseAddressOfPlane(&self.0, i).cast::<u8>();
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&self.0, i);
            let height = CVPixelBufferGetHeightOfPlane(&self.0, i);
            if base.is_null() {
                bad = true;
                break;
            }
            // SAFETY: while locked, plane `i` is `height` rows of `stride` bytes at `base`,
            // writable by this thread alone until the unlock below (the planes are disjoint and
            // the slices do not outlive `f`).
            let data = unsafe { std::slice::from_raw_parts_mut(base, stride * height) };
            planes.push(PlaneMut {
                data,
                stride,
                height,
            });
        }
        let out = (!bad).then(|| f(&mut planes));
        drop(planes);
        // SAFETY: locked above with these flags.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0, flags) };
        out.ok_or(-6660) // kCVReturnError
    }
}

/// A pixel transfer session converting to 8-bit BT.709 SDR (spec §10.1: the OS's tone
/// mapping for HDR sources).
pub(crate) struct Transfer(CFRetained<VTPixelTransferSession>);

// SAFETY: a VideoToolbox session may be used from any thread, one call at a time (`&mut`).
unsafe impl Send for Transfer {}

impl Transfer {
    pub(crate) fn to_bt709() -> Result<Transfer, Status> {
        let mut out: *mut VTPixelTransferSession = ptr::null_mut();
        // SAFETY: `out` is writable.
        let status = unsafe { VTPixelTransferSession::create(None, NonNull::from(&mut out)) };
        let session = match NonNull::new(out) {
            // SAFETY: returned at +1.
            Some(p) if status == 0 => unsafe { CFRetained::from_raw(p) },
            _ => return Err(if status == 0 { -12902 } else { status }),
        };
        let t = Transfer(session);
        // SAFETY: VideoToolbox's constant keys.
        let (kp, kt, km) = unsafe {
            (
                kVTPixelTransferPropertyKey_DestinationColorPrimaries,
                kVTPixelTransferPropertyKey_DestinationTransferFunction,
                kVTPixelTransferPropertyKey_DestinationYCbCrMatrix,
            )
        };
        set_property(&t.0, kp, primaries_value(CvPrimaries::Bt709))?;
        set_property(&t.0, kt, transfer_value(CvTransfer::Bt709))?;
        set_property(&t.0, km, matrix_value(CvMatrix::Bt709))?;
        Ok(t)
    }

    pub(crate) fn run(&mut self, src: &Image, dst: &Image) -> Result<(), Status> {
        // SAFETY: two valid pixel buffers; the session is used by one thread (`&mut`).
        match unsafe { self.0.transfer_image(&src.0, &dst.0) } {
            0 => Ok(()),
            s => Err(s),
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        // SAFETY: a valid session, torn down once before its release.
        unsafe { self.0.invalidate() }
    }
}

/// Sets a session property.
pub(crate) fn set_property(
    session: &VTSession,
    key: &CFString,
    value: &CFType,
) -> Result<(), Status> {
    // SAFETY: a valid session, key and value; VideoToolbox retains what it keeps.
    match unsafe { VTSessionSetProperty(session, key, Some(value)) } {
        0 => Ok(()),
        s => Err(s),
    }
}

/// A session property: the status of the read and the value, if one came back.
fn copy_property(session: &VTSession, key: &CFString) -> (Status, Option<CFRetained<CFType>>) {
    let mut out: *const CFType = ptr::null();
    // SAFETY: `out` receives a +1 CF object or stays null.
    let status = unsafe { VTSessionCopyProperty(session, key, None, (&raw mut out).cast()) };
    // SAFETY: returned at +1 by a Copy function.
    let v = NonNull::new(out.cast_mut()).map(|p| unsafe { CFRetained::<CFType>::from_raw(p) });
    (status, v)
}

/// A boolean session property (`None` when the session does not answer it).
pub(crate) fn bool_property(session: &VTSession, key: &CFString) -> Option<bool> {
    let (status, v) = copy_property(session, key);
    let b = v?.downcast::<CFBoolean>().ok()?;
    (status == 0).then(|| b.as_bool())
}

/// Whether `session` still answers a read of `key` (one the OS tore down does not).
pub(crate) fn answers(session: &VTSession, key: &CFString) -> bool {
    copy_property(session, key).0 == 0
}

/// Registers the supplemental VP9 decoder (once per process; spec §6.2).
pub(crate) fn register_vp9() {
    static ONCE: Once = Once::new();
    // SAFETY: a plain call with a codec type.
    ONCE.call_once(|| unsafe {
        VTRegisterSupplementalVideoDecoderIfAvailable(u32::from_be_bytes(*b"vp09"))
    });
}

/// Whether this machine decodes `codec` (a `CMVideoCodecType`) in hardware.
pub(crate) fn hardware_decode(codec: u32) -> bool {
    // SAFETY: a plain query.
    unsafe { VTIsHardwareDecodeSupported(codec) }
}

/// Whether this process runs in a VM (`sysctl kern.hv_vmm_present`), `None` when the sysctl
/// cannot be read (tests: the AV1 gate's true path is pinned only off a VM).
#[cfg(feature = "testing")]
pub(crate) fn vmm_present() -> Option<bool> {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }
    let mut value: c_int = 0;
    let mut len = size_of::<c_int>();
    // SAFETY: a NUL-terminated name; `value` is writable for `len` bytes; nothing is written.
    let rc = unsafe {
        sysctlbyname(
            c"kern.hv_vmm_present".as_ptr(),
            (&raw mut value).cast(),
            &mut len,
            ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len == size_of::<c_int>()).then_some(value != 0)
}
