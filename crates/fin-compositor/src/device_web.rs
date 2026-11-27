//! The browser's device (6F Decision 3, wasm32 only): WebGPU has no enumeration, so the adapter
//! is whatever `navigator.gpu.requestAdapter()` gives with default options (the browser picks
//! the GPU; Chromium ignores `powerPreference`, arch §27.2). The adapter pin of spec §5.2 does not
//! apply here: the adapter's `info` is reported, never chosen. The device is asked for what a
//! native one is (`device::device_descriptor`) and gets the same lost and uncaptured-error
//! hooks (`Gpu::assemble`). Nothing is blocked on: a blocked worker never sees WebGPU's promises.

use fin_core::CoreError;
use fin_core::events::payloads::{AdapterPick, AdapterPinSource};
use serde_json::json;

use crate::device::{Gpu, device_descriptor, summary_of};

/// `GPU_UNAVAILABLE {choice: webgpu, reason}`: no WebGPU adapter, or it gave no device.
fn unavailable(reason: &str, e: &dyn std::fmt::Display) -> CoreError {
    CoreError::new("GPU_UNAVAILABLE", format!("WebGPU gave no {reason}: {e}"))
        .with_details(json!({ "choice": "webgpu", "reason": reason }))
        .with_fix("use a browser with WebGPU enabled, or the server-rendered preview")
}

impl Gpu {
    /// Opens the browser's WebGPU adapter and a device on it, for output onto a canvas of
    /// `canvas_format` (`navigator.gpu.getPreferredCanvasFormat()`). The summary is what the
    /// browser reports (`vendor` and `device` are often 0 there, recorded as they are), one
    /// adapter seen, picked as the only one, unpinned. `GPU_UNAVAILABLE` (`reason: adapter` or
    /// `device`) when WebGPU gives none.
    pub async fn open_web(canvas_format: wgpu::TextureFormat) -> Result<Gpu, CoreError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        desc.flags = wgpu::InstanceFlags::empty();
        let instance = wgpu::Instance::new(desc);
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|e| unavailable("adapter", &e))?;
        let (device, queue) = adapter
            .request_device(&device_descriptor(&adapter))
            .await
            .map_err(|e| unavailable("device", &e))?;
        let summary = summary_of(
            &adapter.get_info(),
            1,
            AdapterPick::OnlyOne,
            AdapterPinSource::None,
        );
        Ok(Gpu::assemble(
            device,
            queue,
            summary,
            None,
            Some(canvas_format),
        ))
    }
}
