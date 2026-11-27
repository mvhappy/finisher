//! The adapter pin (6D): `FIN_GPU_ADAPTER=<backend>:<vendor hex>:<device hex>` (`dx12:1002:7550`)
//! names one adapter by identity. `FIN_GPU` still picks the backend family and the pin narrows
//! it; `FIN_GPU=software` ignores it. `none` (or unset) is no pin; `finisherd` sets it for the
//! media family from its first capability answer, unless its own environment already has it.

use std::fmt;

use fin_core::CoreError;
use serde_json::json;

use crate::device::AdapterChoice;
use crate::pick::AdapterFacts;

/// One adapter's identity: its backend and PCI vendor and device ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterPin {
    pub backend: wgpu::Backend,
    pub vendor: u32,
    pub device: u32,
}

/// A backend as the capability report names it (`dx12`, `vulkan`, `metal`, `gl`,
/// `browserwebgpu`, `noop`).
pub fn backend_name(b: wgpu::Backend) -> String {
    format!("{b:?}").to_ascii_lowercase()
}

fn bad(value: &str, why: &str) -> CoreError {
    CoreError::new(
        "GPU_UNAVAILABLE",
        format!("FIN_GPU_ADAPTER={value} names no adapter: {why}"),
    )
    .with_details(json!({ "env": "FIN_GPU_ADAPTER", "value": value, "reason": "badAdapterPin" }))
    .with_fix(
        "set FIN_GPU_ADAPTER to <backend>:<vendor hex>:<device hex> (dx12:1002:7550), or none",
    )
}

fn hex(value: &str, part: &str) -> Result<u32, CoreError> {
    let digits = part
        .strip_prefix("0x")
        .or_else(|| part.strip_prefix("0X"))
        .unwrap_or(part);
    if digits.is_empty() || digits.len() > 8 {
        return Err(bad(value, "an id is 1 to 8 hex digits"));
    }
    u32::from_str_radix(digits, 16).map_err(|_| bad(value, "an id is not hex"))
}

impl AdapterPin {
    /// Parses a `FIN_GPU_ADAPTER` value: `None` for an empty value or `none`.
    pub fn parse(value: &str) -> Result<Option<AdapterPin>, CoreError> {
        let v = value.trim().to_ascii_lowercase();
        if v.is_empty() || v == "none" {
            return Ok(None);
        }
        let parts: Vec<&str> = v.split(':').collect();
        let [backend, vendor, device] = parts[..] else {
            return Err(bad(value, "not <backend>:<vendor>:<device>"));
        };
        let backend = match backend {
            "dx12" | "d3d12" => wgpu::Backend::Dx12,
            "vulkan" => wgpu::Backend::Vulkan,
            "metal" => wgpu::Backend::Metal,
            "gl" => wgpu::Backend::Gl,
            "webgpu" | "browserwebgpu" => wgpu::Backend::BrowserWebGpu,
            _ => return Err(bad(value, "an unknown backend")),
        };
        Ok(Some(AdapterPin {
            backend,
            vendor: hex(value, vendor)?,
            device: hex(value, device)?,
        }))
    }

    /// The identity of `facts`.
    pub fn of(facts: &AdapterFacts) -> AdapterPin {
        AdapterPin {
            backend: facts.backend,
            vendor: facts.vendor,
            device: facts.device,
        }
    }

    pub fn matches(self, facts: &AdapterFacts) -> bool {
        AdapterPin::of(facts) == self
    }
}

impl fmt::Display for AdapterPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let backend = backend_name(self.backend);
        write!(f, "{backend}:{:x}:{:x}", self.vendor, self.device)
    }
}

/// What `FIN_GPU` and `FIN_GPU_ADAPTER` ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuRequest {
    pub choice: AdapterChoice,
    /// Always `None` under `FIN_GPU=software`.
    pub pin: Option<AdapterPin>,
}

impl GpuRequest {
    /// The request of a `FIN_GPU` and a `FIN_GPU_ADAPTER` value. `software` ignores the pin
    /// (not even parsed); a pin outside `FIN_GPU`'s backends is refused.
    pub fn parse(gpu: &str, adapter: &str) -> Result<GpuRequest, CoreError> {
        let choice = AdapterChoice::parse(gpu)?;
        if choice == AdapterChoice::Software {
            return Ok(GpuRequest { choice, pin: None });
        }
        let pin = AdapterPin::parse(adapter)?;
        if let Some(p) = pin {
            let set = wgpu::Backends::from(p.backend);
            if !choice.backends().iter().any(|b| b.contains(set)) {
                return Err(CoreError::new(
                    "GPU_UNAVAILABLE",
                    format!("FIN_GPU_ADAPTER={p} is outside FIN_GPU's backends ({choice:?})"),
                )
                .with_details(json!({ "reason": "pinOutsideChoice", "wanted": p.to_string() }))
                .with_fix("unset FIN_GPU or FIN_GPU_ADAPTER, or make them name one backend"));
            }
        }
        Ok(GpuRequest { choice, pin })
    }

    /// The request in the environment.
    pub fn from_env() -> Result<GpuRequest, CoreError> {
        let var = |k| std::env::var(k).unwrap_or_default();
        GpuRequest::parse(&var("FIN_GPU"), &var("FIN_GPU_ADAPTER"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RX: AdapterPin = AdapterPin {
        backend: wgpu::Backend::Dx12,
        vendor: 0x1002,
        device: 0x7550,
    };

    #[test]
    fn fin_gpu_adapter_values() {
        assert_eq!(AdapterPin::parse("dx12:1002:7550").unwrap(), Some(RX));
        assert_eq!(
            AdapterPin::parse(" D3D12:0x1002:0X7550 ").unwrap(),
            Some(RX)
        );
        assert_eq!(
            AdapterPin::parse("vulkan:10005:0").unwrap(),
            Some(AdapterPin {
                backend: wgpu::Backend::Vulkan,
                vendor: 0x10005,
                device: 0
            })
        );
        for none in ["", "  ", "none", "NONE"] {
            assert_eq!(AdapterPin::parse(none).unwrap(), None, "{none:?}");
        }
        for bad in [
            "dx12",
            "dx12:1002",
            "dx12:1002:7550:1",
            "cuda:1002:7550",
            "dx12:zz:7550",
            "dx12::7550",
            "dx12:1002:123456789",
            "dx12:-1:7550",
        ] {
            let e = AdapterPin::parse(bad).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details["reason"]),
                ("GPU_UNAVAILABLE", &json!("badAdapterPin")),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_pin_prints_as_it_parses() {
        assert_eq!(RX.to_string(), "dx12:1002:7550");
        for p in ["dx12:1002:7550", "vulkan:10de:2684", "metal:106b:0"] {
            assert_eq!(AdapterPin::parse(p).unwrap().unwrap().to_string(), p);
        }
    }

    #[test]
    fn fin_gpu_picks_the_family_and_the_pin_narrows_it() {
        let r = GpuRequest::parse("", "dx12:1002:7550").unwrap();
        assert_eq!((r.choice, r.pin), (AdapterChoice::Auto, Some(RX)));
        let r = GpuRequest::parse("dx12", "dx12:1002:7550").unwrap();
        assert_eq!(r.pin, Some(RX));
        // Software ignores the pin, even a malformed one.
        for pin in ["dx12:1002:7550", "garbage"] {
            let r = GpuRequest::parse("software", pin).unwrap();
            assert_eq!((r.choice, r.pin), (AdapterChoice::Software, None));
        }
        // A pin outside the named backend is refused, not silently dropped.
        let e = GpuRequest::parse("vulkan", "dx12:1002:7550").unwrap_err();
        assert_eq!(e.details["reason"], json!("pinOutsideChoice"));
        assert_eq!(
            GpuRequest::parse("vulkan", "none").unwrap().pin,
            None,
            "none is no pin"
        );
    }
}
