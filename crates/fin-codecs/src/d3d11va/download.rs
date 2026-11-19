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
//! never finishes is answered here, typed as a removed device (the session's hang path:
//! fallback and replay), while the session thread is still its own.

use std::time::{Duration, Instant};

use fin_core::CoreError;
use fin_media::{ColourTags, PixelFormat, Size};
use serde_json::json;

use super::{BACKEND, Mapped, VideoDevice};
use crate::frame::{DecodedFrame, Plane};
use crate::session_decode::device_removed;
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
            let mut e = device_removed(BACKEND);
            e.message = "the GPU did not finish decoding in time".into();
            e.details["stalledMs"] = json!(waited.as_millis() as u64);
            return Err(e);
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
    let uv_at = m.pitch * m.height as usize;
    let need = uv_at + m.pitch * (m.height as usize).div_ceil(2);
    if y_row.max(uv_row) > m.pitch || h > m.height as usize || m.bytes.len() < need {
        return Err(CoreError::new(
            "DECODE_FAILED",
            "the staging texture is smaller than the picture",
        )
        .with_details(json!({
            "backend": BACKEND, "width": size.0, "height": size.1, "pitch": m.pitch,
            "rows": m.height, "bytes": m.bytes.len(),
        })));
    }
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
