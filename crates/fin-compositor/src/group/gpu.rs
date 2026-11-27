//! Nested groups on the GPU ([`crate::group`]): opening one swaps a transparent ping-pong pair
//! of the group's size (from the texture pool, with copy usage for its own transitions) into
//! the frame and keeps the parent's state on an explicit stack; closing it restores the parent
//! and draws the group's current target as a premultiplied picture through the layer pass,
//! then returns the pair to the pool, so sibling groups reuse it.

use fin_core::CoreError;
use fin_core::eval::Layer;

use crate::gpu::{Compositor, Source, too_large};
use crate::gpu_pass::{Frame, Parent, clear};
use crate::group::Group;
use crate::pool::Key;
use crate::stages::StageChain;
use crate::transition::Onto;

impl Compositor {
    /// Opens `g`: its pair is current, cleared transparent; the parent's state is kept.
    pub(crate) fn push(&mut self, f: &mut Frame<'_>, g: &Group) -> Result<(), CoreError> {
        let device = f.gpu.device();
        let max = device.limits().max_texture_dimension_2d;
        if g.size.width > max || g.size.height > max {
            return Err(too_large("group", g.size, max));
        }
        let key = Key {
            width: g.size.width,
            height: g.size.height,
            ..f.acc_key
        };
        let acc = [
            self.pool.acquire(device, key)?,
            self.pool.acquire(device, key)?,
        ];
        clear(&mut f.enc, &acc[0], wgpu::Color::TRANSPARENT);
        let parent = Parent {
            acc: std::mem::replace(&mut f.acc, acc),
            cur: std::mem::replace(&mut f.cur, 0),
            upper: f.upper.take(),
            acc_key: std::mem::replace(&mut f.acc_key, key),
            resolution: std::mem::replace(&mut f.resolution, g.frame),
            out: std::mem::replace(&mut f.out, g.size),
        };
        f.parents.push(parent);
        Ok(())
    }

    /// Closes the current track matte composite (arch D47, opened as a group of the current
    /// size, [`Group::matte`]): the parent is current again and the composite's current target
    /// is kept for the frame under `key`, its other one back to the pool.
    pub(crate) fn matte_close(&mut self, f: &mut Frame<'_>, key: &crate::MatteKey) {
        let Some(p) = f.parents.pop() else {
            debug_assert!(false, "a composite closes after it opens");
            return;
        };
        let acc = std::mem::replace(&mut f.acc, p.acc);
        let cur = std::mem::replace(&mut f.cur, p.cur);
        f.upper = p.upper;
        f.acc_key = p.acc_key;
        f.resolution = p.resolution;
        f.out = p.out;
        let [a, b] = acc;
        let (kept, spare) = if cur == 0 { (a, b) } else { (b, a) };
        self.pool.release(&spare);
        f.mattes.push((key.clone(), kept));
    }

    /// Closes the current group: the parent is current again and the group is drawn as layer
    /// `l` with `chain` onto the accumulations `onto` names (`None`: not drawn, its draw
    /// refused); its pair goes back to the pool.
    pub(crate) fn pop(
        &mut self,
        f: &mut Frame<'_>,
        l: &Layer,
        g: &Group,
        chain: &StageChain,
        onto: Option<Onto>,
    ) -> Result<(), CoreError> {
        let Some(p) = f.parents.pop() else {
            debug_assert!(false, "a group closes after it opens");
            return Ok(());
        };
        debug_assert!(f.upper.is_none(), "a group's transitions close inside it");
        let acc = std::mem::replace(&mut f.acc, p.acc);
        let cur = std::mem::replace(&mut f.cur, p.cur);
        f.upper = p.upper;
        f.acc_key = p.acc_key;
        f.resolution = p.resolution;
        f.out = p.out;
        let picture = &acc[cur];
        let drawn = match onto {
            Some(onto) => self.onto(f, onto, |c, f| {
                c.draw(f, l, Source::Group(picture, g.display), chain)
            }),
            None => Ok(()),
        };
        // The layer passes above were the pair's last reads.
        for t in &acc {
            self.pool.release(t);
        }
        drawn
    }
}
