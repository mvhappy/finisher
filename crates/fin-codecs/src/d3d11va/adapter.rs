//! Which adapter a D3D11VA decoder runs on (6B-2 Decision 10, OD7): the pinned adapter (the
//! compositor's, else the host's default: 6B-1's most-dedicated-memory hardware adapter) when
//! it lists the codec's DXVA profile; otherwise the first hardware adapter in DXGI's order that
//! does, noted in the report (`otherDecodeAdapter`, informational). Planes go through a CPU copy
//! until 6G, so another GPU costs nothing in correctness, and while they do the backend's
//! registry adapter is `None` (the same-adapter filter must not drop it); the report records
//! the adapter's PCI ids. `FIN_D3D11VA_ADAPTER=<luid hex>` overrides the choice on validation
//! hosts: only that adapter is tried.

use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::jobs::AdapterId;
use serde::Serialize;
use serde_json::json;

use super::caps::D3d11vaCaps;
use super::{AdapterInfo, DeviceHost};
use crate::config::AdapterBinding;

/// The override's environment variable.
pub const ADAPTER_ENV: &str = "FIN_D3D11VA_ADAPTER";

/// Planes leave the GPU through a CPU copy (6B-2); shared textures are 6G's.
pub const COPY_PATH: &str = "cpu";

fn bad_pin(value: &str, why: &str) -> CoreError {
    CoreError::new(
        "GPU_UNAVAILABLE",
        format!("{ADAPTER_ENV}={value} names no adapter: {why}"),
    )
    .with_details(json!({ "env": ADAPTER_ENV, "value": value, "reason": "badAdapterPin" }))
    .with_fix(format!(
        "set {ADAPTER_ENV} to an adapter's LUID in hex (0x0000000100002222), or unset it"
    ))
}

/// Parses an override: a LUID in hex, `0x` optional, at most 16 digits.
pub fn parse_override(value: &str) -> Result<u64, CoreError> {
    let v = value.trim();
    let digits = v
        .strip_prefix("0x")
        .or_else(|| v.strip_prefix("0X"))
        .unwrap_or(v);
    if digits.is_empty() || digits.len() > 16 {
        return Err(bad_pin(value, "not 1 to 16 hex digits"));
    }
    u64::from_str_radix(digits, 16).map_err(|_| bad_pin(value, "not hex"))
}

/// The override from the environment (`None` when unset).
pub fn env_override() -> Result<Option<u64>, CoreError> {
    match std::env::var(ADAPTER_ENV) {
        Ok(v) => parse_override(&v).map(Some),
        Err(_) => Ok(None),
    }
}

/// A device on the adapter chosen for a codec, with what the report says of it.
pub struct Chosen<D> {
    pub device: D,
    pub adapter: AdapterInfo,
    pub caps: D3d11vaCaps,
    /// Not the pinned adapter: the report notes `otherDecodeAdapter`.
    pub other_adapter: bool,
    /// Chosen by `FIN_D3D11VA_ADAPTER`.
    pub overridden: bool,
}

impl<D> Chosen<D> {
    /// The report's guidance code for this choice, if any.
    pub fn note(&self) -> Option<&'static str> {
        self.other_adapter.then_some("otherDecodeAdapter")
    }

    /// What the backend's `DecoderBackend::adapter` answers: `None` while the copy path is the
    /// CPU (Decision 10).
    pub fn registry_adapter(&self) -> Option<AdapterBinding> {
        None
    }

    /// The adapter the report records (its PCI ids).
    pub fn report_adapter(&self) -> AdapterBinding {
        self.adapter.binding()
    }
}

fn chosen<D>(
    (device, caps): (D, D3d11vaCaps),
    adapter: AdapterInfo,
    other_adapter: bool,
    overridden: bool,
) -> Chosen<D> {
    Chosen {
        device,
        adapter,
        caps,
        other_adapter,
        overridden,
    }
}

/// Opens `luid`'s video device and reads its capabilities: `Ok(None)` when the adapter refuses
/// a video device (WARP) or lacks the row.
fn try_adapter<H: DeviceHost>(
    host: &H,
    info: AdapterInfo,
    codec: VideoCodec,
    bit_depth: u8,
) -> Result<Option<(H::Device, D3d11vaCaps)>, CoreError> {
    let Some(mut device) = host.open(info.luid)? else {
        return Ok(None);
    };
    let caps = D3d11vaCaps::read(&mut device)?;
    Ok(caps
        .row(codec, bit_depth)
        .is_some()
        .then_some((device, caps)))
}

/// The device a decoder of `codec` at `bit_depth` runs on: on `over` alone when set, else the
/// pinned adapter (`pinned`, else the host's default), else the first other hardware adapter
/// with the row. `Ok(None)`: no adapter decodes it (no profile, WARP only, …); the next
/// candidate decodes. An adapter that fails to open is skipped; its error is answered only
/// when no adapter decodes the stream.
pub fn choose<H: DeviceHost>(
    host: &H,
    pinned: Option<u64>,
    over: Option<u64>,
    codec: VideoCodec,
    bit_depth: u8,
) -> Result<Option<Chosen<H::Device>>, CoreError> {
    if D3d11vaCaps::wanted(codec, bit_depth).is_none() {
        return Ok(None);
    }
    let all = host.adapters()?;
    if let Some(luid) = over {
        let info = all
            .iter()
            .copied()
            .find(|a| a.luid == luid)
            .ok_or_else(|| {
                CoreError::new(
                    "GPU_UNAVAILABLE",
                    format!("{ADAPTER_ENV} names no adapter here"),
                )
                .with_details(json!({ "reason": "adapterMissing", "backend": "d3d11va" }))
            })?;
        return Ok(try_adapter(host, info, codec, bit_depth)?.map(|d| chosen(d, info, false, true)));
    }
    let pin = pinned.or_else(|| host.default_adapter());
    let mut first_err = None;
    let mut attempt = |info: AdapterInfo| match try_adapter(host, info, codec, bit_depth) {
        Ok(d) => d,
        Err(e) => {
            first_err.get_or_insert(e);
            None
        }
    };
    if let Some(info) = pin.and_then(|l| all.iter().copied().find(|a| a.luid == l))
        && let Some(d) = attempt(info)
    {
        return Ok(Some(chosen(d, info, false, false)));
    }
    for info in all.iter().copied() {
        if Some(info.luid) == pin || !info.hardware() {
            continue;
        }
        if let Some(d) = attempt(info) {
            return Ok(Some(chosen(d, info, true, false)));
        }
    }
    first_err.map_or(Ok(None), Err)
}

/// One adapter's capabilities, as the bench records them (no LUID: it is per boot).
#[derive(Debug, Clone, Serialize)]
pub struct AdapterCaps {
    pub adapter: AdapterInfo,
    pub caps: D3d11vaCaps,
}

/// Every hardware adapter's capabilities (the bench's inventory, `real_device_caps_recorded`).
pub fn report_caps<H: DeviceHost>(host: &H) -> Result<Vec<AdapterCaps>, CoreError> {
    let mut out = Vec::new();
    for info in host.adapters()?.into_iter().filter(AdapterInfo::hardware) {
        if let Some(mut d) = host.open(info.luid)? {
            out.push(AdapterCaps {
                adapter: info,
                caps: D3d11vaCaps::read(&mut d)?,
            });
        }
    }
    Ok(out)
}

impl AdapterInfo {
    /// A hardware GPU: not a software adapter, not Microsoft's (WARP, the Basic Render Driver).
    pub fn hardware(&self) -> bool {
        !self.software && self.vendor_id != MICROSOFT
    }

    pub fn binding(&self) -> AdapterBinding {
        AdapterBinding {
            id: AdapterId {
                vendor_id: self.vendor_id,
                device_id: self.device_id,
                driver_major: self.driver_major,
            },
            luid: Some(self.luid),
        }
    }
}

/// Microsoft's PCI vendor id (WARP, the Basic Render Driver).
const MICROSOFT: u32 = 0x1414;
