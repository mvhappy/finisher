//! The staging download (6B-2 Decision 8): a decoded slice is copied into a CPU-readable
//! staging texture (`CopySubresourceRegion`), the copy is marked with a `D3D11_QUERY_EVENT`
//! query polled under the download deadline (Decision 9), and the mapped texture is copied out
//! as tight NV12 or P010 planes (`copyPath` stays `cpu`; zero-copy is 6G).
//!
//! The mapped texture has the array's size: its luma rows, each `pitch` bytes, then the
//! interleaved chroma rows from `pitch × array height`. Only the picture's samples are copied;
//! P010's low 6 bits are cleared (P010 is MSB-aligned: the value is in the top 10 bits).
//!
//! The download deadline is shorter than the session's ([`download_deadline`]), so a GPU that
//! never finishes is answered here, `GPU_UNAVAILABLE {reason: stalled}` (the session's hang
//! path: fallback and replay, `session_decode::is_gpu_hang`), while the session thread is
//! still its own.

use std::time::{Duration, Instant};

use fin_core::CoreError;
use fin_media::{ColourTags, PixelFormat, Size};
use serde_json::json;

use super::{BACKEND, Mapped, VideoDevice};
use crate::frame::{DecodedFrame, Plane};
use crate::session_decode::stalled;
use crate::stateless::SurfaceFormat;

/// The deadline of one download under a session whose calls have `session`: half of it, so a
/// call that downloads (and decodes) still ends inside the session's deadline.
pub fn download_deadline(session: Duration) -> Duration {
    session / 2
}

/// Polls `done` until it answers `true`, at most `deadline` long: busy at first (the bench's
/// events complete in under a millisecond), then sleeping up to 1 ms between polls.
pub(crate) fn wait(
    deadline: Duration,
    mut done: impl FnMut() -> Result<bool, CoreError>,
) -> Result<(), CoreError> {
    let start = Instant::now();
    let mut polls = 0u32;
    loop {
        if done()? {
            return Ok(());
        }
        let waited = start.elapsed();
        if waited >= deadline {
            return Err(stalled(BACKEND, waited));
        }
        polls += 1;
        if polls < 64 {
            std::thread::yield_now();
        } else {
            let left = deadline.saturating_sub(waited);
            std::thread::sleep(Duration::from_millis(1).min(left));
        }
    }
}

/// Refuses slice `slice` of an array of `count` (its subresource, one mip level per slice).
pub(crate) fn check_slice(slice: u32, count: usize) -> Result<(), CoreError> {
    if (slice as usize) < count {
        return Ok(());
    }
    Err(
        CoreError::new("DECODE_FAILED", "the surface is not in the array")
            .with_details(json!({ "backend": BACKEND, "surface": slice, "count": count })),
    )
}

/// The bytes a mapped NV12 or P010 texture of `width` × `height` holds at row pitch `pitch`:
/// `height` luma rows then `⌈height/2⌉` chroma rows of `pitch` bytes. `DECODE_FAILED` when a
/// row of `width` samples does not fit the pitch, or the extent overflows or passes
/// `isize::MAX` (no slice may span more).
pub(crate) fn mapped_extent(
    format: SurfaceFormat,
    width: u32,
    height: u32,
    pitch: usize,
) -> Result<usize, CoreError> {
    let bps = match format {
        SurfaceFormat::Nv12 => 1,
        SurfaceFormat::P010 => 2,
    };
    let h = height as usize;
    let row = (width as usize).checked_mul(bps);
    let len = h
        .checked_add(h.div_ceil(2))
        .and_then(|rows| rows.checked_mul(pitch))
        .filter(|&len| isize::try_from(len).is_ok());
    match (row, len) {
        (Some(row), Some(len)) if row <= pitch => Ok(len),
        _ => Err(CoreError::new(
            "DECODE_FAILED",
            "the mapped texture's extent is not addressable",
        )
        .with_details(json!({
            "backend": BACKEND, "width": width, "height": height, "pitch": pitch,
        }))),
    }
}

/// Copies slice `slice` of the device's array out as a [`DecodedFrame`] of `size` (pts 0: the
/// output queue sets it).
pub(crate) fn download<D: VideoDevice + ?Sized>(
    dev: &mut D,
    slice: u32,
    format: SurfaceFormat,
    size: (u32, u32),
    colour: ColourTags,
    deadline: Duration,
) -> Result<DecodedFrame, CoreError> {
    dev.copy_out(slice)?;
    wait(deadline, || dev.copy_done())?;
    let mut planes = None;
    dev.read_staging(&mut |m| planes = Some(copy_planes(m, format, size)))?;
    let [y, uv] = planes.ok_or_else(|| {
        CoreError::new("DECODE_FAILED", "the staging texture was not read")
            .with_details(json!({ "backend": BACKEND }))
    })??;
    Ok(DecodedFrame {
        pts: 0,
        format: match format {
            SurfaceFormat::Nv12 => PixelFormat::Nv12,
            SurfaceFormat::P010 => PixelFormat::P010,
        },
        size: Size::new(size.0, size.1),
        planes: [
            y,
            uv,
            Plane {
                data: Vec::new(),
                stride: 0,
                width: 0,
                height: 0,
            },
        ],
        colour,
        hw: true,
        tone_mapped: None,
    })
}

/// The picture's luma and chroma planes out of a mapping, tight.
pub(crate) fn copy_planes(
    m: &Mapped<'_>,
    format: SurfaceFormat,
    size: (u32, u32),
) -> Result<[Plane; 2], CoreError> {
    let bps = match format {
        SurfaceFormat::Nv12 => 1,
        SurfaceFormat::P010 => 2,
    };
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let (y_row, uv_row) = (w * bps, 2 * cw * bps);
    // The rows the mapping must hold (checked: `mapped_extent`).
    let need = mapped_extent(format, size.0, m.height, m.pitch).ok();
    if y_row.max(uv_row) > m.pitch
        || h > m.height as usize
        || need.is_none_or(|n| m.bytes.len() < n)
    {
        return Err(CoreError::new(
            "DECODE_FAILED",
            "the staging texture is smaller than the picture",
        )
        .with_details(json!({
            "backend": BACKEND, "width": size.0, "height": size.1, "pitch": m.pitch,
            "rows": m.height, "bytes": m.bytes.len(),
        })));
    }
    // Inside `need`, which did not overflow.
    let uv_at = m.pitch * m.height as usize;
    let rows = |at: usize, n: usize, len: usize| -> Vec<u8> {
        let mut out = Vec::with_capacity(len * n);
        for r in 0..n {
            out.extend_from_slice(&m.bytes[at + r * m.pitch..][..len]);
        }
        if bps == 2 {
            for s in out.as_chunks_mut::<2>().0 {
                s[0] &= 0xc0;
            }
        }
        out
    };
    let plane = |data, stride, width, height| Plane {
        data,
        stride,
        width,
        height,
    };
    Ok([
        plane(rows(0, h, y_row), y_row, size.0, size.1),
        plane(rows(uv_at, ch, uv_row), uv_row, cw as u32, ch as u32),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_index_in_the_array_only() {
        assert!(check_slice(0, 1).is_ok());
        assert!(check_slice(13, 14).is_ok());
        for (slice, count) in [(14, 14), (0, 0), (u32::MAX, 14)] {
            let e = check_slice(slice, count).unwrap_err();
            assert_eq!(e.code, "DECODE_FAILED", "{slice}/{count}");
            assert_eq!(e.details["surface"], slice);
        }
    }

    #[test]
    fn extent_is_pitch_by_luma_and_chroma_rows() {
        let nv12 = SurfaceFormat::Nv12;
        let p010 = SurfaceFormat::P010;
        assert_eq!(mapped_extent(nv12, 64, 64, 256).unwrap(), 256 * 96);
        assert_eq!(mapped_extent(nv12, 64, 65, 64).unwrap(), 64 * (65 + 33));
        assert_eq!(mapped_extent(p010, 64, 64, 128).unwrap(), 128 * 96);
        assert_eq!(mapped_extent(nv12, 0, 0, 0).unwrap(), 0);
        // A row past the pitch (P010's two bytes a sample).
        assert!(mapped_extent(p010, 64, 64, 127).is_err());
        assert!(mapped_extent(nv12, 65, 64, 64).is_err());
        // Overflow, and an extent past `isize::MAX`.
        assert!(mapped_extent(nv12, 1, u32::MAX, usize::MAX / 2).is_err());
        assert!(mapped_extent(nv12, 1, 2, (isize::MAX as usize) / 3 + 1).is_err());
        assert!(mapped_extent(nv12, 1, 2, (isize::MAX as usize) / 3).is_ok());
    }
}
