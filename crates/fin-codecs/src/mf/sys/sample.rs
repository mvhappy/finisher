//! Samples: packets in, pictures and packets out. A picture is either in a D3D11 texture
//! (`IMFDXGIBuffer`: a hardware-accelerated MFT's output, copied out by [`D3d::copy_planes`])
//! or in system memory (a contiguous NV12/P010 buffer at the output type's stride).

use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIBuffer, IMFMediaBuffer, IMFSample, MFSampleExtension_CleanPoint,
    MFSampleExtension_DecodeTimestamp,
};
use windows::core::Interface;

use super::com::{Hr, Mfplat};
use super::d3d::D3d;

fn hr(e: windows::core::Error) -> Hr {
    e.code().0
}

/// A sample holding a copy of `data`, at `time` for `duration` (100 ns units by convention;
/// the decoder passes a packet's pts through unchanged), marked a clean point when `key`.
pub(crate) fn input(
    mf: &Mfplat,
    data: &[u8],
    time: i64,
    duration: i64,
    key: bool,
) -> Result<IMFSample, Hr> {
    let len = u32::try_from(data.len()).map_err(|_| windows::Win32::Foundation::E_INVALIDARG.0)?;
    let b = mf.memory_buffer(len.max(1))?;
    let (mut p, mut max) = (std::ptr::null_mut(), 0u32);
    // SAFETY: a fresh buffer of `len` bytes, locked once and unlocked below.
    unsafe { b.Lock(&mut p, Some(&mut max), None) }.map_err(hr)?;
    if (max as usize) < data.len() || p.is_null() {
        // SAFETY: locked above.
        let _ = unsafe { b.Unlock() };
        return Err(windows::Win32::Foundation::E_UNEXPECTED.0);
    }
    // SAFETY: `p` points at `max ≥ data.len()` writable bytes while locked.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len()) };
    // SAFETY: locked above.
    unsafe { b.Unlock() }.map_err(hr)?;
    // SAFETY: within the buffer's length.
    unsafe { b.SetCurrentLength(len) }.map_err(hr)?;
    let s = mf.sample()?;
    // SAFETY: a live sample and buffer; plain attribute writes.
    unsafe {
        s.AddBuffer(&b).map_err(hr)?;
        s.SetSampleTime(time).map_err(hr)?;
        if duration > 0 {
            s.SetSampleDuration(duration).map_err(hr)?;
        }
        if key {
            s.SetUINT32(&MFSampleExtension_CleanPoint, 1).map_err(hr)?;
        }
    }
    Ok(s)
}

/// A sample holding `nv12` (a tight NV12 picture of `w` × `h`) in a D3D11 texture of `d3d`'s
/// device, at `time` for `duration`: for a hardware encoder MFT that takes only textures.
pub(crate) fn texture_input(
    mf: &Mfplat,
    d3d: &D3d,
    nv12: &[u8],
    (w, h): (u32, u32),
    time: i64,
    duration: i64,
) -> Result<IMFSample, Hr> {
    let tex = d3d.nv12_texture(nv12, w, h)?;
    let b = mf.surface_buffer(&tex)?;
    let s = mf.sample()?;
    // SAFETY: a live sample and buffer; plain attribute writes.
    unsafe {
        s.AddBuffer(&b).map_err(hr)?;
        s.SetSampleTime(time).map_err(hr)?;
        s.SetSampleDuration(duration.max(1)).map_err(hr)?;
    }
    Ok(s)
}

/// A sample's time, if it has one.
pub(crate) fn time(s: &IMFSample) -> Option<i64> {
    // SAFETY: a live sample.
    unsafe { s.GetSampleTime() }.ok()
}

/// Whether the sample is a clean point (an encoder's keyframe).
pub(crate) fn clean_point(s: &IMFSample) -> bool {
    // SAFETY: a live sample.
    unsafe { s.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0
}

/// The decode time an encoder put on a sample (`MFSampleExtension_DecodeTimestamp`).
pub(crate) fn decode_time(s: &IMFSample) -> Option<i64> {
    // SAFETY: a live sample.
    unsafe { s.GetUINT64(&MFSampleExtension_DecodeTimestamp) }
        .ok()
        .map(|v| v as i64)
}

/// The bytes of a system-memory sample, its buffers in order.
pub(crate) fn bytes(s: &IMFSample) -> Result<Vec<u8>, Hr> {
    // SAFETY: a live sample; the contiguous buffer is ours.
    let b = unsafe { s.ConvertToContiguousBuffer() }.map_err(hr)?;
    with_locked(&b, |d| d.to_vec())
}

fn first(s: &IMFSample) -> Result<IMFMediaBuffer, Hr> {
    // SAFETY: a live sample; buffer 0 exists when the count is non-zero.
    unsafe {
        if s.GetBufferCount().map_err(hr)? == 0 {
            return Err(windows::Win32::Foundation::E_UNEXPECTED.0);
        }
        s.GetBufferByIndex(0).map_err(hr)
    }
}

fn with_locked<T>(b: &IMFMediaBuffer, f: impl FnOnce(&[u8]) -> T) -> Result<T, Hr> {
    let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
    // SAFETY: locked once, unlocked below.
    unsafe { b.Lock(&mut p, None, Some(&mut len)) }.map_err(hr)?;
    let out = if p.is_null() {
        Err(windows::Win32::Foundation::E_POINTER.0)
    } else {
        // SAFETY: `p` points at `len` readable bytes while locked.
        Ok(f(unsafe { std::slice::from_raw_parts(p, len as usize) }))
    };
    // SAFETY: locked above.
    unsafe { b.Unlock() }.map_err(hr)?;
    out
}

/// How a picture lies in a system-memory buffer: `stride` bytes a row, the chroma plane after
/// `rows_alloc` luma rows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) stride: usize,
    pub(crate) rows_alloc: u32,
}

/// The luma and interleaved chroma planes of a decoded NV12/P010 picture, tight: `rows` luma
/// rows of `y_bytes` and ⌈rows/2⌉ chroma rows of `uv_bytes`. From a texture when the sample holds one (copied
/// through `d3d`), else from memory laid out as `layout` says. `true` when it was a texture.
pub(crate) fn planes(
    s: &IMFSample,
    d3d: Option<&D3d>,
    layout: Layout,
    y_bytes: usize,
    uv_bytes: usize,
    rows: u32,
) -> Result<(Vec<u8>, Vec<u8>, bool), Hr> {
    let b = first(s)?;
    if let (Ok(dx), Some(d3d)) = (b.cast::<IMFDXGIBuffer>(), d3d) {
        let mut raw = std::ptr::null_mut();
        // SAFETY: asks the buffer for its texture by IID; one owned reference comes back.
        unsafe { dx.GetResource(&ID3D11Texture2D::IID, &mut raw) }.map_err(hr)?;
        if raw.is_null() {
            return Err(windows::Win32::Foundation::E_POINTER.0);
        }
        // SAFETY: an owned `ID3D11Texture2D` reference (the IID asked for).
        let tex = unsafe { ID3D11Texture2D::from_raw(raw) };
        // SAFETY: a live DXGI buffer.
        let sub = unsafe { dx.GetSubresourceIndex() }.map_err(hr)?;
        let (y, uv) = d3d.copy_planes(&tex, sub, y_bytes, uv_bytes, rows)?;
        return Ok((y, uv, true));
    }
    // SAFETY: a live sample; the contiguous buffer is ours.
    let b = unsafe { s.ConvertToContiguousBuffer() }.map_err(hr)?;
    let (stride, alloc) = (layout.stride, layout.rows_alloc.max(rows) as usize);
    let need = stride * alloc + stride * rows.div_ceil(2) as usize;
    with_locked(&b, |d| {
        if y_bytes.max(uv_bytes) > stride || d.len() < need {
            return Err(windows::Win32::Foundation::E_UNEXPECTED.0);
        }
        let mut y = Vec::with_capacity(y_bytes * rows as usize);
        for r in 0..rows as usize {
            y.extend_from_slice(&d[r * stride..r * stride + y_bytes]);
        }
        let uv_at = stride * alloc;
        let mut uv = Vec::with_capacity(uv_bytes * rows.div_ceil(2) as usize);
        for r in 0..rows.div_ceil(2) as usize {
            let at = uv_at + r * stride;
            uv.extend_from_slice(&d[at..at + uv_bytes]);
        }
        Ok((y, uv, false))
    })?
}
