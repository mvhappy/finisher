//! `Compositor::scale_nv12`: the GPU half of [`crate::scale`]. The planes are ingested into an
//! `rgba16float` level 0 (the layer path's ingest stage), the box levels down to `⌊L⌋` are built
//! by the mip stage, `fs_scale` (`scale.wgsl`) samples that level bilinearly into an
//! `rgba32float` picture of the output size, `fs_luma` and `fs_chroma` write its NV12 planes
//! (`r8unorm`, `rg8unorm`), and both are read back. A frame feed (`scale_feed_coded`, 6B-2
//! Task 15) instead runs `fs_feed_rgb` (`rgba8unorm`, alpha dropped on readback) or
//! `fs_feed_gray` (`r8unorm`) on the same scaled picture. Runs inside the compositor's error
//! scopes.

use fin_core::CoreError;
use fin_media::Size;
use serde_json::json;

use crate::device::Gpu;
use crate::gpu::{Compositor, bind, pass, too_large, uniform, view};
use crate::ingest::{self, level_key};
use crate::mipgen::chain_sizes;
use crate::nv12::Nv12Frame;
use crate::pipelines::Stage;
use crate::pool::Key;
use crate::readback;
use crate::scale::{code8, cpu, scale_level};
use crate::source::{SourceFrame, readable};
use fin_media::jobs::FeedFormat;

/// What `encode_scale` reads back.
#[derive(Clone, Copy)]
enum Planes {
    Nv12,
    Rgba,
    /// A frame feed's `rgb8` (`fs_feed_rgb`, four bytes a texel, alpha unused).
    Rgb8,
    /// A frame feed's `gray8` (`fs_feed_gray`).
    Gray8,
}

/// The scaled picture before NV12: full `f32`, so the planes are made from what the reference
/// keeps.
pub(crate) const SCALED: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// A frame feed's `rgb8` target (the readback drops its alpha byte).
pub(crate) const FEED_RGB: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) const LUMA: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
pub(crate) const CHROMA: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;

fn key(width: u32, height: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> Key {
    Key {
        width,
        height,
        format,
        usage,
        mips: 1,
        depth: 1,
    }
}

impl Compositor {
    /// `src` (coded orientation) scaled to `out` as BT.709 limited-range NV12 (module docs of
    /// [`crate::scale`]). `UNSUPPORTED_PIXEL_FORMAT` for a picture a compositor cannot read,
    /// `MEDIA_LIMIT` past the GPU's texture size, and the GPU's errors as `render` maps them.
    /// On a CPU adapter, the shapes [`Compositor::scales_on_cpu`] names are computed by
    /// [`crate::scale::cpu`] instead (the same errors come first).
    pub fn scale_nv12(
        &mut self,
        gpu: &Gpu,
        src: &SourceFrame,
        out: Size,
    ) -> Result<Nv12Frame, CoreError> {
        // Reset first: a scale that fails leaves no earlier frame's path or readback behind.
        self.last_readback_micros = 0;
        self.last_scale_on_cpu = false;
        self.check_scale(gpu, src, out)?;
        // `check_scale` has checked `readable` and the 2 × 2 floor: the rest of the shape is left.
        self.last_scale_on_cpu = self.cpu_path(gpu, src, out);
        if self.last_scale_on_cpu {
            return Ok(cpu::halve(src, out, cpu::threads()));
        }
        let buffers = self.scoped(gpu, out, |c| c.encode_scale(gpu, src, out, Planes::Nv12))?;
        let (cw, ch) = (out.width.div_ceil(2), out.height.div_ceil(2));
        // The scale is waited for first, so the readback time is the planes' map and copy out
        // alone (#113: the proxy's `render.stats` tell the two apart).
        readback::wait(gpu)?;
        let started = std::time::Instant::now();
        let y = readback::read_bytes(gpu, &buffers[0], out.width, out.height, 1)?;
        let uv = readback::read_bytes(gpu, &buffers[1], cw, ch, 2)?;
        self.last_readback_micros =
            u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok(Nv12Frame { size: out, y, uv })
    }

    /// `src` (coded orientation) scaled to `out` as opaque 8-bit RGBA, row-major (the pictures
    /// of thumbnails and filmstrips): the scaled R′G′B′ picture clamped to 0…1, scaled to 255 and
    /// rounded half to even, as `reference::scale::scale_rgba8` does. The same errors as
    /// [`Compositor::scale_nv12`].
    pub fn scale_rgba8(
        &mut self,
        gpu: &Gpu,
        src: &SourceFrame,
        out: Size,
    ) -> Result<Vec<u8>, CoreError> {
        self.check_scale(gpu, src, out)?;
        let buffers = self.scoped(gpu, out, |c| c.encode_scale(gpu, src, out, Planes::Rgba))?;
        let raw = readback::read_bytes(gpu, &buffers[0], out.width, out.height, 16)?;
        Ok(raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .enumerate()
            .map(|(i, v)| if i % 4 == 3 { 255 } else { code8(v) })
            .collect())
    }

    /// `src` scaled to `coded` (coded orientation) as a frame feed of `format`, tight rows
    /// (`scale/feed.rs` applies the rotation). The same errors as [`Compositor::scale_nv12`].
    pub(crate) fn scale_feed_coded(
        &mut self,
        gpu: &Gpu,
        src: &SourceFrame,
        coded: Size,
        format: FeedFormat,
    ) -> Result<Vec<u8>, CoreError> {
        self.check_scale(gpu, src, coded)?;
        let planes = match format {
            FeedFormat::Rgb8 => Planes::Rgb8,
            FeedFormat::Gray8 => Planes::Gray8,
        };
        let buffers = self.scoped(gpu, coded, |c| c.encode_scale(gpu, src, coded, planes))?;
        Ok(match format {
            FeedFormat::Rgb8 => {
                let raw = readback::read_bytes(gpu, &buffers[0], coded.width, coded.height, 4)?;
                raw.as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|t| [t[0], t[1], t[2]])
                    .collect()
            }
            FeedFormat::Gray8 => {
                readback::read_bytes(gpu, &buffers[0], coded.width, coded.height, 1)?
            }
        })
    }

    /// Whether [`Compositor::scale_nv12`] computes `src` scaled to `out` on the CPU: the path
    /// is allowed ([`Compositor::set_cpu_scale`]), `gpu` is a CPU adapter (lavapipe, WARP,
    /// whose rasteriser is far slower than [`crate::scale::cpu`]), the shape
    /// [qualifies](cpu::qualifies), and the source fits the GPU's texture size (past it the
    /// GPU path's `MEDIA_LIMIT` stands).
    pub fn scales_on_cpu(&self, gpu: &Gpu, src: &SourceFrame, out: Size) -> bool {
        // A query on its own, so `check_scale`'s checks are repeated here.
        readable(src).is_ok() && out.width >= 2 && out.height >= 2 && self.cpu_path(gpu, src, out)
    }

    /// [`Compositor::scales_on_cpu`] for a source and size `check_scale` has passed.
    fn cpu_path(&self, gpu: &Gpu, src: &SourceFrame, out: Size) -> bool {
        let max = gpu.device().limits().max_texture_dimension_2d;
        self.cpu_scale()
            && gpu.is_software()
            && src.size.width <= max
            && src.size.height <= max
            && cpu::shape(src, out)
    }

    fn check_scale(&mut self, gpu: &Gpu, src: &SourceFrame, out: Size) -> Result<(), CoreError> {
        gpu.check_lost()?;
        let _ = gpu.take_uncaptured();
        readable(src).map_err(|details| {
            CoreError::new(
                "UNSUPPORTED_PIXEL_FORMAT",
                "the compositor cannot read this picture",
            )
            .with_details(details)
        })?;
        if out.width < 2 || out.height < 2 {
            return Err(
                CoreError::new("INVALID_OP", "a scaled picture is at least 2 × 2")
                    .with_details(json!({ "width": out.width, "height": out.height })),
            );
        }
        Ok(())
    }

    fn encode_scale(
        &mut self,
        gpu: &Gpu,
        src: &SourceFrame,
        out: Size,
        planes_out: Planes,
    ) -> Result<Vec<wgpu::Buffer>, CoreError> {
        let (device, queue) = (gpu.device(), gpu.queue());
        let max = device.limits().max_texture_dimension_2d;
        if src.size.width > max || src.size.height > max {
            return Err(too_large("source picture", src.size, max));
        }
        if out.width > max || out.height > max {
            return Err(too_large("output", out, max));
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        // Ingest into level 0, then the box levels down to ⌊L⌋.
        let planes = ingest::upload(device, queue, &mut self.pool, src)?;
        let level = scale_level(src.size, out).floor();
        let sizes = chain_sizes(src.size.width, src.size.height, level);
        let levels: Vec<wgpu::Texture> = sizes
            .iter()
            .map(|&(w, h)| self.pool.acquire(device, level_key(w, h)))
            .collect::<Result<_, _>>()?;
        let pi = self.pipelines.get(device, ingest::stage(src.format));
        let ub = uniform(gpu, &ingest::uniforms(src));
        let pv: Vec<_> = planes.iter().map(view).collect();
        let mut res = vec![ub.as_entire_binding()];
        res.extend(pv.iter().map(wgpu::BindingResource::TextureView));
        pass(
            &mut enc,
            &levels[0],
            clear,
            &pi,
            &bind(device, &pi, res),
            None,
        );
        for k in 1..levels.len() {
            let pm = self.pipelines.get(device, Stage::Mip);
            let above = view(&levels[k - 1]);
            let g = bind(
                device,
                &pm,
                vec![wgpu::BindingResource::TextureView(&above)],
            );
            pass(&mut enc, &levels[k], clear, &pm, &g, None);
        }
        let from = &levels[(level as usize).min(levels.len() - 1)];

        // Bilinear to the output size, at full precision.
        let target = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let scaled = self.pool.acquire(
            device,
            key(
                out.width,
                out.height,
                SCALED,
                target | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            ),
        )?;
        let ps = self.pipelines.get(device, Stage::Scale);
        let ub = uniform(
            gpu,
            &[
                from.width() as f32,
                from.height() as f32,
                out.width as f32,
                out.height as f32,
            ],
        );
        let fv = view(from);
        let g = bind(
            device,
            &ps,
            vec![
                ub.as_entire_binding(),
                wgpu::BindingResource::TextureView(&fv),
            ],
        );
        pass(&mut enc, &scaled, clear, &ps, &g, None);

        let copy = target | wgpu::TextureUsages::COPY_SRC;
        let feed = match planes_out {
            Planes::Nv12 => None,
            Planes::Rgba => {
                let b = readback::staging(device, out.width, out.height, 16);
                readback::copy_bytes(&mut enc, &scaled, &b, out.width, out.height, 16);
                queue.submit([enc.finish()]);
                return Ok(vec![b]);
            }
            Planes::Rgb8 => Some((Stage::FeedRgb, FEED_RGB, 4)),
            Planes::Gray8 => Some((Stage::FeedGray, LUMA, 1)),
        };
        if let Some((stage, format, bpp)) = feed {
            let t = self
                .pool
                .acquire(device, key(out.width, out.height, format, copy))?;
            let p = self.pipelines.get(device, stage);
            let sv = view(&scaled);
            let g =
                crate::gpu::bind_from(device, &p, 2, vec![wgpu::BindingResource::TextureView(&sv)]);
            pass(&mut enc, &t, clear, &p, &g, None);
            let b = readback::staging(device, out.width, out.height, bpp);
            readback::copy_bytes(&mut enc, &t, &b, out.width, out.height, bpp);
            queue.submit([enc.finish()]);
            return Ok(vec![b]);
        }

        // The NV12 planes.
        let (cw, ch) = (out.width.div_ceil(2), out.height.div_ceil(2));
        let luma = self
            .pool
            .acquire(device, key(out.width, out.height, LUMA, copy))?;
        let chroma = self.pool.acquire(device, key(cw, ch, CHROMA, copy))?;
        let sv = view(&scaled);
        for (stage, plane) in [(Stage::Luma, &luma), (Stage::Chroma, &chroma)] {
            let p = self.pipelines.get(device, stage);
            let g =
                crate::gpu::bind_from(device, &p, 2, vec![wgpu::BindingResource::TextureView(&sv)]);
            pass(&mut enc, plane, clear, &p, &g, None);
        }
        let by = readback::staging(device, out.width, out.height, 1);
        let buv = readback::staging(device, cw, ch, 2);
        readback::copy_bytes(&mut enc, &luma, &by, out.width, out.height, 1);
        readback::copy_bytes(&mut enc, &chroma, &buv, cw, ch, 2);
        queue.submit([enc.finish()]);
        Ok(vec![by, buv])
    }
}
