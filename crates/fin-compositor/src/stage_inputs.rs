//! The stage inputs on the GPU (6D Decision 5, [`crate::stages::StageInput`]): a LUT as an
//! `rgba16float` 3D texture (its table is `f16`-rounded, Decision 7, so the texture holds the
//! values the reference reads), a matte as an `r8unorm` 2D texture of its luma. Each is
//! uploaded once per `Arc` and kept while frames keep using it: an entry no frame used is
//! dropped when the next frame ends, so a provider that caches its `Arc`s (a LUT by
//! fingerprint) uploads once, and per-frame data (a matte frame) once per frame.

use std::sync::Arc;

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

/// `v` as IEEE binary16 bits, rounded to nearest, ties to even (exact for the `f16`-rounded
/// values a LUT holds); overflow is infinity, NaN stays NaN.
pub(crate) fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32;
    let man = b & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if man != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    let round = |kept: u32, rem: u32, half: u32| {
        kept + u32::from(rem > half || (rem == half && kept & 1 == 1))
    };
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        // A subnormal: the 24-bit significand in units of 2^-24.
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        let kept = m >> shift;
        let r = round(kept, m & ((1 << shift) - 1), 1 << (shift - 1));
        return sign | r as u16;
    }
    let kept = ((e as u32) << 10) | (man >> 13);
    // A carry out of the significand moves to the next exponent (or to infinity), as it should.
    sign | round(kept, man & 0x1fff, 0x1000) as u16
}

#[cfg(test)]
mod tests {
    use super::f16_bits;

    #[test]
    fn f16_bits_of_known_values() {
        for (v, bits) in [
            (0.0f32, 0x0000u16),
            (-0.0, 0x8000),
            (1.0, 0x3c00),
            (0.5, 0x3800),
            (-2.0, 0xc000),
            (65504.0, 0x7bff),
            (65520.0, 0x7c00),
            (f32::INFINITY, 0x7c00),
            (6.103_515_6e-5, 0x0400),
            (5.960_464_5e-8, 0x0001),
            (2.0e-8, 0x0000),
            (1.0 + 1.0 / 2048.0, 0x3c00),
            (1.0 + 3.0 / 2048.0, 0x3c02),
            (1.0 / 3.0, 0x3555),
        ] {
            assert_eq!(f16_bits(v), bits, "{v}");
        }
        assert_eq!(f16_bits(f32::NAN) & 0x7c00, 0x7c00);
        assert_ne!(f16_bits(f32::NAN) & 0x3ff, 0);
    }
}
