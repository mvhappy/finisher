//! The GPU a frame feed is computed on (plan 6B-2 Decision 14): [`FeedGpu`], from the
//! capability report's [`GpuAdapter`] (the host) or the worker's own device
//! (`fin_compositor::Gpu::feed_gpu`), so both key a feed alike.
//!
//! The driver's identity is the compositor's `driver_id` (a digest of the driver's name and
//! version text), so a driver update makes another feed. **An adapter that reports no driver
//! strings** (wgpu's Metal backend: no PCI ids, empty `driver` and `driver_info`, so its
//! `driver_id` is [`EMPTY_DRIVER_ID`] on every Mac) is identified by a digest of its backend,
//! its name and the OS build instead (coordinator decision on review B1, recorded for Task 19):
//! Apple ships the Metal driver with the OS, so a macOS update makes another feed and two chips
//! never share one. The OS build is `ProductBuildVersion` from
//! `/System/Library/CoreServices/SystemVersion.plist` on macOS ([`os_build`]), none elsewhere.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::jobs::GpuAdapter;

/// The compositor's `driver_id("", "")`: what an adapter without driver strings reports
/// (`fin-compositor`'s tests pin the two equal).
pub const EMPTY_DRIVER_ID: &str = "2d3adedff11b61f1";

/// The GPU a feed is computed on (module docs): the adapter's backend, name and PCI ids,
/// whether it is a CPU adapter, and its driver's identity. Software adapters (lavapipe, WARP)
/// have one too.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedGpu {
    pub backend: String,
    /// The adapter's name as the backend reports it.
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub software: bool,
    /// 16 lower-case hex digits: the compositor's driver identity, or for an adapter without
    /// driver strings the digest of its backend, name and OS build (module docs).
    pub driver_id: String,
}

impl FeedGpu {
    /// The identity of `a` on this machine (its OS build from [`os_build`]); `None` for an
    /// answer without a driver identity (from before it was recorded), which the host
    /// re-probes before keying any feed.
    pub fn of(a: &GpuAdapter) -> Option<FeedGpu> {
        FeedGpu::of_with(a, os_build().as_deref())
    }

    /// [`FeedGpu::of`] with the OS build given.
    pub fn of_with(a: &GpuAdapter, os_build: Option<&str>) -> Option<FeedGpu> {
        let driver_id = a.driver_id.as_deref().filter(|d| !d.is_empty())?;
        Some(FeedGpu::identify(
            &a.backend, &a.name, a.vendor, a.device, a.software, driver_id, os_build,
        ))
    }

    /// The identity of an adapter given its parts (what `GpuAdapter` and the compositor's
    /// `AdapterSummary` both carry).
    pub fn identify(
        backend: &str,
        name: &str,
        vendor: u32,
        device: u32,
        software: bool,
        driver_id: &str,
        os_build: Option<&str>,
    ) -> FeedGpu {
        let driver_id = if driver_id == EMPTY_DRIVER_ID {
            without_driver(backend, name, os_build)
        } else {
            driver_id.to_string()
        };
        FeedGpu {
            backend: backend.to_string(),
            name: name.to_string(),
            vendor,
            device,
            software,
            driver_id,
        }
    }
}

/// 16 hex digits of the BLAKE3 digest of an adapter without driver strings: a domain tag,
/// then its backend, name and OS build, each ended by a 0 byte (an absent build is empty).
fn without_driver(backend: &str, name: &str, os_build: Option<&str>) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"fin feed gpu v1\0");
    for part in [backend, name, os_build.unwrap_or("")] {
        h.update(part.as_bytes());
        h.update(&[0]);
    }
    h.finalize().to_hex()[..16].to_string()
}

/// The OS build the Metal driver ships with: `ProductBuildVersion` of macOS's
/// `SystemVersion.plist`; `None` elsewhere or when it cannot be read.
pub fn os_build() -> Option<String> {
    if cfg!(target_os = "macos") {
        // An OS file, never a library or project path (`scripts/clippy-allow.json`).
        #[allow(clippy::disallowed_methods)]
        let text =
            std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
        product_build_version(&text)
    } else {
        None
    }
}

/// The `ProductBuildVersion` string of a `SystemVersion.plist` (XML): the `<string>` after
/// its `<key>`; `None` when absent, empty, longer than 32 bytes or not printable ASCII.
pub fn product_build_version(plist: &str) -> Option<String> {
    let after = plist.split_once("<key>ProductBuildVersion</key>")?.1;
    let value = after.trim_start().strip_prefix("<string>")?;
    let (build, _) = value.split_once("</string>")?;
    let ok = !build.is_empty()
        && build.len() <= 32
        && build
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.');
    ok.then(|| build.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_driver_id_is_the_digest_of_two_empty_strings() {
        // `fin_compositor::driver_id("", "")`: BLAKE3 of the one separator byte.
        assert_eq!(&blake3::hash(&[0]).to_hex()[..16], EMPTY_DRIVER_ID);
    }
}
