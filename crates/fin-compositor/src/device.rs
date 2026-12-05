//! The GPU device (spec §5.2): the adapter `FIN_GPU` and `FIN_GPU_ADAPTER` pick ([`open`]:
//! one backend set at a time, a total order within, the pin by identity), the device and queue, and how wgpu failures become error codes: no adapter →
//! `GPU_UNAVAILABLE`, a lost device → `GPU_DEVICE_LOST`, an allocation failure →
//! `GPU_OUT_OF_MEMORY`, anything else (a validation or internal error, which is a bug) →
//! `INTERNAL`.

use std::sync::{Arc, Mutex, PoisonError};

use fin_core::CoreError;
use fin_core::events::payloads::{AdapterPick, AdapterPinSource};
use fin_media::jobs::AdapterId;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::open;
use crate::pick::AdapterFacts;
use crate::pin::{GpuRequest, backend_name};

/// Which adapter to use: `FIN_GPU=auto|software|<backend>` (`metal`, `dx12`, `vulkan`,
/// `webgpu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterChoice {
    /// The first backend set's best GPU ([`crate::pick()`]: discrete first, a stable
    /// tie-break), a software one if no set has a GPU.
    Auto,
    /// A CPU adapter only: lavapipe (Vulkan) on Linux, WARP (D3D12) on Windows. macOS has
    /// none.
    Software,
    /// The best adapter of these backends ([`crate::pick()`]).
    Backend(wgpu::Backends),
}

impl AdapterChoice {
    /// Parses a `FIN_GPU` value; an unknown one is `GPU_UNAVAILABLE`.
    pub fn parse(value: &str) -> Result<AdapterChoice, CoreError> {
        Ok(match value.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => AdapterChoice::Auto,
            "software" => AdapterChoice::Software,
            "metal" => AdapterChoice::Backend(wgpu::Backends::METAL),
            "dx12" | "d3d12" => AdapterChoice::Backend(wgpu::Backends::DX12),
            "vulkan" => AdapterChoice::Backend(wgpu::Backends::VULKAN),
            "webgpu" => AdapterChoice::Backend(wgpu::Backends::BROWSER_WEBGPU),
            _ => {
                return Err(CoreError::new(
                    "GPU_UNAVAILABLE",
                    format!("FIN_GPU={value} names no adapter choice"),
                )
                .with_details(
                    json!({ "env": "FIN_GPU", "value": value, "reason": "unknownChoice" }),
                )
                .with_fix("set FIN_GPU to auto, software, metal, dx12, vulkan or webgpu"));
            }
        })
    }

    /// The backend sets in order of preference ([`open::choose`] enumerates them one at a time;
    /// the first with a GPU wins).
    /// `Auto` on Windows is D3D12 first, Vulkan only without a D3D12 GPU (spec §5.2): of the
    /// primary backends wgpu would otherwise pick Vulkan's high-performance adapter.
    pub fn backends(self) -> Vec<wgpu::Backends> {
        match self {
            AdapterChoice::Backend(b) => vec![b],
            AdapterChoice::Auto if cfg!(windows) => {
                vec![wgpu::Backends::DX12, wgpu::Backends::PRIMARY]
            }
            AdapterChoice::Auto | AdapterChoice::Software => vec![wgpu::Backends::PRIMARY],
        }
    }

    /// The choice in `FIN_GPU` (`Auto` when unset).
    pub fn from_env() -> Result<AdapterChoice, CoreError> {
        AdapterChoice::parse(&std::env::var("FIN_GPU").unwrap_or_default())
    }
}

/// What a render ran on (recorded as numeric ids, spec §21 decision 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterSummary {
    pub backend: String,
    pub device_type: String,
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    /// The driver's major version, read from its version string (`None` when it has no
    /// number): diagnostics record this, never the strings (spec §15).
    pub driver_major: Option<u32>,
    /// A CPU adapter (lavapipe, WARP): slow but correct.
    pub software: bool,
    /// The adapters enumerated: the backend sets read until one had a GPU, or the pinned
    /// backend's at the last attempt ([`open`]).
    pub adapters_seen: u32,
    /// Why this one was chosen ([`crate::pick()`], or the pin).
    pub pick: AdapterPick,
    /// Opened by identity (`pin_source` is `env` or `probe`).
    pub pinned: bool,
    pub pin_source: AdapterPinSource,
    /// The driver's identity: a digest of its name and full version text ([`driver_id`]), so a
    /// driver update shows (the shader cache's key, sp6 §26.7 answer 8) without the text.
    #[serde(default)]
    pub driver_id: String,
    /// A Mesa driver ([`is_mesa`]): it keeps a Fossilize shader cache.
    #[serde(default)]
    pub mesa: bool,
}

/// 16 hex digits of the BLAKE3 digest of a driver's name and version text: equal for one
/// driver build, different after an update, and not the text itself.
pub fn driver_id(driver: &str, driver_info: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(driver.as_bytes());
    h.update(&[0]);
    h.update(driver_info.as_bytes());
    h.finalize().to_hex()[..16].to_string()
}

/// A Mesa driver (lavapipe, RADV, ANV, NVK, …): Mesa puts its own name first in the version text
/// it reports (`"Mesa 25.2.8 (LLVM 20.1.2)"`).
pub fn is_mesa(driver_info: &str) -> bool {
    driver_info.trim_start().starts_with("Mesa ")
}

/// The first number in a driver's version text (`"Mesa 25.2.8 (LLVM 20.1.2)"` → 25,
/// `"580.95.05"` → 580), `None` when there is none or it does not fit a `u32`.
pub fn driver_major(driver_info: &str) -> Option<u32> {
    let digits = driver_info
        .char_indices()
        .find(|(_, c)| c.is_ascii_digit())?
        .0;
    let run = &driver_info[digits..];
    let end = run.find(|c: char| !c.is_ascii_digit()).unwrap_or(run.len());
    run[..end].parse().ok()
}

/// Held while a [`Gpu`] opens (its instances, adapters and device made, the adapters it passes
/// over dropped) and while one drops, so no two do at once in this process. The Vulkan loader
/// (1.4.341 on Linux) finds the device whose functions `vkGetDeviceProcAddr` loads by walking
/// every instance under one lock, while another thread's instance or device is made or freed
/// under another: a device made beside one being torn down read freed memory (SIGSEGV in test
/// binaries opening GPUs on parallel threads, #287).
static GPUS: Mutex<()> = Mutex::new(());

/// A device and queue on one adapter. Uncaptured wgpu errors and device loss are recorded,
/// never a panic; the compositor reports them at the end of the frame they happen in. What is
/// made on it (a [`crate::Compositor`] and its resources) is dropped before it, so the backend
/// destroys the device when the `Gpu` drops ([`GPUS`]).
pub struct Gpu {
    /// `None` only while it drops ([`GPUS`]).
    held: Option<(wgpu::Device, wgpu::Queue)>,
    summary: AdapterSummary,
    /// The adapter's LUID on D3D12 ([`Gpu::luid`]); never in the summary or any report.
    luid: Option<u64>,
    /// The canvas format of a browser device (`device_web.rs`).
    canvas: Option<wgpu::TextureFormat>,
    lost: Arc<Mutex<Option<String>>>,
    uncaptured: Arc<Mutex<Option<CoreError>>>,
}

/// Every adapter of one backend set, from a new instance (so a retry is a fresh enumeration).
fn enumerate(set: wgpu::Backends) -> Vec<(AdapterFacts, wgpu::Adapter)> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = set;
    desc.flags = wgpu::InstanceFlags::empty();
    // FXC (part of Windows) compiles D3D12 shaders; DXC would be a shipped DLL (spec §5.2).
    desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    pollster::block_on(wgpu::Instance::new(desc).enumerate_adapters(set))
        .into_iter()
        .map(|a| (AdapterFacts::from(&a.get_info()), a))
        .collect()
}

/// `GPU_UNAVAILABLE {reason: noDevice, pinned}`: the adapter was enumerated but gave no device.
/// `pinned` (the adapter `FIN_GPU_ADAPTER` names) lets the worker retry it on a fresh process
/// (6D review O1: a transient failure must not fail the look outright when no other adapter
/// may be drawn on).
fn no_device(
    choice: AdapterChoice,
    source: AdapterPinSource,
    e: &dyn std::fmt::Display,
) -> CoreError {
    CoreError::new(
        "GPU_UNAVAILABLE",
        format!("the adapter gave no device: {e}"),
    )
    .with_details(json!({
        "choice": format!("{choice:?}"),
        "reason": "noDevice",
        "pinned": source == AdapterPinSource::Env,
    }))
}

/// `GPU_UNAVAILABLE {choice: webgpu, reason}` from `Gpu::open_web`: the row's `noAdapter` when
/// the browser gives no WebGPU adapter, `noDevice` (never `pinned`: the browser picks) when the
/// adapter gives no device.
#[cfg_attr(
    not(all(target_arch = "wasm32", not(target_os = "wasi"))),
    allow(dead_code)
)]
pub(crate) fn web_unavailable(no_device: bool, e: &dyn std::fmt::Display) -> CoreError {
    let (what, details) = if no_device {
        (
            "device",
            json!({ "choice": "webgpu", "reason": "noDevice", "pinned": false }),
        )
    } else {
        (
            "adapter",
            json!({ "choice": "webgpu", "reason": "noAdapter" }),
        )
    };
    CoreError::new("GPU_UNAVAILABLE", format!("WebGPU gave no {what}: {e}"))
        .with_details(details)
        .with_fix("use a browser with WebGPU enabled, or the server-rendered preview")
}

/// What every device is asked for, natively and in the browser (`device_web.rs`): timestamp
/// queries where the adapter offers them (only composite timing uses them, `timing.rs`, #860),
/// the downlevel limits raised to the adapter's resolution limits.
pub(crate) fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    wgpu::DeviceDescriptor {
        label: Some("fin-compositor"),
        required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
        required_limits: limits,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        trace: wgpu::Trace::Off,
    }
}

/// The adapter's device and queue.
fn request_device(
    adapter: &wgpu::Adapter,
) -> Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError> {
    pollster::block_on(adapter.request_device(&device_descriptor(adapter)))
}

/// What `info` says of an adapter, with how it was chosen.
pub(crate) fn summary_of(
    info: &wgpu::AdapterInfo,
    seen: u32,
    pick: AdapterPick,
    source: AdapterPinSource,
) -> AdapterSummary {
    AdapterSummary {
        backend: backend_name(info.backend),
        device_type: format!("{:?}", info.device_type),
        name: info.name.clone(),
        vendor: info.vendor,
        device: info.device,
        driver_major: driver_major(&info.driver_info),
        software: info.device_type == wgpu::DeviceType::Cpu,
        adapters_seen: seen,
        pick,
        pinned: source != AdapterPinSource::None,
        pin_source: source,
        driver_id: driver_id(&info.driver, &info.driver_info),
        mesa: is_mesa(&info.driver_info),
    }
}

// The software-adapter oracle's constructor (test-only), in its own file for the size limit.
#[cfg(feature = "oracle")]
mod oracle;

impl Gpu {
    /// Opens the adapter `choice` names, without a pin ([`open::choose`]).
    pub fn new(choice: AdapterChoice) -> Result<Gpu, CoreError> {
        let _one = GPUS.lock().unwrap_or_else(PoisonError::into_inner);
        let found = open::choose(choice, &choice.backends(), &mut enumerate)?;
        Gpu::finish(choice, found)
    }

    /// Opens what `request` asks for: the pinned adapter ([`open::choose_pinned`]), else, when
    /// `probe`, the best of up to three enumerations ([`open::probe`], the capability probe's),
    /// else [`Gpu::new`]'s.
    pub fn open(request: GpuRequest, probe: bool) -> Result<Gpu, CoreError> {
        let _one = GPUS.lock().unwrap_or_else(PoisonError::into_inner);
        let choice = request.choice;
        let found = match request.pin {
            Some(pin) => open::choose_pinned(
                choice,
                pin,
                &mut enumerate,
                &mut std::thread::sleep,
                &open::PIN_RETRY,
            )?,
            None if probe && choice != AdapterChoice::Software => open::probe(
                choice,
                &choice.backends(),
                &mut enumerate,
                &mut std::thread::sleep,
                &open::PROBE_WAIT,
            )?,
            None => open::choose(choice, &choice.backends(), &mut enumerate)?,
        };
        Gpu::finish(choice, found)
    }

    /// `FIN_GPU` and `FIN_GPU_ADAPTER`'s adapter ([`Gpu::open`]).
    pub fn from_env(probe: bool) -> Result<Gpu, CoreError> {
        Gpu::open(GpuRequest::from_env()?, probe)
    }

    /// Opens `found`'s device, or under `auto` without a pin its software spare when the GPU
    /// gives none ([`open::open_device`], #424).
    fn finish(choice: AdapterChoice, found: open::Found<wgpu::Adapter>) -> Result<Gpu, CoreError> {
        let (found, (device, queue)) = open::open_device(found, &mut request_device)
            .map_err(|f| no_device(choice, f.source, &f.error))?;
        if let Some(why) = &found.fallback {
            eprintln!(
                "fin-compositor: {why}; drawing on the software adapter (pick softwareFallback)"
            );
        }
        let adapter = found.adapter;
        let summary = summary_of(&adapter.get_info(), found.seen, found.pick, found.source);
        let gpu = Gpu::assemble(device, queue, summary, crate::luid::of(&adapter), None);
        gpu.use_metal_archive_from_env();
        Ok(gpu)
    }

    /// A `Gpu` over `device`, with the device-lost and uncaptured-error hooks every device
    /// gets (native and browser alike).
    pub(crate) fn assemble(
        device: wgpu::Device,
        queue: wgpu::Queue,
        summary: AdapterSummary,
        luid: Option<u64>,
        canvas: Option<wgpu::TextureFormat>,
    ) -> Gpu {
        let lost = Arc::new(Mutex::new(None));
        let sink = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, message| {
            *sink.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(format!("{reason:?}: {message}"));
        });
        let uncaptured = Arc::new(Mutex::new(None));
        let sink = Arc::clone(&uncaptured);
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert(map_error(&e));
        }));
        Gpu {
            held: Some((device, queue)),
            summary,
            luid,
            canvas,
            lost,
            uncaptured,
        }
    }

    /// The canvas format a browser device was opened for (`Gpu::open_web`); `None` natively.
    pub fn canvas_format(&self) -> Option<wgpu::TextureFormat> {
        self.canvas
    }

    pub fn info(&self) -> AdapterSummary {
        self.summary.clone()
    }

    /// Whether this is a CPU adapter (`AdapterSummary::software`), without cloning the summary.
    pub fn is_software(&self) -> bool {
        self.summary.software
    }

    /// The adapter as reports name it: PCI vendor and device ids and the driver's major
    /// version (owner decision 7, no strings). A platform decoder or encoder binds to it
    /// (plan 6B-1 Task 6, arch §27.3).
    pub fn adapter_id(&self) -> AdapterId {
        AdapterId {
            vendor_id: self.summary.vendor,
            device_id: self.summary.device,
            driver_major: self.summary.driver_major,
        }
    }

    /// The adapter's LUID on Windows' D3D12 backend (what Media Foundation's
    /// `MFT_ENUM_ADAPTER_LUID` and a D3D11 device on the same GPU take), `None` on every other
    /// backend. It changes per boot and identifies the machine's adapter set, so it is never
    /// serialised or recorded.
    pub fn luid(&self) -> Option<u64> {
        self.luid
    }

    fn held(&self) -> &(wgpu::Device, wgpu::Queue) {
        self.held
            .as_ref()
            .expect("a Gpu holds its device until it drops")
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.held().0
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.held().1
    }

    /// `GPU_DEVICE_LOST` once the device is gone. Polls first (without blocking), which runs
    /// a pending device-lost callback.
    pub(crate) fn check_lost(&self) -> Result<(), CoreError> {
        let _ = self.device().poll(wgpu::PollType::Poll);
        match &*self.lost.lock().unwrap_or_else(PoisonError::into_inner) {
            None => Ok(()),
            Some(reason) => Err(device_lost(reason)),
        }
    }

    /// The first error no scope caught since the last call (a lost device first).
    pub(crate) fn take_uncaptured(&self) -> Result<(), CoreError> {
        self.check_lost()?;
        match self
            .uncaptured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            None => Ok(()),
            Some(e) => Err(e),
        }
    }
}

impl Drop for Gpu {
    /// The device and its instance are destroyed here, under [`GPUS`].
    fn drop(&mut self) {
        let _one = GPUS.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.held.take());
    }
}

pub(crate) fn device_lost(reason: &str) -> CoreError {
    CoreError::new(
        "GPU_DEVICE_LOST",
        format!("the GPU device was lost ({reason})"),
    )
    .with_details(json!({ "reason": reason }))
}

/// A wgpu error as an error code.
pub fn map_error(e: &wgpu::Error) -> CoreError {
    match e {
        wgpu::Error::OutOfMemory { .. } => CoreError::new(
            "GPU_OUT_OF_MEMORY",
            format!("the GPU ran out of memory: {e}"),
        )
        .with_details(json!({ "error": e.to_string() })),
        wgpu::Error::Validation { description, .. } => {
            CoreError::new("INTERNAL", format!("GPU validation error: {description}"))
                .with_details(json!({ "gpu": "validation", "error": description }))
        }
        wgpu::Error::Internal { description, .. } => {
            CoreError::new("INTERNAL", format!("GPU internal error: {description}"))
                .with_details(json!({ "gpu": "internal", "error": description }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_device_says_whether_the_adapter_was_pinned() {
        let env = no_device(AdapterChoice::Auto, AdapterPinSource::Env, &"lost");
        assert_eq!(env.code, "GPU_UNAVAILABLE");
        assert_eq!(
            env.details,
            json!({ "choice": "Auto", "reason": "noDevice", "pinned": true })
        );
        for source in [AdapterPinSource::None, AdapterPinSource::Probe] {
            let e = no_device(AdapterChoice::Auto, source, &"lost");
            assert_eq!(e.details["pinned"], json!(false), "{source:?}");
        }
    }

    #[test]
    fn webgpu_refusals_use_the_rows_reasons() {
        let adapter = web_unavailable(false, &"none");
        assert_eq!(adapter.code, "GPU_UNAVAILABLE");
        assert_eq!(
            adapter.details,
            json!({ "choice": "webgpu", "reason": "noAdapter" })
        );
        // Never pinned in a browser, so a worker would never retry it (`job_error`).
        let device = web_unavailable(true, &"lost");
        assert_eq!(
            device.details,
            json!({ "choice": "webgpu", "reason": "noDevice", "pinned": false })
        );
    }

    #[test]
    fn fin_gpu_values() {
        assert_eq!(AdapterChoice::parse("").unwrap(), AdapterChoice::Auto);
        assert_eq!(
            AdapterChoice::parse(" Software ").unwrap(),
            AdapterChoice::Software
        );
        assert_eq!(
            AdapterChoice::parse("metal").unwrap(),
            AdapterChoice::Backend(wgpu::Backends::METAL)
        );
        assert_eq!(
            AdapterChoice::parse("d3d12").unwrap(),
            AdapterChoice::Backend(wgpu::Backends::DX12)
        );
        assert_eq!(
            AdapterChoice::parse("cuda").unwrap_err().code,
            "GPU_UNAVAILABLE"
        );
    }

    #[test]
    fn the_driver_id_follows_the_build_and_mesa_is_named() {
        let a = driver_id("llvmpipe", "Mesa 25.2.8 (LLVM 20.1.2)");
        assert_eq!(a.len(), 16);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(a, driver_id("llvmpipe", "Mesa 25.2.8 (LLVM 20.1.2)"));
        assert_ne!(a, driver_id("llvmpipe", "Mesa 25.2.9 (LLVM 20.1.2)"));
        assert_ne!(a, driver_id("radv", "Mesa 25.2.8 (LLVM 20.1.2)"));
        // The separator keeps the name and the text apart.
        assert_ne!(driver_id("ab", "c"), driver_id("a", "bc"));
        assert!(is_mesa("Mesa 25.2.8 (LLVM 20.1.2)"));
        assert!(!is_mesa("580.95.05"));
        assert!(!is_mesa(""));
    }

    #[test]
    fn driver_major_is_the_first_number() {
        for (text, want) in [
            ("Mesa 25.2.8 (LLVM 20.1.2)", Some(25)),
            ("580.95.05", Some(580)),
            ("32.0.101.6078", Some(32)),
            ("", None),
            ("no digits here", None),
            ("99999999999.1", None),
        ] {
            assert_eq!(driver_major(text), want, "{text:?}");
        }
    }

    #[test]
    fn auto_prefers_d3d12_on_windows() {
        let first = AdapterChoice::Auto.backends()[0];
        if cfg!(windows) {
            assert_eq!(first, wgpu::Backends::DX12);
        } else {
            assert_eq!(first, wgpu::Backends::PRIMARY);
        }
        assert_eq!(
            AdapterChoice::Backend(wgpu::Backends::VULKAN).backends(),
            [wgpu::Backends::VULKAN]
        );
        assert_eq!(
            AdapterChoice::Software.backends(),
            [wgpu::Backends::PRIMARY]
        );
    }

    #[test]
    fn allocation_failures_and_bugs_map_to_their_codes() {
        let oom = wgpu::Error::OutOfMemory {
            source: Box::new(std::io::Error::other("no VRAM")),
        };
        assert_eq!(map_error(&oom).code, "GPU_OUT_OF_MEMORY");
        let invalid = wgpu::Error::Validation {
            source: Box::new(std::io::Error::other("bad")),
            description: "bad bind group".into(),
        };
        let e = map_error(&invalid);
        assert_eq!(
            (e.code.as_str(), &e.details["gpu"]),
            ("INTERNAL", &json!("validation"))
        );
        let internal = wgpu::Error::Internal {
            source: Box::new(std::io::Error::other("x")),
            description: "x".into(),
        };
        assert_eq!(map_error(&internal).code, "INTERNAL");
        assert_eq!(device_lost("Destroyed: gone").code, "GPU_DEVICE_LOST");
    }
}
