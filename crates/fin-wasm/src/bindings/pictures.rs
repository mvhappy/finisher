//! The compositor binding's pictures by asset id (Tasks 8, 9): premultiplied RGBA8 rasters
//! (`setPicture`), pictures already on the GPU (`importVideoFrame`, `importBitmap`: copied by
//! `copyExternalImageToTexture`; `importTexture`: a texture the page wrote, a Lottie frame) and
//! decoded frames as planes (`setFrame`: `VideoFrame.copyTo`'s I420 or NV12, ingested by the YUV
//! path native uses). A layer's picture is the one set under its item id, else its asset's; a
//! layer with neither is skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`.

use std::collections::BTreeMap;

use fin_compositor::wgpu;
use fin_compositor::{
    LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, SourceFrame, TexturePicture,
};
use fin_core::Rational;
use fin_core::eval::Layer;
use fin_media::{ColourTags, PixelFormat, Rotation, Size};

use crate::core::compositor::{self as checks, Plane};

/// One asset's picture.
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
        /// Made here for external copies (reused by the next copy of its size), not the page's.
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

/// The pictures set, by asset id.
#[derive(Default)]
pub(super) struct Pictures(pub(super) BTreeMap<String, Held>);

/// `COPY_DST | RENDER_ATTACHMENT | TEXTURE_BINDING`: what `copyExternalImageToTexture`'s
/// destination needs, and the ingest samples it.
const EXTERNAL_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::COPY_DST
    .union(wgpu::TextureUsages::RENDER_ATTACHMENT)
    .union(wgpu::TextureUsages::TEXTURE_BINDING);

impl Pictures {
    /// An `rgba8unorm` texture of `size` for `asset`'s next external copy: the one its last copy
    /// made when it is of that size, else a new one.
    pub(super) fn external_target(
        &mut self,
        device: &wgpu::Device,
        asset: &str,
        size: Size,
    ) -> wgpu::Texture {
        if let Some(Held::Texture {
            texture,
            owned: true,
            ..
        }) = self.0.get(asset)
            && (texture.width(), texture.height()) == (size.width, size.height)
        {
            return texture.clone();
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
        let asset = l.source.as_ref().map(|s| s.asset.as_str()).unwrap_or("");
        // A layer's own picture (set under its item id: two clips of one asset at two times)
        // before its asset's.
        let Some(held) = self.0.get(l.item.as_str()).or_else(|| self.0.get(asset)) else {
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
}
