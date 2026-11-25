//! The environment a hardware encoder's quality check speaks for (6E Task 30, #285, #391, #392):
//! [`quality_env`] reads, on the worker, the encoder adapter's full driver version and the OS
//! build, and digests them (`fin_media::jobs::env_id`). The capability row carries the digest as
//! `envId`; `finisherd` keys its quality results by it and the export worker recomputes it before
//! it opens a qualified encoder, so a driver or OS update since the check makes it stale. Only
//! the digest leaves this module (owner decision 7: no driver or OS string in a report).
//!
//! - **Windows**: the adapter's user-mode driver version (DXGI's `CheckInterfaceSupport`, all
//!   64 bits: `32.0.32015.7029`, by the binding's LUID) and the OS build with its update build
//!   revision (`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` `CurrentBuildNumber` and
//!   `UBR`, #391), else, when the registry cannot be read, the system directory's `mfplat.dll`
//!   file version (Media Foundation's own, which a cumulative update that changes the inbox MFTs
//!   moves too). The calls are `mf/sys/os.rs`'s. An encoder bound to no adapter has no driver
//!   to read (Media Foundation opens it on some default adapter, #392): `None`.
//! - **macOS**: VideoToolbox ships with the OS: the OS build (`ProductBuildVersion`,
//!   `fin_media::frames::gpu::os_build`) covers the driver.
//! - **Linux**: the kernel's release and version (`/proc/sys/kernel`). VA-API encoders are not
//!   built yet (#18); when they are, their driver's version joins the digest here.
//!
//! A part that cannot be read gives `None`: the row is not qualifiable and exports use software.

use fin_media::jobs::env_id;

use crate::AdapterBinding;

/// The `envId` of an encoder bound to `adapter` on this machine: [`env_id`] of its adapter's
/// driver version (off Windows none: the OS build covers it) and the OS build; `None` when either
/// cannot be read, and on Windows for an encoder bound to no adapter.
pub fn quality_env(adapter: Option<AdapterBinding>) -> Option<String> {
    let driver = driver(adapter)?;
    Some(env_id(driver.as_deref(), &os_build()?))
}

/// The adapter's full driver version where the OS build does not cover it (`Some(None)`: no
/// driver part), `None` when it cannot be read.
#[cfg(windows)]
fn driver(adapter: Option<AdapterBinding>) -> Option<Option<String>> {
    let v = crate::mf::sys::umd_version(adapter?.luid?)?;
    Some(Some(fin_media::jobs::umd_version(v)))
}

#[cfg(not(windows))]
fn driver(_adapter: Option<AdapterBinding>) -> Option<Option<String>> {
    Some(None)
}

#[cfg(windows)]
fn os_build() -> Option<String> {
    crate::mf::sys::os_build()
}

#[cfg(target_os = "macos")]
fn os_build() -> Option<String> {
    fin_media::frames::gpu::os_build().map(|b| format!("macos {b}"))
}

#[cfg(target_os = "linux")]
fn os_build() -> Option<String> {
    // OS files, never a library or project path (`scripts/clippy-allow.json`).
    #[allow(clippy::disallowed_methods)]
    let read = |name: &str| std::fs::read_to_string(format!("/proc/sys/kernel/{name}")).ok();
    let (release, version) = (read("osrelease")?, read("version")?);
    let (release, version) = (release.trim(), version.trim());
    (!release.is_empty()).then(|| format!("linux {release} {version}"))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn os_build() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #392: Windows reads the driver by the binding's LUID; an encoder bound to none (or to an
    /// adapter DXGI does not list) has no environment, so it is never qualified.
    #[cfg(windows)]
    #[test]
    fn an_unbound_or_unknown_adapter_has_no_environment_on_windows() {
        assert_eq!(quality_env(None), None);
        let unknown = AdapterBinding {
            id: fin_media::jobs::AdapterId {
                vendor_id: 0x1002,
                device_id: 0x7550,
                driver_major: Some(32),
            },
            luid: Some(u64::MAX),
        };
        assert_eq!(quality_env(Some(unknown)), None);
        // The OS build itself reads (registry, else mfplat.dll).
        assert!(crate::mf::sys::os_build().is_some());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_os_build_alone_is_the_environment_off_windows() {
        let env = quality_env(None).expect("the OS build reads");
        assert_eq!(env.len(), 16, "{env}");
        assert_eq!(Some(env.clone()), quality_env(None), "stable");
        // No driver part off Windows: an adapter binding changes nothing.
        let bound = AdapterBinding {
            id: fin_media::jobs::AdapterId {
                vendor_id: 0x1002,
                device_id: 0x7550,
                driver_major: Some(32),
            },
            luid: None,
        };
        assert_eq!(quality_env(Some(bound)), Some(env));
    }
}
