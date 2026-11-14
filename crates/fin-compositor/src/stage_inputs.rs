//! The stage inputs on the GPU (6D Decision 5, [`crate::stages::StageInput`]): a LUT as an
//! `rgba16float` 3D texture (its table is `f16`-rounded, Decision 7, so the texture holds the
//! values the reference reads), a matte as an `r8unorm` 2D texture of its luma. Each is
//! uploaded once per `Arc` and kept while frames keep using it: an entry no frame used is
//! dropped when the next frame ends, so a provider that caches its `Arc`s (a LUT by
//! fingerprint) uploads once, and per-frame data (a matte frame) once per frame.

use std::sync::Arc;

use crate::f16::f16_bits;
use crate::stages::{Lut3d, MattePicture};

struct Entry<T> {
    data: Arc<T>,
    texture: wgpu::Texture,
    used: bool,
}

fn find<T>(entries: &mut [Entry<T>], data: &Arc<T>) -> Option<wgpu::Texture> {
    let e = entries.iter_mut().find(|e| Arc::ptr_eq(&e.data, data))?;
    e.used = true;
    Some(e.texture.clone())
}

fn sweep<T>(entries: &mut Vec<Entry<T>>) {
    entries.retain(|e| e.used);
    for e in entries.iter_mut() {
        e.used = false;
    }
}

/// The uploaded stage inputs, by `Arc` (holding it, so the pointer stays its own).
#[derive(Default)]
pub(crate) struct InputCache {
    luts: Vec<Entry<Lut3d>>,
    mattes: Vec<Entry<MattePicture>>,
    /// Uploads since the compositor was made.
    pub(crate) uploaded: usize,
}

impl InputCache {
    /// The 3D texture of `lut`.
    pub(crate) fn lut(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lut: &Arc<Lut3d>,
    ) -> wgpu::Texture {
        if let Some(t) = find(&mut self.luts, lut) {
            return t;
        }
        let n = lut.size;
        let size = wgpu::Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: n,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fin-compositor lut"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let one = f16_bits(1.0);
        let bytes: Vec<u8> = lut
            .table
            .iter()
            .flat_map(|[r, g, b]| [f16_bits(*r), f16_bits(*g), f16_bits(*b), one])
            .flat_map(u16::to_le_bytes)
            .collect();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8 * n),
                rows_per_image: Some(n),
            },
            size,
        );
        self.uploaded += 1;
        self.luts.push(Entry {
            data: lut.clone(),
            texture: texture.clone(),
            used: true,
        });
        texture
    }

    /// The 2D texture of `matte`'s luma.
    pub(crate) fn matte(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        matte: &Arc<MattePicture>,
    ) -> wgpu::Texture {
        if let Some(t) = find(&mut self.mattes, matte) {
            return t;
        }
        let (w, h) = (matte.size.width, matte.size.height);
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fin-compositor matte"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &matte.luma,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: Some(h),
            },
            size,
        );
        self.uploaded += 1;
        self.mattes.push(Entry {
            data: matte.clone(),
            texture: texture.clone(),
            used: true,
        });
        texture
    }

    /// Drops what the frame that just ended did not use.
    pub(crate) fn end_frame(&mut self) {
        sweep(&mut self.luts);
        sweep(&mut self.mattes);
    }

    /// Drops everything (after a lost device or a failed frame).
    pub(crate) fn clear(&mut self) {
        self.luts.clear();
        self.mattes.clear();
    }
}
