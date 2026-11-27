//! The browser's device (6F Decision 3, wasm32 only): WebGPU has no enumeration, so the adapter
//! is whatever `navigator.gpu.requestAdapter()` gives with default options (the browser picks
//! the GPU; Chromium ignores `powerPreference`, arch §27.2). The adapter pin of spec §5.2 does not
//! apply here: the adapter's `info` is reported, never chosen. The device is asked for what a
//! native one is (`device::device_descriptor`) and gets the same lost and uncaptured-error
//! hooks (`Gpu::assemble`). Nothing is blocked on: a blocked worker never sees WebGPU's promises.
//!
//! [`Canvas`] is the render worker's transferred `OffscreenCanvas` as a surface (6F Decision 5):
//! configured with the format the device was opened for and `alphaMode: opaque`, reconfigured
//! when its owner resizes it (from the intended pixel size, arch §27.10).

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

/// A canvas the compositor draws onto ([`crate::Compositor::render_to_canvas`]).
pub struct Canvas {
    canvas: web_sys::OffscreenCanvas,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    /// The size last configured.
    size: (u32, u32),
}

impl Canvas {
    /// `canvas` as a surface of `gpu`'s canvas format (`Gpu::open_web`'s), `alphaMode: opaque`.
    /// `INVALID_ARGUMENT {field: canvas}` when WebGPU cannot make one of it.
    pub fn new(gpu: &Gpu, canvas: web_sys::OffscreenCanvas) -> Result<Canvas, CoreError> {
        let format = gpu
            .canvas_format()
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        desc.flags = wgpu::InstanceFlags::empty();
        let surface = wgpu::Instance::new(desc)
            .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas.clone()))
            .map_err(|e| {
                CoreError::new(
                    "INVALID_ARGUMENT",
                    format!("the canvas gives no WebGPU context: {e}"),
                )
                .with_details(serde_json::json!({ "field": "canvas" }))
            })?;
        let mut c = Canvas {
            canvas,
            surface,
            format,
            size: (0, 0),
        };
        c.configure(gpu);
        Ok(c)
    }

    /// Configures the surface again when the canvas's size changed (at least 1 px a side).
    fn configure(&mut self, gpu: &Gpu) {
        let size = (self.canvas.width().max(1), self.canvas.height().max(1));
        if size == self.size {
            return;
        }
        self.surface.configure(
            gpu.device(),
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                width: size.0,
                height: size.1,
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                // The canvas's default (`srgb`): the output is display-encoded Rec.709.
                color_space: wgpu::SurfaceColorSpace::Auto,
                view_formats: Vec::new(),
            },
        );
        self.size = size;
    }

    /// The canvas's texture for the next frame, at its current size; the caller draws onto it
    /// and presents it. `GPU_DEVICE_LOST` after a lost device, `INTERNAL` when the browser gives
    /// none.
    pub fn current(&mut self, gpu: &Gpu) -> Result<wgpu::SurfaceTexture, CoreError> {
        gpu.check_lost()?;
        self.configure(gpu);
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Ok(t),
            other => {
                let why = match other {
                    wgpu::CurrentSurfaceTexture::Timeout => "timeout",
                    wgpu::CurrentSurfaceTexture::Occluded => "occluded",
                    wgpu::CurrentSurfaceTexture::Outdated => "outdated",
                    wgpu::CurrentSurfaceTexture::Lost => "lost",
                    _ => "other",
                };
                // Configured again on the next frame.
                self.size = (0, 0);
                Err(
                    CoreError::new("INTERNAL", format!("the canvas gave no texture ({why})"))
                        .with_details(serde_json::json!({ "where": "canvas" })),
                )
            }
        }
    }
}
