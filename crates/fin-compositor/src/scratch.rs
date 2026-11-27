//! Scratch targets in source space (6D Decision 5): a layer with stages is ingested and boxed
//! down to its processed level `ℓ`, each stage pass then renders into a fresh target of its size
//! and format from the texture pool (premultiplied `rgba16float`, or `r16float` for a mask's
//! single-value passes) (a box-down pass through the mip
//! pass), reading the picture and the inputs its [`StagePass`](crate::stages::StagePass)
//! names (a pass's target goes back to the pool once the last pass of its stage that reads it
//! has run), and the result gets its own box chain for the layer pass. The pool recycles the
//! targets when the frame ends, so a steady sequence of frames allocates nothing after its
//! first; the stage inputs are uploaded once per `Arc` a frame, from the pool too
//! (`stage_inputs.rs`).

use fin_core::CoreError;
use fin_media::Size;

use crate::gpu::Compositor;
use crate::gpu_pass::{Frame, bind, bind_from, pass, too_large, uniform, view};
use crate::ingest::level_key;
use crate::pipelines::SINGLE;
use crate::pipelines::Stage;
use crate::stages::pass::{Bound, Step, execute};
use crate::stages::{
    PassFormat, PassInput, PassOp, Stage as ChainStage, StageChain, StageInput, StagePass,
};

/// The index of `pass` in `stage`.
fn pass_index(stage: &ChainStage, pass: &StagePass) -> usize {
    stage
        .passes
        .iter()
        .position(|p| std::ptr::eq(p, pass))
        .expect("a pass of its stage")
}

/// For each pass of `stage`, the last pass of the stage that reads its target (`None`: none
/// does; the stage's last target is its output, read after it).
fn last_reads(stage: &ChainStage) -> Vec<Option<usize>> {
    let mut last = vec![None; stage.passes.len()];
    for (j, p) in stage.passes.iter().enumerate() {
        let reads = std::iter::once(p.input).chain(p.inputs.iter().filter_map(|i| match i {
            StageInput::Picture(sel) => Some(*sel),
            _ => None,
        }));
        for sel in reads {
            let k = match sel {
                PassInput::Previous if j > 0 => j - 1,
                PassInput::Pass(n) => n,
                _ => continue,
            };
            last[k] = Some(j);
        }
    }
    last
}

impl Compositor {
    /// A scratch picture of `width × height` texels (premultiplied `rgba16float`, rendered to
    /// and sampled), from the pool.
    pub(crate) fn scratch(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Result<wgpu::Texture, CoreError> {
        self.pool.acquire(device, level_key(width, height))
    }

    /// `to` as the exact 2×2 box of `above` (`mip.wgsl`).
    fn box_into(&mut self, f: &mut Frame<'_>, above: &wgpu::Texture, to: &wgpu::Texture) {
        let device = f.gpu.device();
        let stage = if to.format() == SINGLE {
            Stage::MipSingle
        } else {
            Stage::Mip
        };
        let pm = self.pipelines.get(device, stage);
        let av = view(above);
        let g = bind(device, &pm, vec![wgpu::BindingResource::TextureView(&av)]);
        pass(
            &mut f.enc,
            to,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &pm,
            &g,
            None,
        );
    }

    /// Levels `1…` of `levels` from level 0, each the exact 2×2 box of the one above.
    pub(crate) fn box_levels(&mut self, f: &mut Frame<'_>, levels: &[wgpu::Texture]) {
        for k in 1..levels.len() {
            self.box_into(f, &levels[k - 1], &levels[k]);
        }
    }

    /// `input` (the processed level `ℓ`) through every pass of `chain`, each into a new
    /// scratch target of its size (the stage ABI of [`crate::stages`]: uniforms at binding 0,
    /// padded to whole `vec4f`s; its picture at 1; its inputs at 2, 3, …); the processed
    /// picture and its level below `ℓ` ([`StageChain::level_delta`]).
    pub(crate) fn run_stages(
        &mut self,
        f: &mut Frame<'_>,
        input: wgpu::Texture,
        chain: &StageChain,
    ) -> Result<(wgpu::Texture, u32), CoreError> {
        let max = f.gpu.device().limits().max_texture_dimension_2d;
        let inputs = chain
            .stages
            .iter()
            .flat_map(|s| &s.passes)
            .flat_map(|p| &p.inputs);
        for i in inputs {
            if let StageInput::Matte(m) = i
                && (m.size.width > max || m.size.height > max)
            {
                return Err(too_large("matte", m.size, max));
            }
        }
        let size_of = |t: &wgpu::Texture| Size::new(t.width(), t.height());
        // A pass whose target the pool refuses stops the chain: the error is the answer (the
        // frame is not submitted), the input stands in for the pictures not made.
        let mut failed = None;
        // The stage being run and the targets its passes made so far (released once their
        // last reader in the stage has run).
        let mut current: Option<(*const ChainStage, Vec<Option<wgpu::Texture>>)> = None;
        let done = execute(
            &chain.stages,
            input,
            chain.context.processed,
            size_of,
            |step| {
                if failed.is_some() {
                    return step.src.clone();
                }
                let src = step.src.clone();
                let (stage, j) = (step.stage, pass_index(step.stage, step.pass));
                // Released below once its readers ran: drawn by this frame's passes, after
                // the draw's mark (`Pool::mark`), so the release keeps the mark's invariant.
                let out = self.run_pass(f, step).unwrap_or_else(|e| {
                    failed = Some(e);
                    src
                });
                if current
                    .as_ref()
                    .is_none_or(|(s, _)| !std::ptr::eq(*s, stage))
                {
                    current = Some((stage, Vec::new()));
                }
                let (_, made) = current.as_mut().expect("just set");
                made.push(Some(out.clone()));
                for (k, last) in last_reads(stage).into_iter().enumerate() {
                    if failed.is_none()
                        && last == Some(j)
                        && k + 1 < stage.passes.len()
                        && let Some(t) = made.get_mut(k).and_then(Option::take)
                    {
                        self.pool.release(&t);
                    }
                }
                out
            },
        );
        failed.map_or(Ok(done), Err)
    }

    /// One pass into a new target (the pool may refuse it).
    fn run_pass(
        &mut self,
        f: &mut Frame<'_>,
        step: Step<'_, wgpu::Texture>,
    ) -> Result<wgpu::Texture, CoreError> {
        let (device, queue) = (f.gpu.device(), f.gpu.queue());
        let mut key = level_key(step.size.width, step.size.height);
        if step.pass.format == PassFormat::Single {
            key.format = SINGLE;
        }
        let target = self.pool.acquire(device, key)?;
        let shader = match step.pass.op {
            PassOp::BoxDown => {
                self.box_into(f, step.src, &target);
                return Ok(target);
            }
            PassOp::Shader(s) => s,
        };
        let stage = match step.pass.format {
            PassFormat::Rgba => Stage::Effect(shader),
            PassFormat::Single => Stage::EffectSingle(shader),
        };
        let pl = self.pipelines.get(device, stage);
        let mut textures = vec![step.src.clone()];
        for i in &step.inputs {
            textures.push(match i {
                Bound::Lut3d(l) => self.inputs.lut(device, queue, &mut self.pool, l)?,
                Bound::Matte(m) => self.inputs.matte(device, queue, &mut self.pool, m)?,
                Bound::Picture(t) => (*t).clone(),
                Bound::Track(k) => f
                    .mattes
                    .iter()
                    .find(|(key, _)| key == *k)
                    .map(|(_, t)| t.clone())
                    .ok_or_else(|| {
                        CoreError::new("INTERNAL", "a track matte read before it was made")
                    })?,
            });
        }
        let views: Vec<_> = textures.iter().map(view).collect();
        let mut res: Vec<_> = views
            .iter()
            .map(wgpu::BindingResource::TextureView)
            .collect();
        let ub;
        let g = if step.pass.uniforms.is_empty() {
            bind_from(device, &pl, 1, res)
        } else {
            let mut u = step.pass.uniforms.clone();
            u.resize(u.len().div_ceil(4) * 4, 0.0);
            ub = uniform(f.gpu, &u);
            res.insert(0, ub.as_entire_binding());
            bind(device, &pl, res)
        };
        pass(
            &mut f.enc,
            &target,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &pl,
            &g,
            None,
        );
        Ok(target)
    }
}
