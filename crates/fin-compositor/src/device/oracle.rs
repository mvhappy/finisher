//! The software-adapter oracle's device (`tests/oracle`, test-only, `--features oracle`).

use std::sync::PoisonError;

use fin_core::CoreError;
use fin_core::events::payloads::{AdapterPick, AdapterPinSource};
use serde_json::json;

use super::{GPUS, Gpu, request_device, summary_of};

impl Gpu {
    /// The software-adapter oracle's device (`tests/oracle`, test-only): built on the very adapter
    /// wgpu's `force_fallback_adapter` returns for the platform's software backend (lavapipe on
    /// Vulkan on Linux, WARP on D3D12 on Windows, the primary backends elsewhere), never on one
    /// Finisher's own selector picked. `GPU_UNAVAILABLE` when there is none, or it is not a CPU
    /// adapter of that backend. Holds [`GPUS`] as [`Gpu::open`] does.
    #[cfg(feature = "oracle")]
    pub fn open_fallback_oracle() -> Result<Gpu, CoreError> {
        let _one = GPUS.lock().unwrap_or_else(PoisonError::into_inner);
        let (backends, expected) = if cfg!(target_os = "linux") {
            (wgpu::Backends::VULKAN, Some(wgpu::Backend::Vulkan))
        } else if cfg!(target_os = "windows") {
            (wgpu::Backends::DX12, Some(wgpu::Backend::Dx12))
        } else {
            (wgpu::Backends::PRIMARY, None)
        };
        let unavailable = |reason: &str, why: String| {
            CoreError::new("GPU_UNAVAILABLE", format!("the fallback adapter: {why}"))
                .with_details(json!({ "choice": "fallbackOracle", "reason": reason }))
        };
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = backends;
        desc.flags = wgpu::InstanceFlags::empty();
        desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
        let adapter = pollster::block_on(wgpu::Instance::new(desc).request_adapter(
            &wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..wgpu::RequestAdapterOptions::default()
            },
        ))
        .map_err(|e| unavailable("noAdapter", e.to_string()))?;
        let info = adapter.get_info();
        if info.device_type != wgpu::DeviceType::Cpu || expected.is_some_and(|b| info.backend != b)
        {
            return Err(unavailable(
                "notSoftware",
                format!("{:?} {:?} ({})", info.backend, info.device_type, info.name),
            ));
        }
        let (device, queue) =
            request_device(&adapter).map_err(|e| unavailable("noDevice", e.to_string()))?;
        let summary = summary_of(&info, 1, AdapterPick::Software, AdapterPinSource::None);
        Ok(Gpu::assemble(
            device,
            queue,
            summary,
            crate::luid::of(&adapter),
            None,
        ))
    }
}
