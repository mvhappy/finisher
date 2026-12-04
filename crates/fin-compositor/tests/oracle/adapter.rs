//! The software adapter: lavapipe (Vulkan) on Linux, WARP (D3D12) on Windows, asked for through
//! wgpu's `force_fallback_adapter` and then checked to be a CPU adapter (a hardware GPU that
//! answers a fallback request would make the oracle the thing it is compared against). macOS has
//! no software adapter: the oracle's own renders run on Linux and Windows (plan 8H Decision 10).

use fin_compositor::PictureProvider;
use fin_compositor::{AdapterChoice, Compositor, Gpu, RenderOutput};
use fin_core::eval::FramePlan;
use fin_media::Size;

/// The adapter wgpu's `force_fallback_adapter` hands out, on the primary backends (Vulkan,
/// D3D12, Metal): `Err` when there is none or it is not a CPU adapter.
pub fn fallback_adapter() -> Result<wgpu::AdapterInfo, String> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::PRIMARY;
    desc.flags = wgpu::InstanceFlags::empty();
    // As the product opens D3D12: FXC, part of Windows, not a shipped DXC.
    desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    let adapter = pollster::block_on(wgpu::Instance::new(desc).request_adapter(
        &wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..wgpu::RequestAdapterOptions::default()
        },
    ))
    .map_err(|e| format!("no fallback adapter: {e}"))?;
    let info = adapter.get_info();
    if info.device_type == wgpu::DeviceType::Cpu {
        Ok(info)
    } else {
        Err(format!(
            "the fallback request gave {:?} ({}), not a CPU adapter",
            info.device_type, info.name
        ))
    }
}

/// A compositor on the software adapter: the oracle's renderer.
pub struct Software {
    pub gpu: Gpu,
    pub compositor: Compositor,
    /// The fallback adapter as wgpu described it.
    pub info: wgpu::AdapterInfo,
}

/// Opens the software adapter, or says what is missing. The compositor's own software choice
/// ([`AdapterChoice::Software`]) must land on the adapter the fallback request found, so what is
/// rendered on is what was verified.
pub fn open() -> Result<Software, String> {
    let info = fallback_adapter().map_err(|e| {
        format!(
            "{e}; install Mesa's lavapipe (mesa-vulkan-drivers) on Linux, WARP is part of Windows"
        )
    })?;
    let gpu = Gpu::new(AdapterChoice::Software).map_err(|e| format!("opening it: {e}"))?;
    if !gpu.is_software() || gpu.info().name != info.name {
        return Err(format!(
            "the compositor opened {:?}, not the fallback adapter {:?}",
            gpu.info().name,
            info.name
        ));
    }
    let compositor = Compositor::new(&gpu);
    Ok(Software {
        gpu,
        compositor,
        info,
    })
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
