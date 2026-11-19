//! A recording [`StatelessBackend`] (feature `testing`, Decision 3): records every allocation,
//! picture, submission and download, and gives each downloaded surface the number of the
//! picture last decoded into it (its first luma byte) at that picture's coded size, so a test
//! reads the decode behind each output frame.

use std::collections::HashMap;
use std::time::Duration;

use fin_core::CoreError;
use fin_media::{ColourTags, PixelFormat, Size};
use serde_json::json;

use super::{CodecPicture, PictureDesc, StatelessBackend, SurfaceFormat, SurfaceId, Unit};
use crate::frame::{DecodedFrame, Plane};
use crate::traits::BackendId;

/// One call into the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Alloc {
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    },
    Begin {
        /// The picture's number, in decode order from 0.
        picture: u32,
        target: SurfaceId,
        coded: (u32, u32),
        refs: Vec<Option<SurfaceId>>,
    },
    Submit {
        bytes: usize,
        tiles: usize,
    },
    End,
    Download {
        surface: SurfaceId,
        picture: u32,
    },
}

/// What a test scripts of the backend.
#[derive(Debug, Default)]
pub struct RecordingBackend {
    pub calls: Vec<Call>,
    /// The backend's name (`d3d11va` unless set).
    pub name: Option<&'static str>,
    /// `download` fails with this code (`GPU_UNAVAILABLE` for a removed device).
    pub fail_download: Option<CoreError>,
    surfaces: Vec<SurfaceId>,
    next_id: u32,
    format: Option<SurfaceFormat>,
    pictures: u32,
    open: Option<(SurfaceId, u32, (u32, u32))>,
    /// The picture last decoded into each surface, and its coded size.
    content: HashMap<SurfaceId, (u32, (u32, u32))>,
}

impl RecordingBackend {
    pub fn new() -> RecordingBackend {
        RecordingBackend::default()
    }

    /// The calls of one kind, by a predicate.
    pub fn count(&self, f: impl Fn(&Call) -> bool) -> usize {
        self.calls.iter().filter(|c| f(c)).count()
    }

    /// The pictures begun, in order: (target, refs).
    pub fn begun(&self) -> Vec<(SurfaceId, Vec<Option<SurfaceId>>)> {
        (self.calls.iter())
            .filter_map(|c| match c {
                Call::Begin { target, refs, .. } => Some((*target, refs.clone())),
                _ => None,
            })
            .collect()
    }

    fn known(&self, s: SurfaceId) -> Result<(), CoreError> {
        if self.surfaces.contains(&s) {
            return Ok(());
        }
        Err(CoreError::new("DECODE_FAILED", "no such surface")
            .with_details(json!({ "surface": s.0 })))
    }
}

impl StatelessBackend for RecordingBackend {
    fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError> {
        self.calls.push(Call::Alloc {
            format,
            size,
            count,
        });
        self.surfaces = (0..count as u32)
            .map(|i| SurfaceId(self.next_id + i))
            .collect();
        self.next_id += count as u32;
        self.format = Some(format);
        self.content.clear();
        Ok(self.surfaces.clone())
    }

    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        self.known(pic.target)?;
        let refs = match pic.codec {
            CodecPicture::Vp9 { refs, .. } | CodecPicture::Av1 { refs, .. } => refs.to_vec(),
        };
        for r in refs.iter().flatten() {
            self.known(*r)?;
        }
        let picture = self.pictures;
        self.pictures += 1;
        self.calls.push(Call::Begin {
            picture,
            target: pic.target,
            coded: pic.coded,
            refs,
        });
        self.open = Some((pic.target, picture, pic.coded));
        Ok(())
    }

    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        let (bytes, tiles) = match unit {
            Unit::Vp9 { frame } => (frame.len(), 0),
            Unit::Av1 { data, tiles } => (data.len(), tiles.len()),
        };
        self.calls.push(Call::Submit { bytes, tiles });
        Ok(())
    }

    fn end_picture(&mut self) -> Result<(), CoreError> {
        self.calls.push(Call::End);
        if let Some((s, picture, coded)) = self.open.take() {
            self.content.insert(s, (picture, coded));
        }
        Ok(())
    }

    fn download(&mut self, s: SurfaceId, _deadline: Duration) -> Result<DecodedFrame, CoreError> {
        self.known(s)?;
        if let Some(e) = &self.fail_download {
            return Err(e.clone());
        }
        let (picture, (w, h)) = *self.content.get(&s).ok_or_else(|| {
            CoreError::new("DECODE_FAILED", "the surface holds no picture")
                .with_details(json!({ "surface": s.0 }))
        })?;
        self.calls.push(Call::Download {
            surface: s,
            picture,
        });
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let bytes = if self.format == Some(SurfaceFormat::P010) {
            2
        } else {
            1
        };
        let mut y = vec![0u8; (w * h) as usize * bytes];
        if let Some(b) = y.first_mut() {
            *b = picture as u8;
        }
        Ok(DecodedFrame {
            pts: 0,
            format: if bytes == 2 {
                PixelFormat::P010
            } else {
                PixelFormat::Nv12
            },
            size: Size::new(w, h),
            planes: [
                Plane {
                    data: y,
                    stride: w as usize * bytes,
                    width: w,
                    height: h,
                },
                Plane {
                    data: vec![128; (2 * cw * ch) as usize * bytes],
                    stride: 2 * cw as usize * bytes,
                    width: cw,
                    height: ch,
                },
                Plane {
                    data: Vec::new(),
                    stride: 0,
                    width: 0,
                    height: 0,
                },
            ],
            colour: ColourTags::BT709,
            hw: true,
            tone_mapped: None,
        })
    }

    fn backend(&self) -> BackendId {
        BackendId(self.name.unwrap_or("d3d11va"))
    }
}
