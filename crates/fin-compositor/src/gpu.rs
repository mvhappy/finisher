//! The wgpu compositor (spec §5.1): per layer, the picture (video planes, or a premultiplied
//! RGBA8 raster) is uploaded and ingested into a premultiplied `rgba16float` source, the mip
//! levels it needs are built, and the layer pass samples at the explicit level with analytic
//! coverage, fused with a fixed-function blend onto the premultiplied `rgba16float`
//! accumulation (`normal`, `screen`, `add`) or written to a scratch target that `blend.wgsl`
//! composites into the other ping-pong target. The accumulation starts opaque black (a group
//! transparent, 6D Decision 4). A layer with stages (effects, a mask) is boxed down to its
//! processed level, run through its stage passes in scratch targets and boxed again before the
//! layer pass (6D Decision 5, `scratch.rs`). An adjustment layer runs its effects on the
//! accumulation and `adjust.wgsl` mixes the result into the other ping-pong target (6D
//! Decision 10, `adjust/gpu.rs`). A transition draws its two sides onto two accumulations
//! started from one copy of `below` and mixes them in `blend.wgsl`'s `fs_mix` (the pro
//! dissolve, `transition/gpu.rs`). The output pass converts to `rgba8unorm`, read back with
//! 256-byte rows.
//!
//! Pipelines are made once per (stage, mode) on first use; intermediates come from the texture
//! pool. Each frame runs inside out-of-memory, internal and validation error scopes. After
//! `GPU_DEVICE_LOST`, make a new [`Gpu`] and a new `Compositor`.

use fin_core::CoreError;
use fin_core::eval::{FramePlan, Layer};
use fin_media::{Rotation, Size};

use crate::accum::Start;
use crate::blend;
use crate::device::{Gpu, map_error};
pub(crate) use crate::gpu_pass::{ACC, OUT, bind, bind_from, pass, too_large, uniform, view};
use crate::gpu_pass::{Frame, clear};
use crate::group::Group;
use crate::ingest;
use crate::layer;
use crate::memory;
use crate::mipgen::{chain_sizes, pick};
use crate::output::RenderOutput;
use crate::picture::{FramePair, PartPicture, Picture, PictureProvider};
use crate::pipelines::Pipelines;
pub use crate::pipelines::Stage;
use crate::placement::place_in;
use crate::pool::{Key, Pool, PoolStats};
use crate::readback::{self, Readback};
use crate::source::{Draw, walk};
use crate::stage_inputs::InputCache;
use crate::stages::StageChain;

/// What a layer pass samples: a provider's picture (ingested into level 0; a blended clip's
/// two frames ingested and mixed, 6D Decision 26), or a group's accumulation (level 0 as it is,
/// shown at its display size; 6D Decision 11).
#[derive(Clone, Copy)]
pub(crate) enum Source<'a, 'p> {
    Picture(&'a FramePair<'p>),
    Group(&'a wgpu::Texture, Size),
}

impl Source<'_, '_> {
    fn size(&self) -> Size {
        match self {
            Source::Picture(p) => p.a.size(),
            Source::Group(t, _) => Size::new(t.width(), t.height()),
        }
    }

    fn display(&self) -> Size {
        match self {
            Source::Picture(p) => p.a.display(),
            Source::Group(_, d) => *d,
        }
    }

    fn rotation(&self) -> Rotation {
        match self {
            Source::Picture(p) => p.a.rotation(),
            Source::Group(..) => Rotation::R0,
        }
    }

    /// Where a caption's raster lies in its base box (6D Task 20).
    fn part(&self) -> Option<crate::RectF64> {
        match self {
            Source::Picture(p) => p.a.part(),
            Source::Group(..) => None,
        }
    }
}

/// The GPU compositor: pipelines, the texture pool, the sampler and the readback buffer.
pub struct Compositor {
    pub(crate) pipelines: Pipelines,
    pub(crate) pool: Pool,
    /// The stage inputs uploaded (LUTs, mattes), by `Arc`.
    pub(crate) inputs: InputCache,
    pub(crate) sampler: wgpu::Sampler,
    readback: Readback,
    shader_blends: bool,
    /// Whether `scale_nv12` may take the CPU path on a software adapter (`scale::cpu`).
    cpu_scale: bool,
    /// The last render's or GPU `scale_nv12`'s readback (map and copy out), for diagnostics.
    pub(crate) last_readback_micros: u64,
    /// The last `scale_nv12` took the CPU path (`scale::cpu`), for diagnostics.
    pub(crate) last_scale_on_cpu: bool,
}

impl Compositor {
    pub fn new(gpu: &Gpu) -> Compositor {
        let device = gpu.device();
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fin-compositor bilinear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        Compositor {
            pipelines: Pipelines::new(device),
            pool: Pool::default(),
            inputs: InputCache::default(),
            sampler,
            readback: Readback::default(),
            shader_blends: false,
            cpu_scale: true,
            last_readback_micros: 0,
            last_scale_on_cpu: false,
        }
    }

    /// Microseconds the last successful [`Compositor::render`] or [`Compositor::scale_nv12`]
    /// spent mapping and copying its output out of the GPU once the GPU had finished the work
    /// (`render.stats`' `readback` phase; the GPU's execution is the caller's `composite`). 0
    /// after a scale on the CPU path, which reads nothing back.
    pub fn last_readback_micros(&self) -> u64 {
        self.last_readback_micros
    }

    /// Whether the last [`Compositor::scale_nv12`] was computed on the CPU
    /// ([`Compositor::scales_on_cpu`]): its time is the CPU's, and nothing was read back.
    pub fn last_scale_on_cpu(&self) -> bool {
        self.last_scale_on_cpu
    }

    /// Sends every blend mode through `blend.wgsl`, never a fixed-function blend (to check the
    /// two agree; renders stay within T1 of the reference either way).
    pub fn set_shader_blends(&mut self, on: bool) {
        self.shader_blends = on;
    }

    /// Lets [`Compositor::scale_nv12`] take the CPU path on a software adapter (the default),
    /// or keeps every scale on the GPU (to check and time the GPU path there).
    pub fn set_cpu_scale(&mut self, on: bool) {
        self.cpu_scale = on;
    }

    /// Whether the CPU path is allowed ([`Compositor::set_cpu_scale`]).
    pub(crate) fn cpu_scale(&self) -> bool {
        self.cpu_scale
    }

    /// How many pipelines were created, and for which stages.
    pub fn pipelines_created(&self) -> usize {
        self.pipelines.created
    }

    pub fn pipeline_stages(&self) -> Vec<Stage> {
        self.pipelines.map.keys().copied().collect()
    }

    pub fn pool_stats(&self) -> PoolStats {
        self.pool.stats()
    }

    /// How many stage inputs (LUT and matte textures) were uploaded since the compositor was
    /// made: once per `Arc` a frame (pooled uploads, `stage_inputs.rs`).
    pub fn stage_inputs_uploaded(&self) -> usize {
        self.inputs.uploaded
    }

    /// Renders `plan` at `out` (the plan's resolution scaled to `out`) onto the opaque black
    /// frame.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        out: Size,
    ) -> Result<RenderOutput, CoreError> {
        self.render_with(gpu, plan, src, out, Start::OpaqueBlack)
    }

    /// Renders `plan` at `out` from `start`; the output is the premultiplied accumulation as
    /// 8-bit RGBA (alpha 255 from the opaque start).
    pub fn render_with(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        out: Size,
        start: Start,
    ) -> Result<RenderOutput, CoreError> {
        gpu.check_lost()?;
        let _ = gpu.take_uncaptured();
        if out.width == 0 || out.height == 0 {
            let (skipped, _) = walk(plan, src, out, |_| Ok::<(), CoreError>(()))?;
            return Ok(RenderOutput {
                size: out,
                rgba8: Vec::new(),
                skipped,
            });
        }
        let (skipped, buffer) = self.scoped(gpu, out, |c| c.encode(gpu, plan, src, out, start))?;
        // The render is waited for first, so the readback time is the map and copy out alone,
        // as `scale_nv12`'s is (#113).
        readback::wait(gpu)?;
        let started = std::time::Instant::now();
        let rgba8 = readback::read(gpu, &buffer, out.width, out.height)?;
        self.last_readback_micros =
            u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok(RenderOutput {
            size: out,
            rgba8,
            skipped,
        })
    }

    /// Runs `f` (which records and submits GPU work for an output of `out`) inside
    /// out-of-memory, internal and validation error scopes, as a frame of the pool (its caps,
    /// [`crate::memory`]); the first error a scope caught, or a lost device, wins over `f`'s own
    /// answer. Anything but `INTERNAL` clears the pool and the readback buffer.
    pub(crate) fn scoped<T>(
        &mut self,
        gpu: &Gpu,
        out: Size,
        f: impl FnOnce(&mut Self) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        self.pool.begin_frame(memory::frame_cap(out));
        let oom = gpu
            .device()
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        // A pipeline the backend failed to compile (an FXC error) is an internal error, and
        // the cause of the validation errors that follow it; it is reported first.
        let internal = gpu.device().push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = gpu.device().push_error_scope(wgpu::ErrorFilter::Validation);
        let encoded = f(self);
        let invalid = pollster::block_on(validation.pop());
        let broken = pollster::block_on(internal.pop());
        let no_memory = pollster::block_on(oom.pop());
        self.pool.end_frame(memory::retained_cap(out));
        self.inputs.end_frame();
        let failed = gpu
            .check_lost()
            .and_then(|()| no_memory.map_or(Ok(()), |e| Err(map_error(&e))))
            .and_then(|()| broken.map_or(Ok(()), |e| Err(map_error(&e))))
            .and_then(|()| invalid.map_or(Ok(()), |e| Err(map_error(&e))))
            .and_then(|()| gpu.take_uncaptured());
        if let Err(e) = failed {
            if e.code != "INTERNAL" {
                self.pool.clear();
                self.inputs.clear();
                self.readback.clear();
            }
            return Err(e);
        }
        encoded
    }

    fn encode(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        out: Size,
        start: Start,
    ) -> Result<(Vec<crate::Skipped>, wgpu::Buffer), CoreError> {
        let device = gpu.device();
        let max = device.limits().max_texture_dimension_2d;
        if out.width > max || out.height > max {
            return Err(too_large("output", out, max));
        }
        let acc_key = Key {
            width: out.width,
            height: out.height,
            format: ACC,
            // Copied from when a transition opens (`transition/gpu.rs`).
            usage: ingest::SOURCE_USAGE
                .union(wgpu::TextureUsages::COPY_SRC)
                .union(wgpu::TextureUsages::COPY_DST),
            mips: 1,
            depth: 1,
        };
        let acc = [
            self.pool.acquire(device, acc_key)?,
            self.pool.acquire(device, acc_key)?,
        ];
        let mut f = Frame {
            gpu,
            enc: device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default()),
            acc,
            cur: 0,
            upper: None,
            acc_key,
            resolution: plan.resolution,
            out,
            parents: Vec::new(),
            mattes: Vec::new(),
        };
        let colour = match start {
            Start::OpaqueBlack => wgpu::Color::BLACK,
            Start::Transparent => wgpu::Color::TRANSPARENT,
        };
        clear(&mut f.enc, &f.acc[0], colour);
        let (skipped, bound) = walk(plan, src, out, |d| match d {
            Draw::Layer(l, pic, chain, onto) => self.onto(&mut f, onto, |c, f| {
                c.draw(f, l, Source::Picture(pic), chain)
            }),
            Draw::Adjust(a, onto) => self.onto(&mut f, onto, |c, f| c.adjust(f, a)),
            Draw::Open => self.open(&mut f),
            Draw::Close(c) => {
                self.close(&mut f, c);
                Ok(())
            }
            Draw::Push(g) => self.push(&mut f, g),
            Draw::Pop(l, g, chain, onto) => self.pop(&mut f, l, g, chain, onto),
            Draw::MatteOpen => {
                let g = Group::matte(f.resolution, f.out);
                self.push(&mut f, &g)
            }
            Draw::MatteClose(key) => {
                self.matte_close(&mut f, key);
                Ok(())
            }
        })?;
        debug_assert!(f.parents.is_empty(), "every group closed");
        let target = self.pool.acquire(
            device,
            Key {
                width: out.width,
                height: out.height,
                format: OUT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                mips: 1,
                depth: 1,
            },
        )?;
        // The walk's bound holds what the pool handed out (`memory::Ledger`).
        debug_assert!(
            self.pool.stats().peak <= bound,
            "the pool held {} bytes, past the walk's bound {bound}",
            self.pool.stats().peak
        );
        let p = self.pipelines.get(device, Stage::Output);
        let acc_view = view(&f.acc[f.cur]);
        // `fs_output` reads `acc` only (binding 1 of blend.wgsl).
        let g = bind_from(
            device,
            &p,
            1,
            vec![wgpu::BindingResource::TextureView(&acc_view)],
        );
        pass(
            &mut f.enc,
            &target,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &p,
            &g,
            None,
        );
        let buffer = self.readback.buffer(device, out.width, out.height);
        readback::copy(&mut f.enc, &target, &buffer, out.width, out.height);
        gpu.queue().submit([f.enc.finish()]);
        Ok((skipped, buffer))
    }

    /// Ingests `pic` into level 0 of `levels`.
    pub(crate) fn ingest(
        &mut self,
        f: &mut Frame<'_>,
        pic: &Picture,
        level0: &wgpu::Texture,
    ) -> Result<(), CoreError> {
        let (device, queue) = (f.gpu.device(), f.gpu.queue());
        let (stage, uniforms, planes) = match pic {
            Picture::Yuv(src) => (
                ingest::stage(src.format),
                ingest::uniforms(src).to_vec(),
                ingest::upload(device, queue, &mut self.pool, src)?,
            ),
            Picture::Rgba(r) | Picture::Part(PartPicture { raster: r, .. }) => (
                Stage::IngestRgba,
                ingest::rgba_uniforms(r).to_vec(),
                vec![ingest::upload_rgba(device, queue, &mut self.pool, r)?],
            ),
        };
        let pi = self.pipelines.get(device, stage);
        let ub = uniform(f.gpu, &uniforms);
        let pv: Vec<_> = planes.iter().map(view).collect();
        let mut res = vec![ub.as_entire_binding()];
        res.extend(pv.iter().map(wgpu::BindingResource::TextureView));
        let g = bind(device, &pi, res);
        pass(
            &mut f.enc,
            level0,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &pi,
            &g,
            None,
        );
        Ok(())
    }

    /// Draws layer `l` from `src` (a picture, ingested; or a group's accumulation, sampled as
    /// it is) with its stage chain onto the current accumulation. The draw's intermediates
    /// (levels, stage passes, blend scratch) go back to the pool once its passes are recorded
    /// (`memory`: one draw's at a time); its uploads stay out until the frame ends.
    pub(crate) fn draw(
        &mut self,
        f: &mut Frame<'_>,
        l: &Layer,
        src: Source<'_, '_>,
        chain: &StageChain,
    ) -> Result<(), CoreError> {
        let mark = self.pool.mark();
        let drawn = self.draw_once(f, l, src, chain);
        self.pool.release_since(mark);
        drawn
    }

    fn draw_once(
        &mut self,
        f: &mut Frame<'_>,
        l: &Layer,
        src: Source<'_, '_>,
        chain: &StageChain,
    ) -> Result<(), CoreError> {
        let size = src.size();
        let Some(p) = place_in(
            l,
            size,
            src.display(),
            src.rotation(),
            src.part(),
            f.resolution,
            f.out,
        ) else {
            return Ok(());
        };
        let Some(edges) = layer::edges(&p.quad) else {
            return Ok(());
        };
        if p.is_empty() {
            return Ok(());
        }
        let device = f.gpu.device();
        let max = device.limits().max_texture_dimension_2d;
        if size.width > max || size.height > max {
            return Err(too_large("source picture", size, max));
        }
        // Ingest into level 0 (a group's accumulation is level 0), then the levels the sample
        // needs; with stages, the levels down to the processed one, the stages, and the
        // processed picture's own levels, sampled at `L − ℓ − level_delta` (6D Decision 5).
        let to = if chain.is_empty() {
            p.level
        } else {
            f64::from(chain.context.level)
        };
        let sizes = chain_sizes(size.width, size.height, to);
        let mut levels: Vec<wgpu::Texture> = Vec::with_capacity(sizes.len());
        match src {
            Source::Picture(pair) => {
                let level0 = self.scratch(device, size.width, size.height)?;
                self.ingest_pair(f, pair, &level0)?;
                levels.push(level0);
            }
            Source::Group(t, _) => levels.push(t.clone()),
        }
        for &(w, h) in &sizes[1..] {
            levels.push(self.scratch(device, w, h)?);
        }
        self.box_levels(f, &levels);
        let mut level = p.level;
        if !chain.is_empty() {
            debug_assert_eq!(levels.len(), chain.context.level as usize + 1);
            let input = levels.pop().expect("level 0");
            let (processed, delta) = self.run_stages(f, input, chain)?;
            level = p.level - f64::from(chain.context.level) - f64::from(delta);
            let sizes = chain_sizes(processed.width(), processed.height(), level);
            levels = vec![processed];
            for &(w, h) in &sizes[1..] {
                levels.push(self.scratch(device, w, h)?);
            }
            self.box_levels(f, &levels);
        }
        let (lo, hi, frac) = pick(levels.len(), level);
        let alpha = l.opacity.clamp(0.0, 1.0) as f32;
        let fused = match (self.shader_blends, blend::fused(l.blend)) {
            (false, Some(_)) => Some(blend::index(l.blend)),
            _ => None,
        };
        let pl = self.pipelines.get(device, Stage::Layer(fused));
        let ub = uniform(f.gpu, &layer::uniforms(&p, &edges, frac, alpha));
        let (lv, hv) = (view(&levels[lo]), view(&levels[hi]));
        let g = bind(
            device,
            &pl,
            vec![
                ub.as_entire_binding(),
                wgpu::BindingResource::TextureView(&lv),
                wgpu::BindingResource::TextureView(&hv),
                wgpu::BindingResource::Sampler(&self.sampler),
            ],
        );
        let [x0, y0, x1, y1] = p.bounds;
        let scissor = Some([x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32]);
        if fused.is_some() {
            pass(
                &mut f.enc,
                &f.acc[f.cur],
                wgpu::LoadOp::Load,
                &pl,
                &g,
                scissor,
            );
            return Ok(());
        }
        let scratch = self.pool.acquire(device, f.acc_key)?;
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        pass(&mut f.enc, &scratch, clear, &pl, &g, scissor);
        let pb = self
            .pipelines
            .get(device, Stage::Blend(blend::index(l.blend)));
        let (av, sv) = (view(&f.acc[f.cur]), view(&scratch));
        // `fs_blend` reads `acc` and `layer` only (bindings 1 and 2 of blend.wgsl).
        let g = bind_from(
            device,
            &pb,
            1,
            vec![
                wgpu::BindingResource::TextureView(&av),
                wgpu::BindingResource::TextureView(&sv),
            ],
        );
        let next = 1 - f.cur;
        pass(
            &mut f.enc,
            &f.acc[next],
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &pb,
            &g,
            None,
        );
        f.cur = next;
        Ok(())
    }
}
