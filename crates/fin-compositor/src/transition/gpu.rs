//! Transitions on the GPU ([`crate::transition`]): opening one copies the accumulation into a
//! second ping-pong pair (`below`); a layer draws onto the frame's pair, the second one or
//! both by swapping the pair into the frame; closing mixes the two in `blend.wgsl`'s `fs_mix`
//! into the frame's other target and returns the pair to the pool, so the frame holds one
//! extra pair however many transitions it has (they open and close one after another).

use fin_core::{CoreError, TransitionKind};

use crate::gpu::{Compositor, Stage, bind, pass, uniform, view};
use crate::gpu_pass::Frame;
use crate::transition::{Close, Onto};

/// Swaps the open transition's upper pair into `f` (and back on a second call).
fn swap_upper(f: &mut Frame<'_>) {
    if let Some((acc, cur)) = f.upper.as_mut() {
        std::mem::swap(&mut f.acc, acc);
        std::mem::swap(&mut f.cur, cur);
    }
}

impl Compositor {
    /// Runs `draw` onto the accumulations `onto` names: the frame's, the upper one, or both.
    pub(crate) fn onto(
        &mut self,
        f: &mut Frame<'_>,
        onto: Onto,
        mut draw: impl FnMut(&mut Self, &mut Frame<'_>) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let open = f.upper.is_some();
        if onto != Onto::Upper || !open {
            draw(self, f)?;
        }
        if onto != Onto::Lower && open {
            swap_upper(f);
            let r = draw(self, f);
            swap_upper(f);
            r?;
        }
        Ok(())
    }

    /// Opens a transition: the upper pair, its first target a copy of the accumulation.
    pub(crate) fn open(&mut self, f: &mut Frame<'_>) -> Result<(), CoreError> {
        let device = f.gpu.device();
        let upper = [
            self.pool.acquire(device, f.acc_key)?,
            self.pool.acquire(device, f.acc_key)?,
        ];
        f.enc.copy_texture_to_texture(
            f.acc[f.cur].as_image_copy(),
            upper[0].as_image_copy(),
            f.acc[f.cur].size(),
        );
        f.upper = Some((upper, 0));
        Ok(())
    }

    /// Closes it: the lower composite (the frame's) mixed with the upper one by the upper
    /// side's weight, into the frame's other target; the upper pair goes back to the pool.
    pub(crate) fn close(&mut self, f: &mut Frame<'_>, c: Close) {
        let Some((upper, cur)) = f.upper.take() else {
            debug_assert!(false, "a transition closes after it opens");
            return;
        };
        let device = f.gpu.device();
        let p = self.pipelines.get(device, Stage::Mix);
        let dissolve = match c.kind {
            TransitionKind::Crossfade => 0.0,
            TransitionKind::Dissolve => 1.0,
        };
        let ub = uniform(f.gpu, &[c.weight, dissolve, 0.0, 0.0]);
        let (lv, uv) = (view(&f.acc[f.cur]), view(&upper[cur]));
        let g = bind(
            device,
            &p,
            vec![
                ub.as_entire_binding(),
                wgpu::BindingResource::TextureView(&lv),
                wgpu::BindingResource::TextureView(&uv),
            ],
        );
        let next = 1 - f.cur;
        pass(
            &mut f.enc,
            &f.acc[next],
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &p,
            &g,
            None,
        );
        f.cur = next;
        // The mix was the pair's last read: the next transition of the frame reuses it.
        for t in &upper {
            self.pool.release(t);
        }
    }
}
