//! COM per thread and Media Foundation's platform library, loaded at run time.
//!
//! `mfplat.dll` is absent on a Windows N edition without the Media Feature Pack, so nothing
//! here imports it: a binary that did would not start there at all. It is loaded from
//! System32 the first time a thread asks ([`startup`]), its functions looked up by name, and
//! `MFStartup` called once per process; a missing library or function, or a failing
//! `MFStartup`, is the [`Missing`] answer every caller turns into `mediaFeaturePack` guidance
//! (plan 6B-1 Task 6). The process never calls `MFShutdown` (Media Foundation stays up for
//! the worker's life, as the OS expects of a process that keeps using it).

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType, IMFSample,
    MF_VERSION, MFT_REGISTER_TYPE_INFO,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{GUID, HRESULT, Interface, PCSTR, w};

/// An `HRESULT` as a number: what errors carry in `details` (never a message string).
pub(crate) type Hr = i32;

/// The `HRESULT` of a missing platform library (`HRESULT_FROM_WIN32(ERROR_MOD_NOT_FOUND)`).
pub(crate) const MOD_NOT_FOUND: Hr = 0x8007_007E_u32 as i32;

/// Media Foundation is not on this machine (or would not start): the code to report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Missing(pub(crate) Hr);

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type EnumEx = unsafe extern "system" fn(
    GUID,
    u32,
    *const MFT_REGISTER_TYPE_INFO,
    *const MFT_REGISTER_TYPE_INFO,
    *mut *mut *mut c_void,
    *mut u32,
) -> HRESULT;
type Enum2 = unsafe extern "system" fn(
    GUID,
    u32,
    *const MFT_REGISTER_TYPE_INFO,
    *const MFT_REGISTER_TYPE_INFO,
    *mut c_void,
    *mut *mut *mut c_void,
    *mut u32,
) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateSample = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateMemoryBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type CreateDeviceManager = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT;
type CreateSurfaceBuffer =
    unsafe extern "system" fn(*const GUID, *mut c_void, u32, i32, *mut *mut c_void) -> HRESULT;

/// The `mfplat.dll` functions Finisher calls.
pub(crate) struct Mfplat {
    pub(super) enum_ex: EnumEx,
    pub(super) enum2: Enum2,
    create_attributes: CreateAttributes,
    create_media_type: CreateMediaType,
    create_sample: CreateSample,
    create_memory_buffer: CreateMemoryBuffer,
    create_device_manager: CreateDeviceManager,
    create_surface_buffer: CreateSurfaceBuffer,
}

/// The process's `mfplat`, or why there is none.
static MFPLAT: OnceLock<Result<Mfplat, Missing>> = OnceLock::new();

/// Test hook: behave as an N edition without the Media Feature Pack (every [`startup`] fails
/// with [`MOD_NOT_FOUND`]; nothing is unloaded).
static HIDDEN: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "testing")]
pub(crate) fn hide_media_foundation(hidden: bool) {
    HIDDEN.store(hidden, Ordering::SeqCst);
}

fn proc<T>(lib: HMODULE, name: &[u8]) -> Result<T, Missing> {
    debug_assert_eq!(name.last(), Some(&0));
    debug_assert_eq!(std::mem::size_of::<T>(), std::mem::size_of::<usize>());
    // SAFETY: `name` is NUL-terminated (checked above) and `lib` a module this process loaded
    // and never frees.
    let f = unsafe { GetProcAddress(lib, PCSTR(name.as_ptr())) }.ok_or(Missing(MOD_NOT_FOUND))?;
    // SAFETY: `T` is the documented `extern "system"` signature of the function named `name`
    // (the type aliases above), a pointer-sized function pointer like `f`.
    Ok(unsafe { std::mem::transmute_copy(&f) })
}

fn load() -> Result<Mfplat, Missing> {
    // SAFETY: a literal file name; System32 only, so no current-directory or PATH lookup.
    let lib = unsafe { LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|e| Missing(e.code().0))?;
    let m = Mfplat {
        enum_ex: proc(lib, b"MFTEnumEx\0")?,
        enum2: proc(lib, b"MFTEnum2\0")?,
        create_attributes: proc(lib, b"MFCreateAttributes\0")?,
        create_media_type: proc(lib, b"MFCreateMediaType\0")?,
        create_sample: proc(lib, b"MFCreateSample\0")?,
        create_memory_buffer: proc(lib, b"MFCreateMemoryBuffer\0")?,
        create_device_manager: proc(lib, b"MFCreateDXGIDeviceManager\0")?,
        create_surface_buffer: proc(lib, b"MFCreateDXGISurfaceBuffer\0")?,
    };
    let start: Startup = proc(lib, b"MFStartup\0")?;
    // SAFETY: once per process (the `OnceLock`), on a thread in the MTA ([`startup`]); flags 1
    // = `MFSTARTUP_NOSOCKET` (no network sources).
    let hr = unsafe { start(MF_VERSION, 1) };
    if hr.is_err() {
        return Err(Missing(hr.0));
    }
    Ok(m)
}

thread_local! {
    /// This thread entered the MTA (`CoInitializeEx` succeeded or it already was in it).
    static MTA: Cell<bool> = const { Cell::new(false) };
}

/// This thread in COM's multithreaded apartment, and Media Foundation started: what every
/// Media Foundation call needs first. A thread already in a single-threaded apartment keeps
/// it (`RPC_E_CHANGED_MODE` is not an error here: the MFTs used are free-threaded).
pub(crate) fn startup() -> Result<&'static Mfplat, Missing> {
    if HIDDEN.load(Ordering::SeqCst) {
        return Err(Missing(MOD_NOT_FOUND));
    }
    if !MTA.get() {
        // SAFETY: no reserved pointer; the apartment lasts the thread's life (never
        // uninitialised: a decoder or encoder may move between threads, each entering it).
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;
        if hr.is_err() && hr.0 != RPC_E_CHANGED_MODE {
            return Err(Missing(hr.0));
        }
        MTA.set(true);
    }
    MFPLAT.get_or_init(load).as_ref().map_err(|m| *m)
}

/// Adopts an out-pointer an `mfplat` function filled (an owned reference).
fn adopt<T: Interface>(hr: HRESULT, raw: *mut c_void) -> Result<T, Hr> {
    hr.ok().map_err(|e| e.code().0)?;
    if raw.is_null() {
        return Err(windows::Win32::Foundation::E_POINTER.0);
    }
    // SAFETY: a successful create returned one owned reference to an object of `T`'s interface.
    Ok(unsafe { T::from_raw(raw) })
}

impl Mfplat {
    pub(crate) fn attributes(&self, size: u32) -> Result<IMFAttributes, Hr> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `raw` is a valid out-pointer.
        adopt(unsafe { (self.create_attributes)(&mut raw, size) }, raw)
    }

    pub(crate) fn media_type(&self) -> Result<IMFMediaType, Hr> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `raw` is a valid out-pointer.
        adopt(unsafe { (self.create_media_type)(&mut raw) }, raw)
    }

    pub(crate) fn sample(&self) -> Result<IMFSample, Hr> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `raw` is a valid out-pointer.
        adopt(unsafe { (self.create_sample)(&mut raw) }, raw)
    }

    pub(crate) fn memory_buffer(&self, len: u32) -> Result<IMFMediaBuffer, Hr> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: `raw` is a valid out-pointer.
        adopt(unsafe { (self.create_memory_buffer)(len, &mut raw) }, raw)
    }

    /// A media buffer over subresource 0 of the D3D11 texture `tex` (`MFCreateDXGISurfaceBuffer`),
    /// its length set to the whole picture.
    pub(crate) fn surface_buffer(
        &self,
        tex: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    ) -> Result<IMFMediaBuffer, Hr> {
        let iid = <windows::Win32::Graphics::Direct3D11::ID3D11Texture2D as Interface>::IID;
        let mut raw = std::ptr::null_mut();
        // SAFETY: a live texture (its raw `IUnknown` borrowed for the call, which takes its own
        // reference), its interface id, a valid out-pointer.
        let hr = unsafe { (self.create_surface_buffer)(&iid, tex.as_raw(), 0, 0, &mut raw) };
        let b: IMFMediaBuffer = adopt(hr, raw)?;
        // SAFETY: a plain read of a live buffer.
        let max = unsafe { b.GetMaxLength() }.map_err(|e| e.code().0)?;
        // SAFETY: the buffer's own maximum length.
        unsafe { b.SetCurrentLength(max) }.map_err(|e| e.code().0)?;
        Ok(b)
    }

    /// A DXGI device manager and its reset token.
    pub(crate) fn device_manager(&self) -> Result<(IMFDXGIDeviceManager, u32), Hr> {
        let (mut raw, mut token) = (std::ptr::null_mut(), 0u32);
        // SAFETY: both are valid out-pointers.
        let hr = unsafe { (self.create_device_manager)(&mut token, &mut raw) };
        Ok((adopt(hr, raw)?, token))
    }

    /// The activation objects an `MFTEnumEx`/`MFTEnum2` call returned, released array freed.
    pub(super) fn activates(
        &self,
        hr: HRESULT,
        list: *mut *mut c_void,
        n: u32,
    ) -> Result<Vec<IMFActivate>, Hr> {
        hr.ok().map_err(|e| e.code().0)?;
        let mut out = Vec::with_capacity(n as usize);
        if list.is_null() {
            return Ok(out);
        }
        for i in 0..n as usize {
            // SAFETY: the enumeration returned `n` entries, each an owned `IMFActivate`
            // reference (or null), in a `CoTaskMemAlloc`ed array.
            let raw = unsafe { *list.add(i) };
            if !raw.is_null() {
                // SAFETY: as above: one owned reference each.
                out.push(unsafe { IMFActivate::from_raw(raw) });
            }
        }
        // SAFETY: the array itself is the caller's to free with `CoTaskMemFree`.
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(list as *const c_void)) };
        Ok(out)
    }
}
