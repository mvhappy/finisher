//! The software adapter: lavapipe (Vulkan) on Linux, WARP (D3D12) on Windows. The device is built
//! directly on the adapter wgpu's `force_fallback_adapter` returns ([`Gpu::open_fallback_oracle`],
//! which checks it is a CPU adapter of that backend), never on one Finisher's own selector chose,
//! so what the oracle renders on is exactly what was verified. macOS has no software adapter: the
//! oracle's own renders run on Linux and Windows (plan 8H Decision 10).

use fin_compositor::PictureProvider;
use fin_compositor::{Compositor, Gpu, RenderOutput};
use fin_core::eval::FramePlan;
use fin_media::Size;

/// A compositor on the software adapter: the oracle's renderer.
///
/// Field order is drop order: the compositor (the device's resources) drops before the `Gpu`, so
/// the backend destroys the device last, under the `GPUS` lock (#287, `device.rs`).
pub struct Software {
    pub compositor: Compositor,
    pub gpu: Gpu,
}

/// Opens the software adapter, or says what is missing.
pub fn open() -> Result<Software, String> {
    let gpu = Gpu::open_fallback_oracle().map_err(|e| {
        format!(
            "{e}; install Mesa's lavapipe (mesa-vulkan-drivers) on Linux, WARP is part of Windows"
        )
    })?;
    let compositor = Compositor::new(&gpu);
    Ok(Software { compositor, gpu })
}

impl Software {
    /// The plan rendered at `out` on the software adapter, as RGBA8.
    pub fn render(
        &mut self,
        plan: &FramePlan,
        pictures: &mut dyn PictureProvider,
        out: Size,
    ) -> RenderOutput {
        self.compositor
            .render(&self.gpu, plan, pictures, out)
            .expect("the software adapter renders the plan")
    }
}
