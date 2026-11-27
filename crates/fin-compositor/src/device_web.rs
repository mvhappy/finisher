//! The browser's device (6F Decision 3, wasm32 only): WebGPU has no enumeration, so the adapter
//! is whatever `navigator.gpu.requestAdapter()` gives with default options (the browser picks
//! the GPU; Chromium ignores `powerPreference`, arch §27.2). The adapter pin of spec §5.2 does not
//! apply here: the adapter's `info` is reported, never chosen. The device is asked for what a
//! native one is (`device::device_descriptor`) and gets the same lost and uncaptured-error
//! hooks (`Gpu::assemble`). Nothing is blocked on: a blocked worker never sees WebGPU's promises.

use fin_core::CoreError;
use fin_core::events::payloads::{AdapterPick, AdapterPinSource};

use crate::device::{Gpu, device_descriptor, summary_of, web_unavailable};

impl Gpu {
    /// Opens the browser's WebGPU adapter and a device on it, for output onto a canvas of
    /// `canvas_format` (`navigator.gpu.getPreferredCanvasFormat()`). The summary is what the
    /// browser reports (`vendor` and `device` are often 0 there, recorded as they are), one
    /// adapter seen, picked as the only one, unpinned. `GPU_UNAVAILABLE` (`reason: noAdapter` or
    /// `noDevice`, `choice: webgpu`) when WebGPU gives none.
    pub async fn open_web(canvas_format: wgpu::TextureFormat) -> Result<Gpu, CoreError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        desc.flags = wgpu::InstanceFlags::empty();
        let instance = wgpu::Instance::new(desc);
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|e| web_unavailable(false, &e))?;
        let (device, queue) = adapter
            .request_device(&device_descriptor(&adapter))
            .await
            .map_err(|e| web_unavailable(true, &e))?;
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
