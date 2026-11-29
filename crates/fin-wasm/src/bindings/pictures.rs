//! The compositor binding's pictures by key (Tasks 8, 9): premultiplied RGBA8 rasters
//! (`setPicture`), pictures already on the GPU (`importVideoFrame`, `importBitmap`: copied by
//! `copyExternalImageToTexture`; `importTexture`: a texture the page wrote, a Lottie frame) and
//! decoded frames as planes (`setFrame`: `VideoFrame.copyTo`'s I420 or NV12, ingested by the YUV
//! path native uses).
//!
//! A caption layer's picture is drawn here (#860): the block raster and its word quads, from the
//! fonts and the frame's requests the compositor was given ([`crate::core::captions`]).
//!
//! A layer's picture is the one set under its key ([`checks::picture_key`]: `item@local`, an
//! image's item), else under its asset (Task 8's `setPicture` by asset); a layer with neither is
//! skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`. `removePicture` forgets one key, so a
//! layer the provider skips draws nothing (review B2). A texture made here for an external copy
//! (`owned`) is kept for the next copy of its size when it is replaced or removed (a few spares),
//! and destroyed otherwise (wgpu's WebGPU texture does not destroy its `GPUTexture` on drop); a
//! page's texture is the page's.

use std::collections::BTreeMap;

use fin_compositor::wgpu;
use fin_compositor::{
    LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, SourceFrame, TexturePicture,
};
use fin_core::eval::{ItemKind, Layer};
use fin_core::{Rational, Resolution};
use fin_media::{ColourTags, PixelFormat, Rotation, Size};

use crate::core::captions::Captions;
use crate::core::compositor::{self as checks, Plane};

/// Spare external-copy textures kept for reuse.
const SPARES: usize = 4;

/// One key's picture.
pub(super) enum Held {
    Raster {
        size: Size,
        data: Vec<u8>,
        colour: RgbaColour,
    },
    Texture {
        texture: wgpu::Texture,
        size: Size,
        display: Size,
        colour: RgbaColour,
        premultiplied: bool,
        /// Made here for external copies (reused or destroyed here), not the page's.
        owned: bool,
    },
    Frame {
        format: PixelFormat,
        size: Size,
        display: Size,
        data: Vec<u8>,
        planes: Vec<Plane>,
        colour: ColourTags,
    },
}

/// The pictures set, by key, the spare external-copy textures and the caption pictures.
#[derive(Default)]
pub(super) struct Pictures {
    held: BTreeMap<String, Held>,
    spare: Vec<wgpu::Texture>,
    pub(super) captions: Captions,
}

/// `COPY_DST | RENDER_ATTACHMENT | TEXTURE_BINDING`: what `copyExternalImageToTexture`'s
/// destination needs, and the ingest samples it.
const EXTERNAL_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::COPY_DST
    .union(wgpu::TextureUsages::RENDER_ATTACHMENT)
    .union(wgpu::TextureUsages::TEXTURE_BINDING);

impl Pictures {
    /// Sets `key`'s picture; the one it replaces is let go ([`Self::release`]).
    pub(super) fn insert(&mut self, key: String, held: Held) {
        if let Some(old) = self.held.insert(key, held) {
            self.release(old);
        }
    }

    /// Forgets `key`'s picture (a layer the provider skips draws nothing).
    pub(super) fn remove(&mut self, key: &str) {
        if let Some(old) = self.held.remove(key) {
            self.release(old);
        }
    }

    /// Forgets every picture and destroys every texture made here.
    pub(super) fn clear(&mut self) {
        for (_, old) in std::mem::take(&mut self.held) {
            if let Held::Texture {
                texture,
                owned: true,
                ..
            } = old
            {
                texture.destroy();
            }
        }
        for t in self.spare.drain(..) {
            t.destroy();
        }
    }

    /// An owned texture let go is kept as a spare (up to [`SPARES`]) or destroyed.
    fn release(&mut self, old: Held) {
        if let Held::Texture {
            texture,
            owned: true,
            ..
        } = old
        {
            if self.spare.len() < SPARES {
                self.spare.push(texture);
            } else {
                texture.destroy();
            }
        }
    }

    /// An `rgba8unorm` texture of `size` for an external copy: a spare of that size, else a new
    /// one.
    pub(super) fn external_target(&mut self, device: &wgpu::Device, size: Size) -> wgpu::Texture {
        if let Some(i) = self
            .spare
            .iter()
            .position(|t| (t.width(), t.height()) == (size.width, size.height))
        {
            return self.spare.swap_remove(i);
        }
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("external picture"),
            size: wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: EXTERNAL_USAGE,
            view_formats: &[],
        })
    }
}

impl PictureProvider for Pictures {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if l.kind == ItemKind::Caption {
            return self.captions.picture(l);
        }
        let asset = l.source.as_ref().map(|s| s.asset.as_str()).unwrap_or("");
        let key = checks::picture_key(l);
        let Some(held) = self.held.get(&key).or_else(|| self.held.get(asset)) else {
            return Err(checks::missing_picture(asset));
        };
        Ok(match held {
            Held::Raster { size, data, colour } => Picture::Rgba(RgbaPicture {
                size: *size,
                data,
                colour: *colour,
                display: *size,
            }),
            Held::Texture {
                texture,
                size,
                display,
                colour,
                premultiplied,
                ..
            } => Picture::Texture(TexturePicture {
                texture,
                size: *size,
                display: *display,
                colour: *colour,
                premultiplied: *premultiplied,
            }),
            Held::Frame {
                format,
                size,
                display,
                data,
                planes,
                colour,
            } => {
                let plane = |k: usize| planes.get(k).map_or(&[][..], |p| &data[p.offset..]);
                let stride = |k: usize| planes.get(k).map_or(0, |p| p.stride);
                Picture::Yuv(SourceFrame {
                    format: *format,
                    size: *size,
                    planes: [plane(0), plane(1), plane(2)],
                    strides: [stride(0), stride(1), stride(2)],
                    colour: *colour,
                    hdr: None,
                    rotation: Rotation::R0,
                    pixel_aspect: Rational::from_int(1),
                    display: Some(*display),
                })
            }
        })
    }

    fn quad(&mut self, l: &Layer, index: usize) -> Option<Picture<'_>> {
        self.captions.quad(l, index)
    }

    fn nest(&mut self, frame: Resolution, out: Size) {
        self.captions.nest(frame, out);
    }
}
