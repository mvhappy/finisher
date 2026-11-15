//! The GPU device (spec §5.2): the adapter `FIN_GPU` picks (deterministically, [`pick`]), the
//! device and queue, and how wgpu failures become error codes: no adapter →
//! `GPU_UNAVAILABLE`, a lost device → `GPU_DEVICE_LOST`, an allocation failure →
//! `GPU_OUT_OF_MEMORY`, anything else (a validation or internal error, which is a bug) →
//! `INTERNAL`.

use std::sync::{Arc, Mutex, PoisonError};

use fin_core::CoreError;
use fin_core::events::payloads::AdapterPick;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::pick::{AdapterFacts, pick};

/// Which adapter to use: `FIN_GPU=auto|software|<backend>` (`metal`, `dx12`, `vulkan`,
/// `webgpu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterChoice {
    /// The primary backends' best adapter ([`pick`]: discrete first, a stable tie-break), a
    /// software one if that is all.
    Auto,
    /// A CPU adapter only: lavapipe (Vulkan) on Linux, WARP (D3D12) on Windows. macOS has
    /// none.
    Software,
    /// The best adapter of these backends ([`pick`]).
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
                .with_details(json!({ "FIN_GPU": value, "reason": "unknownChoice" }))
                .with_fix("set FIN_GPU to auto, software, metal, dx12, vulkan or webgpu"));
            }
        })
    }

    /// The backend sets in order of preference ([`pick`]: a GPU of an earlier set wins).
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
    /// The adapters enumerated for the choice's backends.
    pub adapters_seen: u32,
    /// Why this one was chosen ([`pick`]).
    pub pick: AdapterPick,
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

/// A device and queue on one adapter. Uncaptured wgpu errors and device loss are recorded,
/// never a panic; the compositor reports them at the end of the frame they happen in.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    summary: AdapterSummary,
    lost: Arc<Mutex<Option<String>>>,
    uncaptured: Arc<Mutex<Option<CoreError>>>,
}

fn unavailable(choice: AdapterChoice, reason: &str, message: String) -> CoreError {
    CoreError::new("GPU_UNAVAILABLE", message)
        .with_details(json!({ "choice": format!("{choice:?}"), "reason": reason }))
        .with_fix("install a GPU driver, or Mesa's lavapipe (Linux) / WARP (Windows) for software rendering")
}

impl Gpu {
    /// Opens the adapter `choice` names (blocking).
    pub fn new(choice: AdapterChoice) -> Result<Gpu, CoreError> {
        pollster::block_on(Gpu::open(choice))
    }

    /// Every adapter of `choice`'s backends. This is the list `request_adapter` sorts (by device
    /// type only, the driver's order among equals); [`pick`] orders it by a total key instead.
    /// `force_fallback_adapter` only filters that list to CPU adapters, so `software` needs no
    /// flag: lavapipe is a CPU-type Vulkan adapter and WARP a CPU-type D3D12 one in it.
    async fn adapters(choice: AdapterChoice) -> Vec<wgpu::Adapter> {
        let backends = choice
            .backends()
            .into_iter()
            .fold(wgpu::Backends::empty(), |all, b| all | b);
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = backends;
        desc.flags = wgpu::InstanceFlags::empty();
        // FXC (part of Windows) compiles D3D12 shaders; DXC would be a shipped DLL (spec §5.2).
        desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
        wgpu::Instance::new(desc).enumerate_adapters(backends).await
    }

    /// Opens the adapter `choice` names.
    pub async fn open(choice: AdapterChoice) -> Result<Gpu, CoreError> {
        let mut adapters = Gpu::adapters(choice).await;
        let facts: Vec<AdapterFacts> = adapters
            .iter()
            .map(|a| AdapterFacts::from(&a.get_info()))
            .collect();
        let seen = u32::try_from(facts.len()).unwrap_or(u32::MAX);
        let Some(chosen) = pick(&facts, choice) else {
            return Err(if facts.is_empty() || choice != AdapterChoice::Software {
                unavailable(
                    choice,
                    "noAdapter",
                    format!("no GPU adapter for {choice:?}"),
                )
            } else {
                unavailable(
                    choice,
                    "noSoftwareAdapter",
                    format!("no software adapter among {seen} adapters"),
                )
            });
        };
        let adapter = adapters.swap_remove(chosen.index);
        drop(adapters);
        let info = adapter.get_info();
        let software = info.device_type == wgpu::DeviceType::Cpu;
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("fin-compositor"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| {
                unavailable(
                    choice,
                    "noDevice",
                    format!("the adapter gave no device: {e}"),
                )
            })?;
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
        let summary = AdapterSummary {
            backend: format!("{:?}", info.backend).to_ascii_lowercase(),
            device_type: format!("{:?}", info.device_type),
            name: info.name.clone(),
            vendor: info.vendor,
            device: info.device,
            driver_major: driver_major(&info.driver_info),
            software,
            adapters_seen: seen,
            pick: chosen.reason,
            driver_id: driver_id(&info.driver, &info.driver_info),
            mesa: is_mesa(&info.driver_info),
        };
        Ok(Gpu {
            device,
            queue,
            summary,
            lost,
            uncaptured,
        })
    }

    pub fn info(&self) -> AdapterSummary {
        self.summary.clone()
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// `GPU_DEVICE_LOST` once the device is gone. Polls first (without blocking), which runs
    /// a pending device-lost callback.
    pub(crate) fn check_lost(&self) -> Result<(), CoreError> {
        let _ = self.device.poll(wgpu::PollType::Poll);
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
