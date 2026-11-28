//! One encode path, two drivers (6F Decision 3). A frame is [`Compositor::record`]ed (the pool's
//! frame begun, the out-of-memory, internal and validation error scopes pushed, the GPU work
//! recorded and submitted), its [`Scopes`] popped, and [`Compositor::finish`]ed with what they
//! caught. Natively the pops and the readback are blocked on with `pollster`
//! ([`Compositor::scoped`], `render`/`render_with`); in the browser they are awaited
//! ([`Compositor::render_readback`], wasm32 only), since WebGPU answers through promises and a
//! blocked worker never sees them. Both share `record`, `Scopes::pop`, `finish` and the encode;
//! the browser's render is [`Compositor::render_async`], which the `testing` hooks also drive to
//! completion natively to check it against the native render byte for byte.

use fin_core::CoreError;
use fin_core::eval::FramePlan;
use fin_media::Size;

use crate::accum::Start;
use crate::clock::Clock;
use crate::device::{Gpu, map_error};
use crate::gpu::Compositor;
use crate::memory;
use crate::output::RenderOutput;
use crate::picture::PictureProvider;
use crate::readback;
use crate::source::walk;

/// A frame's error scopes, innermost last (validation, then internal, then out of memory).
pub(crate) struct Scopes {
    oom: wgpu::ErrorScopeGuard,
    internal: wgpu::ErrorScopeGuard,
    validation: wgpu::ErrorScopeGuard,
}

/// What a frame's scopes caught.
#[derive(Default)]
pub(crate) struct Popped {
    pub(crate) oom: Option<wgpu::Error>,
    pub(crate) internal: Option<wgpu::Error>,
    pub(crate) validation: Option<wgpu::Error>,
}

impl Scopes {
    /// Pops the scopes, innermost first (each pop is issued when the one before it answered,
    /// as the native driver always did).
    pub(crate) async fn pop(self) -> Popped {
        let validation = self.validation.pop().await;
        let internal = self.internal.pop().await;
        let oom = self.oom.pop().await;
        Popped {
            oom,
            internal,
            validation,
        }
    }
}

impl Compositor {
    /// Begins a frame of the pool for an output of `out` (its caps, [`crate::memory`]), pushes
    /// the out-of-memory, internal and validation scopes and runs `f` (which records and
    /// submits the GPU work) inside them. The scopes are popped by the driver and handed to
    /// [`Compositor::finish`].
    pub(crate) fn record<T>(
        &mut self,
        gpu: &Gpu,
        out: Size,
        f: impl FnOnce(&mut Self) -> Result<T, CoreError>,
    ) -> (Result<T, CoreError>, Scopes) {
        self.pool.begin_frame(memory::frame_cap(out));
        let oom = gpu
            .device()
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        // A pipeline the backend failed to compile (an FXC error) is an internal error, and
        // the cause of the validation errors that follow it; it is reported first.
        let internal = gpu.device().push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = gpu.device().push_error_scope(wgpu::ErrorFilter::Validation);
        let encoded = f(self);
        (
            encoded,
            Scopes {
                oom,
                internal,
                validation,
            },
        )
    }

    /// Ends the frame [`Compositor::record`] began: the first error its scopes caught, or a lost
    /// device, wins over `encoded` (a lost device, out of memory, internal, validation, then an
    /// error no scope caught). Anything but `INTERNAL` clears the pool and the readback buffer.
    pub(crate) fn finish<T>(
        &mut self,
        gpu: &Gpu,
        out: Size,
        popped: Popped,
        encoded: Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        self.pool.end_frame(memory::retained_cap(out));
        self.inputs.end_frame();
        let failed = gpu
            .check_lost()
            .and_then(|()| popped.oom.map_or(Ok(()), |e| Err(map_error(&e))))
            .and_then(|()| popped.internal.map_or(Ok(()), |e| Err(map_error(&e))))
            .and_then(|()| popped.validation.map_or(Ok(()), |e| Err(map_error(&e))))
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

    /// The native driver of one frame: [`Compositor::record`], the scopes blocked on, then
    /// [`Compositor::finish`].
    pub(crate) fn scoped<T>(
        &mut self,
        gpu: &Gpu,
        out: Size,
        f: impl FnOnce(&mut Self) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let (encoded, scopes) = self.record(gpu, out, f);
        let popped = pollster::block_on(scopes.pop());
        self.finish(gpu, out, popped, encoded)
    }

    /// The render the browser's driver runs: `plan` at `out` from `start`, its scopes and readback
    /// awaited: the browser's driver (natively, `warm_web` and the `testing` hooks drive it).
    pub(crate) async fn render_async(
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
        let (encoded, scopes) = self.record(gpu, out, |c| c.encode(gpu, plan, src, out, start));
        let popped = scopes.pop().await;
        let (skipped, buffer) = self.finish(gpu, out, popped, encoded)?;
        // The render is waited for first, so the readback time is the map and copy out alone,
        // as `scale_nv12`'s is (#113). In the browser the wait returns at once (the device runs
        // on its own), so there the time includes the GPU's work.
        readback::wait(gpu)?;
        let started = Clock::now_micros();
        let rgba8 = readback::read_async(gpu, &buffer, out.width, out.height, 4).await?;
        self.last_readback_micros = Clock::since(started);
        Ok(RenderOutput {
            size: out,
            rgba8,
            skipped,
        })
    }

    /// Renders `plan` at `out` onto the opaque black frame and reads it back, awaiting the GPU
    /// (the browser's driver; natively, [`Compositor::render`]).
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    pub async fn render_readback(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        out: Size,
    ) -> Result<RenderOutput, CoreError> {
        self.render_async(gpu, plan, src, out, Start::OpaqueBlack)
            .await
    }

    /// [`Compositor::render_readback`] from `start` (a group's transparent start too): the
    /// browser parity runs' driver for the picture cases (6F Task 21).
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    pub async fn render_readback_with(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        out: Size,
        start: Start,
    ) -> Result<RenderOutput, CoreError> {
        self.render_async(gpu, plan, src, out, start).await
    }
}

/// Test hooks for the two drivers (feature `testing`; never in a shipped build): a render
/// through either, and a frame whose scopes report injected errors (out-of-memory and internal
/// errors cannot be provoked on demand on a real adapter).
#[cfg(feature = "testing")]
pub mod testing {
    use fin_core::CoreError;
    use fin_core::eval::FramePlan;
    use fin_media::Size;

    use super::Popped;
    use crate::accum::Start;
    use crate::device::Gpu;
    use crate::gpu::Compositor;
    use crate::output::RenderOutput;
    use crate::picture::PictureProvider;

    /// Which driver runs a frame.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Driver {
        /// [`Compositor::render_with`]'s: each step blocked on.
        Native,
        /// The browser's: one future (`render_async`), driven to completion here.
        Async,
    }

    /// An error a frame's scope reports as though it had caught it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Injected {
        OutOfMemory,
        Internal,
        Validation,
    }

    fn error(kind: Injected) -> wgpu::Error {
        let source = Box::new(std::io::Error::other("injected"));
        match kind {
            Injected::OutOfMemory => wgpu::Error::OutOfMemory { source },
            Injected::Internal => wgpu::Error::Internal {
                source,
                description: "injected internal error".into(),
            },
            Injected::Validation => wgpu::Error::Validation {
                source,
                description: "injected validation error".into(),
            },
        }
    }

    impl Popped {
        /// Adds `inject` where its scope caught nothing itself.
        fn inject(&mut self, inject: &[Injected]) {
            for &kind in inject {
                let slot = match kind {
                    Injected::OutOfMemory => &mut self.oom,
                    Injected::Internal => &mut self.internal,
                    Injected::Validation => &mut self.validation,
                };
                if slot.is_none() {
                    *slot = Some(error(kind));
                }
            }
        }
    }

    impl Compositor {
        /// [`Compositor::render_with`] through `driver`.
        pub fn render_driven(
            &mut self,
            gpu: &Gpu,
            plan: &FramePlan,
            src: &mut dyn PictureProvider,
            out: Size,
            start: Start,
            driver: Driver,
        ) -> Result<RenderOutput, CoreError> {
            match driver {
                Driver::Native => self.render_with(gpu, plan, src, out, start),
                Driver::Async => pollster::block_on(self.render_async(gpu, plan, src, out, start)),
            }
        }

        /// One frame of `out` through the native driver (`record`, the scopes popped, `finish`),
        /// holding one pooled texture: `frame` runs on the device inside the scopes (a real error
        /// it raises is caught), and `inject` is added to what they caught. The pooled texture
        /// shows what `finish` does to the pool (kept, or cleared after anything but
        /// `INTERNAL`). The async driver is checked end to end by `render_driven`.
        pub fn frame_for_test(
            &mut self,
            gpu: &Gpu,
            out: Size,
            inject: &[Injected],
            frame: impl FnOnce(&wgpu::Device) -> Result<(), CoreError>,
        ) -> Result<(), CoreError> {
            let (encoded, scopes) = self.record(gpu, out, |c| {
                let key = crate::pool::Key {
                    width: 4,
                    height: 4,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    mips: 1,
                    depth: 1,
                };
                c.pool.acquire(gpu.device(), key)?;
                frame(gpu.device())
            });
            let mut popped = pollster::block_on(scopes.pop());
            popped.inject(inject);
            self.finish(gpu, out, popped, encoded)
        }
    }
}
