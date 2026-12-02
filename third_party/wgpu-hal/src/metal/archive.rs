//! Finisher's patch (`PATCHES.md`): a shader archive for a Metal device, one file that is both an
//! `MTLLibrary` (each function's AIR) and an `MTLBinaryArchive` (each pipeline's GPU binary).
//!
//! - **Record** ([`super::Device::record_shader_archive`]): every pipeline the device creates
//!   from then on adds its functions to a new, empty archive; [`super::Device::save_shader_archive`]
//!   writes it. A trusted process runs this over a fixed pipeline set.
//! - **Use** ([`super::Device::use_shader_archive`]): the file is opened read-only, as a library
//!   and as a binary archive. A pipeline stage whose function is in the library takes it from
//!   there (no Metal shading language compile), and a pipeline whose binary is in the archive
//!   takes that (no GPU compile). Anything missing compiles as without an archive. Nothing is
//!   ever written to the file.
//!
//! A stage's function is named by a digest of the Metal shading language naga writes for it
//! ([`function_name`]), so one archive holds every module's `fs_main` apart, and a stage whose
//! source changed (another naga, another shader) finds no function and compiles.

use alloc::{format, string::String, sync::Arc};
use core::sync::atomic::{AtomicUsize, Ordering};
use std::path::Path;

use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_metal::{
    MTLBinaryArchive, MTLBinaryArchiveDescriptor, MTLComputePipelineDescriptor, MTLDevice,
    MTLLanguageVersion, MTLLibrary, MTLRenderPipelineDescriptor,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Record,
    Use,
}

/// What an archive did for this device so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShaderArchiveStats {
    /// Stage functions taken from the archive's library.
    pub functions_found: usize,
    /// Stage functions compiled from source (all of them while recording).
    pub functions_compiled: usize,
    /// Pipelines whose GPU binary the archive held.
    pub pipelines_found: usize,
    /// Pipelines compiled for the GPU (an archive miss, or while recording).
    pub pipelines_compiled: usize,
    /// Pipelines added to a recording archive.
    pub pipelines_recorded: usize,
}

#[derive(Debug)]
pub(super) struct ShaderArchive {
    mode: Mode,
    archive: Retained<ProtocolObject<dyn MTLBinaryArchive>>,
    /// The file as a library (use only).
    library: Option<Retained<ProtocolObject<dyn MTLLibrary>>>,
    functions_found: AtomicUsize,
    functions_compiled: AtomicUsize,
    pipelines_found: AtomicUsize,
    pipelines_compiled: AtomicUsize,
    pipelines_recorded: AtomicUsize,
}

// SAFETY: Metal's binary archives and libraries are thread-safe objects (Apple's "Metal
// Programming Guide": device-created objects other than command encoders may be used from any
// thread), as wgpu-hal already assumes for the libraries its pipelines hold.
unsafe impl Send for ShaderArchive {}
unsafe impl Sync for ShaderArchive {}

/// 32 hex digits of the 128-bit FNV-1a digest of `bytes`.
fn fnv128(parts: &[&[u8]]) -> String {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let mut h = OFFSET;
    for part in parts {
        for b in part.iter().chain(&[0u8]) {
            h ^= u128::from(*b);
            h = h.wrapping_mul(PRIME);
        }
    }
    format!("{h:032x}")
}

/// The name a stage's function gets in an archive: a digest of the Metal shading language
/// naga wrote for it (with its entry point under its own name) and the language version it
/// is compiled at.
pub(super) fn function_name(source: &str, version: MTLLanguageVersion) -> String {
    let v = format!("{}", version.0);
    format!("fin_{}", fnv128(&[source.as_bytes(), v.as_bytes()]))
}

fn url(path: &Path) -> Result<Retained<NSURL>, String> {
    let s = path
        .to_str()
        .ok_or_else(|| format!("not UTF-8: {}", path.display()))?;
    Ok(NSURL::fileURLWithPath(&NSString::from_str(s)))
}

impl ShaderArchive {
    fn stats(&self) -> ShaderArchiveStats {
        ShaderArchiveStats {
            functions_found: self.functions_found.load(Ordering::Relaxed),
            functions_compiled: self.functions_compiled.load(Ordering::Relaxed),
            pipelines_found: self.pipelines_found.load(Ordering::Relaxed),
            pipelines_compiled: self.pipelines_compiled.load(Ordering::Relaxed),
            pipelines_recorded: self.pipelines_recorded.load(Ordering::Relaxed),
        }
    }

    /// The function `name` from the archive's library, counted; `None` while recording or when
    /// it holds none (the caller compiles and calls [`ShaderArchive::compiled`]).
    pub(super) fn library_with(
        &self,
        name: &str,
    ) -> Option<Retained<ProtocolObject<dyn MTLLibrary>>> {
        let library = self.library.as_ref()?;
        library.newFunctionWithName(&NSString::from_str(name))?;
        self.functions_found.fetch_add(1, Ordering::Relaxed);
        Some(library.clone())
    }

    pub(super) fn compiled(&self) {
        self.functions_compiled.fetch_add(1, Ordering::Relaxed);
    }

    fn array(&self) -> Retained<NSArray<ProtocolObject<dyn MTLBinaryArchive>>> {
        NSArray::from_retained_slice(&[self.archive.clone()])
    }

    /// Prepares a render pipeline's descriptor: records it, or points it at the archive.
    /// Returns whether to create it with `FailOnBinaryArchiveMiss` first.
    pub(super) fn render(&self, d: &MTLRenderPipelineDescriptor) -> Result<bool, String> {
        match self.mode {
            Mode::Record => {
                self.archive
                    .addRenderPipelineFunctionsWithDescriptor_error(d)
                    .map_err(|e| format!("recording a render pipeline: {e:?}"))?;
                self.recorded();
                Ok(false)
            }
            Mode::Use => {
                d.setBinaryArchives(Some(&self.array()));
                Ok(true)
            }
        }
    }

    /// [`ShaderArchive::render`] for a compute pipeline.
    pub(super) fn compute(&self, d: &MTLComputePipelineDescriptor) -> Result<bool, String> {
        match self.mode {
            Mode::Record => {
                self.archive
                    .addComputePipelineFunctionsWithDescriptor_error(d)
                    .map_err(|e| format!("recording a compute pipeline: {e:?}"))?;
                self.recorded();
                Ok(false)
            }
            Mode::Use => {
                d.setBinaryArchives(Some(&self.array()));
                Ok(true)
            }
        }
    }

    fn recorded(&self) {
        self.pipelines_recorded.fetch_add(1, Ordering::Relaxed);
        self.pipelines_compiled.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts a pipeline created with the archive: `found` when its binary was there.
    pub(super) fn pipeline(&self, found: bool) {
        let c = if found {
            &self.pipelines_found
        } else {
            &self.pipelines_compiled
        };
        c.fetch_add(1, Ordering::Relaxed);
    }
}

impl super::Device {
    pub(super) fn shader_archive(&self) -> Option<Arc<ShaderArchive>> {
        self.shader_archive.read().clone()
    }

    /// Opens the shader archive at `path` read-only for this device's pipelines from now on
    /// (module docs). Replaces an archive set before.
    pub fn use_shader_archive(&self, path: &Path) -> Result<(), String> {
        let device = &self.shared.device;
        let url = url(path)?;
        let library = device
            .newLibraryWithURL_error(&url)
            .map_err(|e| format!("opening {} as a library: {e:?}", path.display()))?;
        let d = MTLBinaryArchiveDescriptor::new();
        d.setUrl(Some(&url));
        let archive = device
            .newBinaryArchiveWithDescriptor_error(&d)
            .map_err(|e| format!("opening {} as a binary archive: {e:?}", path.display()))?;
        self.set(Mode::Use, archive, Some(library));
        Ok(())
    }

    /// Starts recording this device's pipelines into a new, empty archive (module docs).
    pub fn record_shader_archive(&self) -> Result<(), String> {
        let archive = self
            .shared
            .device
            .newBinaryArchiveWithDescriptor_error(&MTLBinaryArchiveDescriptor::new())
            .map_err(|e| format!("a new binary archive: {e:?}"))?;
        self.set(Mode::Record, archive, None);
        Ok(())
    }

    /// Writes the recording archive to `path` (a new file; Metal refuses to replace one).
    pub fn save_shader_archive(&self, path: &Path) -> Result<(), String> {
        let a = self
            .shader_archive()
            .filter(|a| a.mode == Mode::Record)
            .ok_or("no shader archive is being recorded")?;
        let url = url(path)?;
        a.archive
            .serializeToURL_error(&url)
            .map_err(|e| format!("writing {}: {e:?}", path.display()))
    }

    /// What the archive did so far; `None` without one.
    pub fn shader_archive_stats(&self) -> Option<ShaderArchiveStats> {
        self.shader_archive().map(|a| a.stats())
    }

    fn set(
        &self,
        mode: Mode,
        archive: Retained<ProtocolObject<dyn MTLBinaryArchive>>,
        library: Option<Retained<ProtocolObject<dyn MTLLibrary>>>,
    ) {
        *self.shader_archive.write() = Some(Arc::new(ShaderArchive {
            mode,
            archive,
            library,
            functions_found: AtomicUsize::new(0),
            functions_compiled: AtomicUsize::new(0),
            pipelines_found: AtomicUsize::new(0),
            pipelines_compiled: AtomicUsize::new(0),
            pipelines_recorded: AtomicUsize::new(0),
        }));
    }
}
