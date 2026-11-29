//! The canvas output (6F Decision 5): a frame drawn onto a canvas's surface texture instead of
//! being read back. The canvas is configured with the browser's preferred format
//! (`navigator.gpu.getPreferredCanvasFormat()`: `bgra8unorm` on most platforms, `rgba8unorm`
//! elsewhere) and `alphaMode: opaque`; the output pass is the readback's (`fs_output`: the
//! premultiplied accumulation over opaque black, clamped), one pipeline per format, so a
//! `bgra8unorm` canvas holds the values an `rgba8unorm` output does, stored blue first
//! (`bgra_surface_equals_rgba_output_swizzled`). The surface is sized from the intended pixel
//! size by its owner (arch §27.10); the frame is drawn at the texture's size.

use fin_core::CoreError;
use fin_core::eval::FramePlan;
use fin_media::Size;
use serde_json::json;

use crate::accum::Start;
use crate::clock::Clock;
use crate::device::Gpu;
use crate::gpu::{Compositor, Stage};
use crate::output::Skipped;
use crate::picture::PictureProvider;

/// The `bgra8unorm` output target (`Stage::OutputBgra`).
pub(crate) const BGRA: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// What a frame drawn onto a canvas reports.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderReport {
    /// The surface's size, the frame's output size.
    pub size: Size,
    /// What was left out of the frame.
    pub skipped: Vec<Skipped>,
    /// Microseconds from the frame's start until its error scopes answered (recording, the
    /// submit and, in the browser, the device's validation of the work).
    pub micros: u64,
}

/// The output pass for a surface of `format`, or `INVALID_ARGUMENT {field: target, value}`.
fn output_stage(format: wgpu::TextureFormat) -> Result<Stage, CoreError> {
    match format {
        wgpu::TextureFormat::Rgba8Unorm => Ok(Stage::Output),
        BGRA => Ok(Stage::OutputBgra),
        other => Err(CoreError::new(
            "INVALID_ARGUMENT",
            format!("a canvas surface is bgra8unorm or rgba8unorm, not {other:?}"),
        )
        .with_details(json!({ "field": "target", "value": format!("{other:?}") }))),
    }
}

/// The output pass and size of a surface texture: a 2D render attachment of a canvas format,
/// not empty.
fn surface_of(target: &wgpu::Texture) -> Result<(Stage, Size), CoreError> {
    let stage = output_stage(target.format())?;
    let size = Size::new(target.width(), target.height());
    let refuse = |why: &str| {
        CoreError::new(
            "INVALID_ARGUMENT",
            format!("the canvas surface is unusable: {why}"),
        )
        .with_details(json!({ "field": "target" }))
    };
    if size.width == 0 || size.height == 0 {
        return Err(refuse("it is empty"));
    }
    if !target
        .usage()
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(refuse("it is not a render attachment"));
    }
    Ok((stage, size))
}

impl Compositor {
    /// Records and submits one frame onto `target` (opaque black first, the output pass of
    /// `stage`). The surface is no pooled texture, so the walk's bound is not checked against it.
    fn encode_onto(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        target: &wgpu::Texture,
        stage: Stage,
    ) -> Result<Vec<Skipped>, CoreError> {
        let out = Size::new(target.width(), target.height());
        let (skipped, _, mut f) = self.compose(gpu, plan, src, out, Start::OpaqueBlack)?;
        self.output(&mut f, target, stage);
        // A timed frame (`timing.rs`): bracketed by two timestamped passes; the frames done
        // before it are resolved first.
        let timed = self.timer.as_ref().and_then(|t| {
            t.resolve(gpu.device(), gpu.queue());
            Some((t, t.arm()?))
        });
        match timed {
            Some((t, a)) => {
                let [begin, end] = t.brackets(gpu.device(), &a, target);
                gpu.queue().submit([begin, f.enc.finish(), end]);
                t.submitted(gpu.queue(), a);
            }
            None => {
                gpu.queue().submit([f.enc.finish()]);
            }
        }
        Ok(skipped)
    }

    /// Draws `plan` onto `target` (a canvas's surface texture, or a texture standing in for one),
    /// its scopes awaited: the browser's driver (`drive.rs`), as `render_async` is the readback's.
    pub(crate) async fn render_onto(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        target: &wgpu::Texture,
    ) -> Result<RenderReport, CoreError> {
        gpu.check_lost()?;
        let _ = gpu.take_uncaptured();
        let (stage, out) = surface_of(target)?;
        let started = Clock::now_micros();
        let (encoded, scopes) =
            self.record(gpu, out, |c| c.encode_onto(gpu, plan, src, target, stage));
        let popped = scopes.pop().await;
        let skipped = self.finish(gpu, out, popped, encoded)?;
        Ok(RenderReport {
            size: out,
            skipped,
            micros: Clock::since(started),
        })
    }

    /// Draws `plan` onto the canvas's current surface texture (the caller presents it), at its
    /// size, awaiting the GPU's answer: 6F Decision 5's output.
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    pub async fn render_to_canvas(
        &mut self,
        gpu: &Gpu,
        plan: &FramePlan,
        src: &mut dyn PictureProvider,
        target: &wgpu::SurfaceTexture,
    ) -> Result<RenderReport, CoreError> {
        self.render_onto(gpu, plan, src, &target.texture).await
    }
}

/// Test hooks (feature `testing`): a frame drawn onto a texture of a canvas format by either
/// driver and read back as stored.
#[cfg(feature = "testing")]
mod testing {
    use fin_core::CoreError;
    use fin_core::eval::FramePlan;
    use fin_media::Size;

    use super::{RenderReport, surface_of};
    use crate::clock::Clock;
    use crate::device::Gpu;
    use crate::drive::testing::Driver;
    use crate::gpu::Compositor;
    use crate::picture::PictureProvider;
    use crate::readback;

    impl Compositor {
        /// `plan` drawn at `out` onto a new texture of `format` standing in for a canvas, through
        /// `driver`, and the texture's bytes as stored (`bgra8unorm`: blue first).
        pub fn render_onto_for_test(
            &mut self,
            gpu: &Gpu,
            plan: &FramePlan,
            src: &mut dyn PictureProvider,
            out: Size,
            format: wgpu::TextureFormat,
            driver: Driver,
        ) -> Result<(Vec<u8>, RenderReport), CoreError> {
            let device = gpu.device();
            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("test canvas"),
                size: wgpu::Extent3d {
                    width: out.width,
                    height: out.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let report = match driver {
                Driver::Async => pollster::block_on(self.render_onto(gpu, plan, src, &target))?,
                Driver::Native => {
                    gpu.check_lost()?;
                    let (stage, out) = surface_of(&target)?;
                    let started = Clock::now_micros();
                    let skipped =
                        self.scoped(gpu, out, |c| c.encode_onto(gpu, plan, src, &target, stage))?;
                    RenderReport {
                        size: out,
                        skipped,
                        micros: Clock::since(started),
                    }
                }
            };
            let buffer = self.readback.buffer(device, out.width, out.height);
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            readback::copy(&mut enc, &target, &buffer, out.width, out.height);
            gpu.queue().submit([enc.finish()]);
            readback::wait(gpu)?;
            let bytes = readback::read(gpu, &buffer, out.width, out.height)?;
            Ok((bytes, report))
        }
    }
}
