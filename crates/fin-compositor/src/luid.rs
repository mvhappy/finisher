//! The LUID of the adapter wgpu opened (plan 6B-1 Task 6, arch §27.3): on Windows' D3D12
//! backend it comes from the DXGI adapter wgpu holds, so a Media Foundation decoder or encoder
//! can be bound to the very GPU the compositor draws on (two adapters may share PCI ids). The
//! only `unsafe` in this crate.

/// The LUID as one number (`HighPart` above `LowPart`), `None` off D3D12.
#[cfg(windows)]
pub(crate) fn of(adapter: &wgpu::Adapter) -> Option<u64> {
    // SAFETY: the guard borrows the D3D12 adapter wgpu keeps alive for `adapter`'s life; it is
    // only read (its description) and dropped here, never destroyed or kept.
    let hal = unsafe { adapter.as_hal::<wgpu::hal::api::Dx12>() }?;
    // SAFETY: `GetDesc1` on a live DXGI adapter fills a plain struct and takes no ownership.
    let desc = unsafe { hal.raw_adapter().GetDesc1() }.ok()?;
    let l = desc.AdapterLuid;
    Some((u64::from(l.HighPart as u32) << 32) | u64::from(l.LowPart))
}

/// No LUID off Windows.
#[cfg(not(windows))]
pub(crate) fn of(_adapter: &wgpu::Adapter) -> Option<u64> {
    None
}
