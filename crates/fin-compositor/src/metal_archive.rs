//! Finisher's own Metal shader archive (7C Task 21, #876; spec 7 §25.4): one file that is both
//! a Metal library of the compositor's stage functions and a binary archive of its pipelines
//! (`third_party/wgpu-hal`'s `metal/archive.rs`, Finisher's patch).
//!
//! `media.shaderCache` records it on macOS: a fresh adapter, [`Gpu::record_metal_archive`],
//! `Compositor::warm` (Finisher's fixed pipeline set, no input read), then
//! [`Gpu::save_metal_archive`] into the job's `out/`, which `finisherd` checks and publishes
//! read-only. A confined media worker gets the published file's path in [`ARCHIVE_ENV`] and a
//! read grant on it alone; [`Gpu`]'s open then uses it (`Gpu::finish`), so its pipelines skip
//! both Metal compiles without the user's shader caches. A missing, damaged or stale archive
//! (another macOS build, another shader set) only misses: those pipelines compile as before.
//!
//! Only Finisher's own shaders reach it: the compositor's modules are `include_str!`s and its
//! effect stages' sources are `&'static str` (`stages::StageShader`); a media worker compiles
//! no plugin or user shader.

use std::path::Path;

use crate::device::Gpu;

/// The archive a media worker uses: an absolute path, set by `finisherd` on macOS.
pub const ARCHIVE_ENV: &str = "FIN_METAL_ARCHIVE";

/// What an archive did for one device: functions and pipelines found in it or compiled.
pub use wgpu_archive::Stats as MetalArchiveStats;

#[cfg(target_vendor = "apple")]
mod wgpu_archive {
    pub use wgpu::hal::metal::ShaderArchiveStats as Stats;

    /// `f` on the device's Metal half; `Err` on another backend.
    #[allow(unsafe_code)]
    pub(super) fn with<T>(
        device: &wgpu::Device,
        f: impl FnOnce(&wgpu::hal::metal::Device) -> Result<T, String>,
    ) -> Result<T, String> {
        // SAFETY: the guard is only borrowed for `f`, which neither destroys nor keeps it.
        let hal = unsafe { device.as_hal::<wgpu::hal::api::Metal>() };
        f(&*hal.ok_or("the device is not a Metal device")?)
    }
}

#[cfg(not(target_vendor = "apple"))]
mod wgpu_archive {
    /// Off Apple platforms there is no archive; never constructed.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct Stats {
        pub functions_found: usize,
        pub functions_compiled: usize,
        pub pipelines_found: usize,
        pub pipelines_compiled: usize,
        pub pipelines_recorded: usize,
    }

    pub(super) fn with<T>(
        _: &wgpu::Device,
        _: impl FnOnce(&()) -> Result<T, String>,
    ) -> Result<T, String> {
        Err("a Metal shader archive is macOS only".into())
    }
}

impl Gpu {
    /// Opens the archive at `path` read-only for this device's pipelines from now on.
    pub fn use_metal_archive(&self, path: &Path) -> Result<(), String> {
        #[cfg(target_vendor = "apple")]
        return wgpu_archive::with(self.device(), |d| d.use_shader_archive(path));
        #[cfg(not(target_vendor = "apple"))]
        return wgpu_archive::with(self.device(), |_| {
            let _ = path;
            Ok(())
        });
    }

    /// Starts recording this device's pipelines into a new, empty archive.
    pub fn record_metal_archive(&self) -> Result<(), String> {
        #[cfg(target_vendor = "apple")]
        return wgpu_archive::with(self.device(), |d| d.record_shader_archive());
        #[cfg(not(target_vendor = "apple"))]
        return wgpu_archive::with(self.device(), |_| Ok(()));
    }

    /// Writes the recording archive to `path`, a new file.
    pub fn save_metal_archive(&self, path: &Path) -> Result<(), String> {
        #[cfg(target_vendor = "apple")]
        return wgpu_archive::with(self.device(), |d| d.save_shader_archive(path));
        #[cfg(not(target_vendor = "apple"))]
        return wgpu_archive::with(self.device(), |_| {
            let _ = path;
            Ok(())
        });
    }

    /// What this device's archive did so far; `None` without one.
    pub fn metal_archive_stats(&self) -> Option<MetalArchiveStats> {
        #[cfg(target_vendor = "apple")]
        return wgpu_archive::with(self.device(), |d| Ok(d.shader_archive_stats()))
            .ok()
            .flatten();
        #[cfg(not(target_vendor = "apple"))]
        return None;
    }

    /// [`ARCHIVE_ENV`]'s archive, when set (a confined media worker on macOS): a failure to
    /// open it is said on stderr and the device goes on without one.
    pub(crate) fn use_metal_archive_from_env(&self) {
        let Some(path) = std::env::var_os(ARCHIVE_ENV).filter(|p| !p.is_empty()) else {
            return;
        };
        if let Err(e) = self.use_metal_archive(Path::new(&path)) {
            eprintln!("fin-compositor: no Metal shader archive: {e}");
        }
    }
}
