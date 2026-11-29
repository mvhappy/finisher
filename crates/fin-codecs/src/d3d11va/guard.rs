//! The checks the Windows-only `sys` layer makes before each `unsafe` D3D11 call (#979),
//! portable so they are tested on every OS and shared with the scripted fake:
//!
//! - [`array_size`]: a texture array's slice count as D3D11 takes it, refused past D3D11's cap
//!   before anything is made (no truncation to `u32`); [`check_plan`] also refuses a picture
//!   size past the array's, which a decoder made for it would write past its surfaces;
//! - [`check_config_index`]: a decoder config index the device listed;
//! - [`Staging`]: which slice the staging texture holds, so it is read only after a completed
//!   copy, and only for the slice copied;
//! - [`StagedLayout`]: the bytes of a mapped NV12/P010 staging texture the copy wrote: each
//!   luma and chroma row's samples, never the row padding past them;
//! - [`Frames`]: `DecoderBeginFrame`, `SubmitDecoderBuffers` and `DecoderEndFrame` in order.

use std::ops::Range;

use fin_core::CoreError;
use serde_json::json;

use super::download::mapped_extent;
use super::{ArrayPlan, BACKEND};
use crate::stateless::SurfaceFormat;

/// `D3D11_REQ_TEXTURE2D_ARRAY_AXIS_DIMENSION`: the most slices a D3D11 texture array has.
pub const MAX_ARRAY_SIZE: u32 = 2048;

fn failed(message: &str, details: serde_json::Value) -> CoreError {
    let mut e =
        CoreError::new("DECODE_FAILED", message).with_details(json!({ "backend": BACKEND }));
    if let (Some(d), serde_json::Value::Object(more)) = (e.details.as_object_mut(), details) {
        d.extend(more);
    }
    e
}

/// `count` slices as a texture array's `ArraySize`: 1 to [`MAX_ARRAY_SIZE`], else
/// `DECODE_FAILED` before anything is made.
pub fn array_size(count: usize) -> Result<u32, CoreError> {
    match u32::try_from(count) {
        Ok(n @ 1..=MAX_ARRAY_SIZE) => Ok(n),
        _ => Err(failed(
            "the texture array's size is out of D3D11's range",
            json!({ "count": count, "max": MAX_ARRAY_SIZE }),
        )),
    }
}

/// `plan`'s slice count ([`array_size`]), refusing first a coded picture size past the array's:
/// the decoder is made for `plan.visible` and writes the array's slices.
pub fn check_plan(plan: &ArrayPlan) -> Result<u32, CoreError> {
    let (w, h) = plan.visible;
    if w > plan.width || h > plan.height {
        return Err(failed(
            "the picture is larger than the texture array",
            json!({
                "width": w, "height": h, "arrayWidth": plan.width, "arrayHeight": plan.height,
            }),
        ));
    }
    array_size(plan.count)
}

/// Refuses a decoder config `index` past the `count` the device listed for the description.
pub fn check_config_index(index: u32, count: u32) -> Result<(), CoreError> {
    if index < count {
        return Ok(());
    }
    Err(failed(
        "the decoder config is not one the device listed",
        json!({ "config": index, "configs": count }),
    ))
}

/// What the staging texture holds. A new staging texture holds nothing D3D11 wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Staging {
    /// No copy since the texture was made.
    #[default]
    Empty,
    /// Slice `n`'s copy is issued, its event query not yet seen complete.
    Copying(u32),
    /// Slice `n`'s copy completed: its samples are the texture's.
    Copied(u32),
}

impl Staging {
    /// A copy of `slice` is issued (it replaces what the texture held).
    pub fn copying(&mut self, slice: u32) {
        *self = Staging::Copying(slice);
    }

    /// Whether there is a copy to wait for: `Ok(true)` once it completed, `Err` with none issued.
    pub fn pending(&self) -> Result<bool, CoreError> {
        match self {
            Staging::Empty => Err(failed("no copy to wait for", json!({}))),
            Staging::Copying(_) => Ok(false),
            Staging::Copied(_) => Ok(true),
        }
    }

    /// The event query answered complete.
    pub fn completed(&mut self) {
        if let Staging::Copying(s) = *self {
            *self = Staging::Copied(s);
        }
    }

    /// Refuses a read of `slice` unless its copy completed.
    pub fn check_read(&self, slice: u32) -> Result<(), CoreError> {
        match *self {
            Staging::Copied(s) if s == slice => Ok(()),
            other => Err(failed(
                "the staging texture does not hold this surface's completed copy",
                json!({ "surface": slice, "staging": format!("{other:?}") }),
            )),
        }
    }
}

/// The rows of a mapped NV12/P010 staging texture of `width` × `height` that a full-slice copy
/// writes: `height` luma rows from 0 and `height / 2` chroma rows from `pitch × height`, each
/// `row` bytes (`width` samples) at `pitch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StagedLayout {
    pub pitch: usize,
    pub row: usize,
    pub luma_rows: usize,
    pub chroma_rows: usize,
    /// The bytes from the mapping's start that hold the rows (the last row's padding not).
    pub extent: usize,
}

impl StagedLayout {
    /// The layout, `DECODE_FAILED` for an odd size (NV12 and P010 textures are even, D3D11
    /// refuses others) or a row past the pitch or an extent past `isize::MAX`
    /// ([`mapped_extent`]).
    pub fn new(
        format: SurfaceFormat,
        width: u32,
        height: u32,
        pitch: usize,
    ) -> Result<StagedLayout, CoreError> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(failed(
                "an NV12/P010 texture has an even size",
                json!({ "width": width, "height": height }),
            ));
        }
        let mapped = mapped_extent(format, width, height, pitch)?;
        let bps = match format {
            SurfaceFormat::Nv12 => 1,
            SurfaceFormat::P010 => 2,
        };
        // Below `pitch` (`mapped_extent`), so neither overflows past `mapped`.
        let row = width as usize * bps;
        let rows = height as usize + height as usize / 2;
        let extent = if rows == 0 { 0 } else { mapped - pitch + row };
        Ok(StagedLayout {
            pitch,
            row,
            luma_rows: height as usize,
            chroma_rows: height as usize / 2,
            extent,
        })
    }

    /// Each row's byte range from the mapping's start: the luma rows, then the chroma rows.
    pub fn rows(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        (0..self.luma_rows + self.chroma_rows).map(|r| {
            let at = r * self.pitch;
            at..at + self.row
        })
    }
}

/// Where a frame is: `DecoderBeginFrame` succeeded and `DecoderEndFrame` is owed, or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Frames {
    begun: bool,
}

impl Frames {
    /// Refuses a begin inside a begun frame.
    pub fn check_begin(&self) -> Result<(), CoreError> {
        if self.begun {
            return Err(failed("a frame began inside another", json!({})));
        }
        Ok(())
    }

    /// `DecoderBeginFrame` succeeded.
    pub fn begun(&mut self) {
        self.begun = true;
    }

    /// Refuses a submission outside a begun frame.
    pub fn check_submit(&self) -> Result<(), CoreError> {
        if !self.begun {
            return Err(failed("buffers submitted outside a frame", json!({})));
        }
        Ok(())
    }

    /// Ends the begun frame (also when `DecoderEndFrame` then fails), or refuses with none.
    pub fn end(&mut self) -> Result<(), CoreError> {
        if !std::mem::take(&mut self.begun) {
            return Err(failed("a frame ended that never began", json!({})));
        }
        Ok(())
    }

    /// The decoder is gone (dropped or replaced): no frame is begun on the new one.
    pub fn reset(&mut self) {
        self.begun = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_size_refuses_what_would_truncate() {
        assert_eq!(array_size(1).unwrap(), 1);
        assert_eq!(array_size(24).unwrap(), 24);
        assert_eq!(array_size(2048).unwrap(), MAX_ARRAY_SIZE);
        // 2^32 + 1 truncates to 1 as `u32`: refused, as are 0 and D3D11's cap plus one.
        for count in [0, 2049, u32::MAX as usize, (1usize << 32) + 1, usize::MAX] {
            let e = array_size(count).unwrap_err();
            assert_eq!(e.code, "DECODE_FAILED", "{count}");
            assert_eq!(e.details["count"], count, "{count}");
        }
    }

    #[test]
    fn plan_picture_inside_the_array() {
        use super::super::{DxvaProfile, plan};
        let p = plan(
            DxvaProfile::Vp9Profile0,
            SurfaceFormat::Nv12,
            (1366, 767),
            14,
        )
        .unwrap();
        assert_eq!(check_plan(&p).unwrap(), 14);
        for visible in [(1920, 1080), (p.width + 1, 767), (1366, p.height + 1)] {
            let e = check_plan(&ArrayPlan { visible, ..p }).unwrap_err();
            assert_eq!(e.code, "DECODE_FAILED", "{visible:?}");
            assert_eq!(e.details["width"], visible.0);
        }
        // The size is checked before the count.
        let bad = ArrayPlan {
            count: 0,
            visible: (4096, 4096),
            ..p
        };
        assert!(check_plan(&bad).unwrap_err().details["arrayWidth"].is_number());
        assert!(check_plan(&ArrayPlan { count: 0, ..p }).is_err());
    }

    #[test]
    fn config_index_below_the_listed_count() {
        assert!(check_config_index(0, 1).is_ok());
        assert!(check_config_index(3, 4).is_ok());
        for (i, n) in [(0, 0), (4, 4), (u32::MAX, 4)] {
            let e = check_config_index(i, n).unwrap_err();
            assert_eq!(e.details["config"], i);
        }
    }

    #[test]
    fn staging_read_only_after_its_copy_completed() {
        let mut s = Staging::default();
        // Before any copy: nothing to wait for, nothing to read.
        assert!(s.pending().is_err());
        assert!(s.check_read(0).is_err());
        s.copying(3);
        assert!(!s.pending().unwrap());
        assert!(s.check_read(3).is_err(), "read before the copy completed");
        s.completed();
        assert!(s.pending().unwrap());
        s.check_read(3).unwrap();
        assert!(s.check_read(4).is_err(), "another slice's read");
        // A new copy replaces the old one until it completes.
        s.copying(4);
        assert!(s.check_read(3).is_err());
        assert!(s.check_read(4).is_err());
        s.completed();
        s.check_read(4).unwrap();
        // A completion with no copy in flight changes nothing.
        let mut e = Staging::Empty;
        e.completed();
        assert_eq!(e, Staging::Empty);
    }

    #[test]
    fn staged_rows_cover_the_samples_only() {
        for (format, w, h, pitch) in [
            (SurfaceFormat::Nv12, 64, 64, 256),
            (SurfaceFormat::Nv12, 1376, 768, 1536),
            (SurfaceFormat::P010, 1920, 1088, 4096),
            (SurfaceFormat::P010, 128, 18, 256),
        ] {
            let l = StagedLayout::new(format, w, h, pitch).unwrap();
            let bps = if format == SurfaceFormat::P010 { 2 } else { 1 };
            assert_eq!(l.row, w as usize * bps);
            assert_eq!((l.luma_rows, l.chroma_rows), (h as usize, h as usize / 2));
            let rows: Vec<_> = l.rows().collect();
            assert_eq!(rows.len(), h as usize * 3 / 2);
            let mapped = mapped_extent(format, w, h, pitch).unwrap();
            for (r, range) in rows.iter().enumerate() {
                // Each row starts at its pitch (chroma from `pitch × height`) and stops at the
                // samples: the padding to the next row is never in it.
                assert_eq!(range.start, r * pitch);
                assert_eq!(range.len(), l.row);
                assert!(range.end <= l.extent && l.extent <= mapped);
            }
            assert_eq!(rows.last().unwrap().end, l.extent);
            assert_eq!(rows[h as usize].start, pitch * h as usize, "chroma plane");
        }
        let empty = StagedLayout::new(SurfaceFormat::Nv12, 0, 0, 0).unwrap();
        assert_eq!((empty.rows().count(), empty.extent), (0, 0));
    }

    #[test]
    fn staged_layout_refuses_odd_and_unaddressable_sizes() {
        let nv12 = SurfaceFormat::Nv12;
        assert!(StagedLayout::new(nv12, 63, 64, 256).is_err());
        assert!(StagedLayout::new(nv12, 64, 63, 256).is_err());
        // A row past the pitch, an extent past `isize::MAX`.
        assert!(StagedLayout::new(SurfaceFormat::P010, 64, 64, 127).is_err());
        assert!(StagedLayout::new(nv12, 2, 4, isize::MAX as usize / 4).is_err());
    }

    #[test]
    fn frames_begin_submit_end_in_order() {
        let mut f = Frames::default();
        // Nothing before a successful begin.
        assert!(f.check_submit().is_err());
        assert!(f.end().is_err());
        f.check_begin().unwrap();
        f.begun();
        assert!(f.check_begin().is_err(), "a begin inside a frame");
        f.check_submit().unwrap();
        f.check_submit().unwrap();
        f.end().unwrap();
        assert!(f.end().is_err(), "a second end");
        assert!(f.check_submit().is_err(), "a submission after the end");
        // A decoder replaced mid-frame leaves no frame begun.
        f.begun();
        f.reset();
        assert!(f.check_submit().is_err());
        f.check_begin().unwrap();
    }
}
