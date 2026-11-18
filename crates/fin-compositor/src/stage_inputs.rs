//! The stage inputs on the GPU (6D Decision 5, [`crate::stages::StageInput`]): a LUT as an
//! `rgba16float` 3D texture (its table is `f16`-rounded, Decision 7, so the texture holds the
//! values the reference reads), a matte as an `r8unorm` 2D texture of its luma. Each comes from
//! the texture pool (so the frame cap counts it, and the walk's bound charges it,
//! [`crate::memory::input_bytes`]) and is uploaded once per `Arc` per frame: a stage input is
//! an upload, held until the frame ends (the queue writes it before the frame's passes run),
//! then returned to the pool with the frame's other textures, so a steady sequence of frames
//! reuses the same textures and allocates nothing after its first.

use std::sync::Arc;

use fin_core::CoreError;

use crate::f16::f16_bits;
use crate::pool::{Key, Pool};
use crate::stages::{Lut3d, MattePicture};

const USAGE: wgpu::TextureUsages =
    wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_DST);

/// The frame's uploaded stage inputs, by `Arc` (holding it, so the pointer stays its own).
#[derive(Default)]
pub(crate) struct InputCache {
    luts: Vec<(Arc<Lut3d>, wgpu::Texture)>,
    mattes: Vec<(Arc<MattePicture>, wgpu::Texture)>,
    /// Uploads since the compositor was made.
    pub(crate) uploaded: usize,
}

fn find<T>(entries: &[(Arc<T>, wgpu::Texture)], data: &Arc<T>) -> Option<wgpu::Texture> {
    entries
        .iter()
        .find(|(d, _)| Arc::ptr_eq(d, data))
        .map(|(_, t)| t.clone())
}

impl InputCache {
    /// The 3D texture of `lut` (from `pool`; `MEDIA_LIMIT {limit: gpuMemory}` past the cap).
    pub(crate) fn lut(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pool: &mut Pool,
        lut: &Arc<Lut3d>,
    ) -> Result<wgpu::Texture, CoreError> {
        if let Some(t) = find(&self.luts, lut) {
            return Ok(t);
        }
        let n = lut.size;
        let texture = pool.acquire(
            device,
            Key {
                width: n,
                height: n,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: USAGE,
                mips: 1,
                depth: n,
            },
        )?;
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
            wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: n,
            },
        );
        self.uploaded += 1;
        self.luts.push((lut.clone(), texture.clone()));
        Ok(texture)
    }

    /// The 2D texture of `matte`'s luma (from `pool`, as [`InputCache::lut`]).
    pub(crate) fn matte(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pool: &mut Pool,
        matte: &Arc<MattePicture>,
    ) -> Result<wgpu::Texture, CoreError> {
        if let Some(t) = find(&self.mattes, matte) {
            return Ok(t);
        }
        let (w, h) = (matte.size.width, matte.size.height);
        let texture = pool.acquire(
            device,
            Key {
                width: w,
                height: h,
                format: wgpu::TextureFormat::R8Unorm,
                usage: USAGE,
                mips: 1,
                depth: 1,
            },
        )?;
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
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.uploaded += 1;
        self.mattes.push((matte.clone(), texture.clone()));
        Ok(texture)
    }

    /// The frame ended: its textures went back to the pool.
    pub(crate) fn end_frame(&mut self) {
        self.luts.clear();
        self.mattes.clear();
    }

    /// Drops everything (after a lost device or a failed frame).
    pub(crate) fn clear(&mut self) {
        self.end_frame();
    }
}
