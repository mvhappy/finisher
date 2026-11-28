//! A D3D11 device on one adapter, the DXGI device manager a hardware-accelerated MFT is given,
//! and copies of decoded textures out through a staging texture (the copy path; shared handles
//! are 6G's).
//!
//! The adapter is found by LUID among DXGI's adapters (the compositor's, plan 6B-1 Task 6,
//! arch §27.3), else the hardware adapter with the most dedicated video memory, else the first
//! hardware one. The device is made with video support and
//! multithread protection (the MFT uses it from its own threads); every copy takes the
//! device's lock ([`ID3D11Multithread`]) around its copy and map.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_READ,
    D3D11_MAP_WRITE, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D, ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice,
    IDXGIFactory1,
};
use windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager;
use windows::core::Interface;

use super::com::{Hr, Mfplat};

/// What the copy and the reports need of an adapter: its LUID and PCI ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AdapterInfo {
    pub(crate) luid: u64,
    pub(crate) vendor_id: u32,
    pub(crate) device_id: u32,
    pub(crate) software: bool,
    /// The driver's major version (the user-mode driver version's top 16 bits: 32 for
    /// 32.0.32015.7029), what reports record (owner decision 7).
    pub(crate) driver_major: Option<u32>,
}

fn info(a: &IDXGIAdapter1) -> Result<AdapterInfo, Hr> {
    // SAFETY: a live adapter fills a plain struct.
    let d = unsafe { a.GetDesc1() }.map_err(|e| e.code().0)?;
    Ok(AdapterInfo {
        luid: (u64::from(d.AdapterLuid.HighPart as u32) << 32) | u64::from(d.AdapterLuid.LowPart),
        vendor_id: d.VendorId,
        device_id: d.DeviceId,
        software: d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
        // SAFETY: a live adapter; the IID is a constant. Fails for a driver without D3D10+.
        driver_major: unsafe { a.CheckInterfaceSupport(&IDXGIDevice::IID) }
            .ok()
            .map(|v| (v as u64 >> 48) as u32),
    })
}

/// Every adapter DXGI lists, in its order.
pub(crate) fn adapters() -> Result<Vec<(IDXGIAdapter1, AdapterInfo)>, Hr> {
    // SAFETY: no arguments; returns an owned factory.
    let f: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(|e| e.code().0)?;
    let mut out = Vec::new();
    for i in 0.. {
        // SAFETY: `EnumAdapters1` returns an owned adapter or `DXGI_ERROR_NOT_FOUND` past the end.
        let Ok(a) = (unsafe { f.EnumAdapters1(i) }) else {
            break;
        };
        let i = info(&a)?;
        out.push((a, i));
    }
    Ok(out)
}

/// The adapter `luid` names, else the default one (`None` asks for that: [`preferred`]).
pub(crate) fn adapter(luid: Option<u64>) -> Result<AdapterInfo, Hr> {
    pick(luid).map(|p| p.1)
}

/// The adapter a session with none named uses: the hardware adapter with the most dedicated
/// video memory (a discrete GPU, as the compositor prefers), DXGI's order breaking ties. DXGI's
/// own high-performance preference is not used: on a desktop with an iGPU and a dGPU it named
/// the iGPU here (Windows 11 build 26300).
fn preferred() -> Option<u64> {
    let all = adapters().ok()?;
    let mut best: Option<(usize, u64)> = None;
    for (a, i) in &all {
        if i.software || i.vendor_id == 0x1414 {
            continue;
        }
        // SAFETY: a live adapter fills a plain struct.
        let mem = unsafe { a.GetDesc1() }.map_or(0, |d| d.DedicatedVideoMemory);
        if best.is_none_or(|(m, _)| mem > m) {
            best = Some((mem, i.luid));
        }
    }
    best.map(|(_, l)| l)
}

fn pick(luid: Option<u64>) -> Result<(IDXGIAdapter1, AdapterInfo), Hr> {
    const NOT_FOUND: Hr = 0x887A_0002_u32 as i32; // DXGI_ERROR_NOT_FOUND
    let all = adapters()?;
    let want = luid.or_else(preferred);
    let found = match want {
        Some(l) => all.into_iter().find(|(_, i)| i.luid == l),
        None => all.into_iter().find(|(_, i)| !i.software),
    };
    found.ok_or(NOT_FOUND)
}

/// A D3D11 device with video support on the adapter `luid` names (else the default
/// one), and its immediate context.
fn device_on(luid: Option<u64>) -> Result<(ID3D11Device, ID3D11DeviceContext), Hr> {
    let (a, _) = pick(luid)?;
    let a: IDXGIAdapter = a.cast().map_err(|e| e.code().0)?;
    let (mut device, mut context) = (None, None);
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    // SAFETY: an adapter given with `UNKNOWN` driver type (required), no software module,
    // valid out-pointers.
    unsafe {
        D3D11CreateDevice(
            &a,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|e| e.code().0)?;
    match (device, context) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err(windows::Win32::Foundation::E_POINTER.0),
    }
}

/// A D3D11 device with video support on exactly the adapter `luid` names, its immediate
/// context and the adapter's info: what `d3d11va` decodes on (6B-2 Task 11). Made as Media
/// Foundation's devices are ([`device_on`]), without the multithread protection and device
/// manager MF needs: a `d3d11va` device is used from its session's thread only.
#[cfg_attr(not(feature = "testing"), allow(dead_code))]
pub(crate) fn video_device(
    luid: u64,
) -> Result<(ID3D11Device, ID3D11DeviceContext, AdapterInfo), Hr> {
    let info = adapter(Some(luid))?;
    let (device, context) = device_on(Some(luid))?;
    Ok((device, context, info))
}

/// The adapter a session naming none uses ([`preferred`]), by LUID.
#[cfg_attr(not(feature = "testing"), allow(dead_code))]
pub(crate) fn default_luid() -> Option<u64> {
    preferred()
}

/// Whether the adapter `luid` names (else the default one) decodes `profile` (a
/// `D3D11_DECODER_PROFILE_*`) to NV12, or P010 when `p010`, in hardware (DXVA): what Microsoft's
/// decoder MFT runs on there.
pub(crate) fn dxva(
    luid: Option<u64>,
    profile: &windows::core::GUID,
    p010: bool,
) -> Result<bool, Hr> {
    let (device, _) = device_on(luid)?;
    let video: ID3D11VideoDevice = device.cast().map_err(|e| e.code().0)?;
    let format = if p010 {
        DXGI_FORMAT_P010
    } else {
        DXGI_FORMAT_NV12
    };
    // SAFETY: a live video device, a profile GUID and a format; a profile it lacks is an error.
    Ok(unsafe { video.CheckVideoDecoderFormat(profile, format) }.is_ok_and(|b| b.as_bool()))
}

/// A D3D11 device on one adapter with its DXGI device manager.
pub(crate) struct D3d {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    lock: ID3D11Multithread,
    manager: IMFDXGIDeviceManager,
}

// SAFETY: the device is multithread-protected (`SetMultithreadProtected`), the context is
// used only under the device's lock (`Held`), and the DXGI device manager is free-threaded.
unsafe impl Send for D3d {}

impl D3d {
    /// A device on the adapter `luid` names (else the first hardware one).
    pub(crate) fn on(mf: &Mfplat, luid: Option<u64>) -> Result<D3d, Hr> {
        let (device, context) = device_on(luid)?;
        let lock: ID3D11Multithread = device.cast().map_err(|e| e.code().0)?;
        // SAFETY: a live device; the MFT and our copies use it from several threads.
        let _ = unsafe { lock.SetMultithreadProtected(true) };
        let (manager, token) = mf.device_manager()?;
        // SAFETY: the device is live and the token the manager's own.
        unsafe { manager.ResetDevice(&device, token) }.map_err(|e| e.code().0)?;
        Ok(D3d {
            device,
            context,
            lock,
            manager,
        })
    }

    pub(crate) fn manager(&self) -> &IMFDXGIDeviceManager {
        &self.manager
    }

    /// The LUID of the adapter the device itself reports (what the decoder runs on).
    pub(crate) fn device_luid(&self) -> Result<u64, Hr> {
        let d: IDXGIDevice = self.device.cast().map_err(|e| e.code().0)?;
        // SAFETY: a live DXGI device returns its owned adapter.
        let a = unsafe { d.GetAdapter() }.map_err(|e| e.code().0)?;
        let a: IDXGIAdapter1 = a.cast().map_err(|e| e.code().0)?;
        Ok(info(&a)?.luid)
    }

    /// The device removal reason (`S_OK` while it is fine).
    pub(crate) fn removed(&self) -> Hr {
        // SAFETY: a live device.
        unsafe { self.device.GetDeviceRemovedReason() }
            .err()
            .map_or(0, |e| e.code().0)
    }

    /// Copies `rows` luma rows of `y_bytes` and `rows.div_ceil(2)` chroma rows of `uv_bytes` out of slice `sub` of `tex` (NV12 or P010: the chroma plane follows
    /// the luma rows of the texture's full height). Returns `(luma, chroma)`, tight.
    pub(crate) fn copy_planes(
        &self,
        tex: &ID3D11Texture2D,
        sub: u32,
        y_bytes: usize,
        uv_bytes: usize,
        rows: u32,
    ) -> Result<(Vec<u8>, Vec<u8>), Hr> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: a live texture fills a plain struct.
        unsafe { tex.GetDesc(&mut desc) };
        if rows > desc.Height {
            return Err(windows::Win32::Foundation::E_INVALIDARG.0);
        }
        let staging_desc = D3D11_TEXTURE2D_DESC {
            MipLevels: 1,
            ArraySize: 1,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..desc
        };
        let mut staging = None;
        // SAFETY: a valid description and out-pointer.
        unsafe {
            self.device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
        }
        .map_err(|e| e.code().0)?;
        let staging = staging.ok_or(windows::Win32::Foundation::E_POINTER.0)?;
        let _held = Held::enter(&self.lock);
        // SAFETY: both textures are live, of the same format and size; slice `sub` exists in
        // the source (the decoder's output sample named it).
        unsafe {
            self.context
                .CopySubresourceRegion(&staging, 0, 0, 0, 0, tex, sub, None)
        };
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: a staging texture with CPU read access, subresource 0.
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
        }
        .map_err(|e| e.code().0)?;
        let pitch = map.RowPitch as usize;
        let base = map.pData as *const u8;
        if y_bytes.max(uv_bytes) > pitch || base.is_null() {
            // SAFETY: mapped above.
            unsafe { self.context.Unmap(&staging, 0) };
            return Err(windows::Win32::Foundation::E_INVALIDARG.0);
        }
        let mut luma = Vec::with_capacity(y_bytes * rows as usize);
        let mut chroma = Vec::with_capacity(uv_bytes * rows.div_ceil(2) as usize);
        let uv_at = pitch * desc.Height as usize;
        for y in 0..rows as usize {
            // SAFETY: the mapping holds `desc.Height` luma rows of `pitch` bytes and then
            // `desc.Height / 2` chroma rows (NV12/P010 layout); `y < rows ≤ desc.Height` and
            // both row lengths `≤ pitch` (checked above).
            luma.extend_from_slice(unsafe {
                std::slice::from_raw_parts(base.add(y * pitch), y_bytes)
            });
        }
        for y in 0..rows.div_ceil(2) as usize {
            // SAFETY: as above, chroma row `y < ⌈rows/2⌉ ≤ desc.Height/2` after the luma rows.
            chroma.extend_from_slice(unsafe {
                std::slice::from_raw_parts(base.add(uv_at + y * pitch), uv_bytes)
            });
        }
        // SAFETY: mapped above.
        unsafe { self.context.Unmap(&staging, 0) };
        Ok((luma, chroma))
    }
}

impl D3d {
    /// A D3D11 NV12 texture of `w` × `h` holding `nv12` (tight: `w` × `h` luma bytes, then the
    /// interleaved chroma rows), written through a staging texture: what a hardware MFT that
    /// takes only textures is given (AMD's on the RX 9070 XT, 6E Task 33).
    pub(crate) fn nv12_texture(&self, nv12: &[u8], w: u32, h: u32) -> Result<ID3D11Texture2D, Hr> {
        let (wu, hu) = (w as usize, h as usize);
        if nv12.len() < wu * hu + wu * hu.div_ceil(2) {
            return Err(windows::Win32::Foundation::E_INVALIDARG.0);
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            ..desc
        };
        let (mut tex, mut staging) = (None, None);
        // SAFETY: valid descriptions and out-pointers.
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut tex)) }
            .map_err(|e| e.code().0)?;
        // SAFETY: as above.
        unsafe {
            self.device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
        }
        .map_err(|e| e.code().0)?;
        let tex = tex.ok_or(windows::Win32::Foundation::E_POINTER.0)?;
        let staging = staging.ok_or(windows::Win32::Foundation::E_POINTER.0)?;
        let _held = Held::enter(&self.lock);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: a staging texture with CPU write access, subresource 0.
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_WRITE, 0, Some(&mut map))
        }
        .map_err(|e| e.code().0)?;
        let (pitch, base) = (map.RowPitch as usize, map.pData as *mut u8);
        if pitch < wu || base.is_null() {
            // SAFETY: mapped above.
            unsafe { self.context.Unmap(&staging, 0) };
            return Err(windows::Win32::Foundation::E_INVALIDARG.0);
        }
        // NV12 in a mapping: `h` luma rows of `pitch` bytes, then `⌈h/2⌉` chroma rows.
        for (row, src) in (0..hu).map(|y| (y, &nv12[y * wu..(y + 1) * wu])).chain(
            (0..hu.div_ceil(2)).map(|y| (hu + y, &nv12[wu * hu + y * wu..wu * hu + (y + 1) * wu])),
        ) {
            // SAFETY: row `row < h + ⌈h/2⌉` of the mapping, `wu ≤ pitch` bytes (checked).
            unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), base.add(row * pitch), wu) };
        }
        // SAFETY: mapped above; both textures live, of one format and size.
        unsafe {
            self.context.Unmap(&staging, 0);
            self.context.CopyResource(&tex, &staging);
        }
        Ok(tex)
    }
}

/// The device's lock, held until dropped.
struct Held<'a>(&'a ID3D11Multithread);

impl<'a> Held<'a> {
    fn enter(lock: &'a ID3D11Multithread) -> Held<'a> {
        // SAFETY: a live device's lock; released by `Drop`.
        unsafe { lock.Enter() };
        Held(lock)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        // SAFETY: entered in `enter`.
        unsafe { self.0.Leave() };
    }
}
