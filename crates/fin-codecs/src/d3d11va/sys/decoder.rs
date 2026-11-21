//! The D3D11 video decoder calls (6B-2 Task 12): `CreateVideoDecoder`, and per picture
//! `DecoderBeginFrame`, `GetDecoderBuffer`/`ReleaseDecoderBuffer`, `SubmitDecoderBuffers` and
//! `DecoderEndFrame` on the device's video context. The buffers' bytes come from the portable
//! filling (`d3d11va/dxva/`); this copies them into the driver's memory.

use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_VIDEO_DECODER_BUFFER_BITSTREAM, D3D11_VIDEO_DECODER_BUFFER_DESC,
    D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS, D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL,
    D3D11_VIDEO_DECODER_BUFFER_TYPE, D3D11_VIDEO_DECODER_CONFIG, D3D11_VIDEO_DECODER_DESC,
    ID3D11VideoContext, ID3D11VideoDecoder, ID3D11VideoDecoderOutputView, ID3D11VideoDevice,
};

use fin_core::CoreError;
use serde_json::json;

use super::super::dxva::BufferKind;
use super::super::{BACKEND, hr_error};

/// `E_PENDING` (0x8000000A): the `windows` 0.62 crate has no constant for it.
const E_PENDING: i32 = 0x8000_000A_u32 as i32;

fn err(e: windows::core::Error, call: &str) -> CoreError {
    hr_error(e.code().0, call)
}

fn kind(k: BufferKind) -> D3D11_VIDEO_DECODER_BUFFER_TYPE {
    match k {
        BufferKind::PictureParameters => D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS,
        BufferKind::SliceControl => D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL,
        BufferKind::Bitstream => D3D11_VIDEO_DECODER_BUFFER_BITSTREAM,
    }
}

/// A decoder for `desc` with `config` (one of the device's own configs for `desc`).
pub(super) fn create(
    video: &ID3D11VideoDevice,
    desc: &D3D11_VIDEO_DECODER_DESC,
    config: &D3D11_VIDEO_DECODER_CONFIG,
) -> Result<ID3D11VideoDecoder, CoreError> {
    // SAFETY: a live video device; a description and a config it gave for it.
    unsafe { video.CreateVideoDecoder(desc, config) }.map_err(|e| err(e, "CreateVideoDecoder"))
}

/// `DecoderBeginFrame`: `Ok(false)` for `E_PENDING`.
pub(super) fn begin(
    ctx: &ID3D11VideoContext,
    dec: &ID3D11VideoDecoder,
    view: &ID3D11VideoDecoderOutputView,
) -> Result<bool, CoreError> {
    // SAFETY: a live decoder and an output view of its texture array, made for its profile; no
    // content key (clear bitstreams).
    match unsafe { ctx.DecoderBeginFrame(dec, view, 0, None) } {
        Ok(()) => Ok(true),
        Err(e) if e.code().0 == E_PENDING => Ok(false),
        Err(e) => Err(err(e, "DecoderBeginFrame")),
    }
}

/// Copies `data` into the decoder's buffer of type `k`; the size the buffer holds.
fn put(
    ctx: &ID3D11VideoContext,
    dec: &ID3D11VideoDecoder,
    k: BufferKind,
    data: &[u8],
) -> Result<u32, CoreError> {
    let ty = kind(k);
    let mut size = 0u32;
    let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: a live decoder inside a begun frame; valid out-pointers for the buffer's size and
    // memory, which stay the driver's until `ReleaseDecoderBuffer`.
    unsafe { ctx.GetDecoderBuffer(dec, ty, &mut size, &mut ptr) }
        .map_err(|e| err(e, "GetDecoderBuffer"))?;
    let fits = !ptr.is_null() && data.len() <= size as usize;
    if fits {
        // SAFETY: `ptr` is the driver's buffer of `size` bytes, at least `data.len()`; the two
        // do not overlap (one is ours).
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast::<u8>(), data.len()) };
    }
    // SAFETY: the buffer got above, released once.
    let released = unsafe { ctx.ReleaseDecoderBuffer(dec, ty) };
    if ptr.is_null() {
        return Err(hr_error(E_POINTER.0, "GetDecoderBuffer"));
    }
    if !fits {
        return Err(CoreError::new(
            "DECODE_FAILED",
            "the decoder's buffer is smaller than the picture's data",
        )
        .with_details(json!({
            "backend": BACKEND, "reason": "bufferTooSmall", "buffer": k,
            "bytes": data.len(), "size": size,
        })));
    }
    released.map_err(|e| err(e, "ReleaseDecoderBuffer"))?;
    Ok(data.len() as u32)
}

/// Copies each buffer in and submits them together.
pub(super) fn submit(
    ctx: &ID3D11VideoContext,
    dec: &ID3D11VideoDecoder,
    buffers: &[(BufferKind, &[u8])],
) -> Result<(), CoreError> {
    let mut descs = Vec::with_capacity(buffers.len());
    for &(k, data) in buffers {
        let size = put(ctx, dec, k, data)?;
        descs.push(D3D11_VIDEO_DECODER_BUFFER_DESC {
            BufferType: kind(k),
            DataSize: size,
            ..Default::default()
        });
    }
    // SAFETY: a live decoder inside a begun frame; each description names a buffer filled and
    // released above, by its type and size.
    unsafe { ctx.SubmitDecoderBuffers(dec, &descs) }.map_err(|e| err(e, "SubmitDecoderBuffers"))
}

pub(super) fn end(ctx: &ID3D11VideoContext, dec: &ID3D11VideoDecoder) -> Result<(), CoreError> {
    // SAFETY: a live decoder with a begun frame.
    unsafe { ctx.DecoderEndFrame(dec) }.map_err(|e| err(e, "DecoderEndFrame"))
}
