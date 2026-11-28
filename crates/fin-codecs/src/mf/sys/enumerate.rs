//! Finding MFTs (`MFTEnumEx`, or `MFTEnum2` with `MFT_ENUM_ADAPTER_LUID` to keep only the
//! hardware MFTs of one adapter, arch §27.3), with what classifies each (plan 6B-1 Decision
//! 3): hardware or not, the PCI vendor its `MFT_ENUM_HARDWARE_VENDOR_ID_Attribute` names, its
//! CLSID, async or sync. The friendly name is never read (never recorded either, spec §15).

use std::ffi::c_void;

use windows::Win32::Media::MediaFoundation::{
    IMFActivate, MF_TRANSFORM_FLAGS_Attribute, MFMediaType_Video, MFT_ENUM_ADAPTER_LUID,
    MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_LOCALMFT,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT, MFT_ENUM_HARDWARE_VENDOR_ID_Attribute,
    MFT_REGISTER_TYPE_INFO, MFT_TRANSFORM_CLSID_Attribute,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, PWSTR};

use super::com::{Hr, Mfplat};

/// Which side of the MFT the subtype is on: a decoder's input, an encoder's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Input,
    Output,
}

/// One MFT found.
pub(crate) struct Found {
    pub(crate) activate: IMFActivate,
    pub(crate) hardware: bool,
    /// The PCI vendor a hardware MFT names (`VEN_xxxx`), `None` when it names none.
    pub(crate) vendor: Option<u32>,
    pub(crate) clsid: Option<GUID>,
    /// A packaged (Store) MFT's package family name.
    pub(crate) package: Option<String>,
}

/// The attribute the MFT registry gives a packaged (Store) MFT: its package family name
/// (`Microsoft.HEVCVideoExtension_8wekyb3d8bbwe`). Not in the SDK headers; read from the
/// activation objects of Windows 11 build 26300.
const PACKAGE_FAMILY: GUID = GUID::from_u128(0x9d8b61a8_6bc8_4bff_b31f_3a31060afa3d);

/// `VEN_1002` → 0x1002.
pub(crate) fn vendor_of(s: &str) -> Option<u32> {
    let hex = s.trim().strip_prefix("VEN_")?;
    u32::from_str_radix(hex.get(..4)?, 16).ok()
}

fn string(a: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut p, mut n) = (PWSTR::null(), 0u32);
    // SAFETY: valid out-pointers; the string is ours to free with `CoTaskMemFree`.
    unsafe { a.GetAllocatedString(key, &mut p, &mut n) }.ok()?;
    // SAFETY: a NUL-terminated wide string the call allocated.
    let s = unsafe { p.to_string() }.ok();
    // SAFETY: allocated by the call above.
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

fn found(activate: IMFActivate) -> Found {
    // SAFETY: attribute reads on a live activation object.
    let flags = unsafe { activate.GetUINT32(&MF_TRANSFORM_FLAGS_Attribute) }.unwrap_or(0);
    // SAFETY: as above.
    let clsid = unsafe { activate.GetGUID(&MFT_TRANSFORM_CLSID_Attribute) }.ok();
    let vendor = string(&activate, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute)
        .as_deref()
        .and_then(vendor_of);
    let package = string(&activate, &PACKAGE_FAMILY);
    Found {
        hardware: flags & MFT_ENUM_FLAG_HARDWARE.0 as u32 != 0,
        vendor,
        clsid,
        package,
        activate,
    }
}

/// The MFTs of `category` taking (`Side::Input`) or making (`Side::Output`) video of
/// `subtype`, best first (`MFT_ENUM_FLAG_SORTANDFILTER`): hardware ones when `hardware`
/// (only those of the adapter `luid` names, when it names one), software ones (sync, async and
/// process-local) when `software`.
pub(crate) fn enumerate(
    mf: &Mfplat,
    category: &GUID,
    subtype: &GUID,
    side: Side,
    hardware: bool,
    software: bool,
    luid: Option<u64>,
) -> Result<Vec<Found>, Hr> {
    let mut flags = MFT_ENUM_FLAG_SORTANDFILTER.0;
    if hardware {
        flags |= MFT_ENUM_FLAG_HARDWARE.0;
    }
    if software {
        flags |= MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_ASYNCMFT.0 | MFT_ENUM_FLAG_LOCALMFT.0;
    }
    with_flags(mf, category, subtype, side, flags, luid)
}

/// The hardware MFTs of `category` making or taking `subtype` on the adapter `luid` names,
/// unsorted and unfiltered, asynchronous ones asked for by name: Microsoft's AVC DX12 encoder,
/// which 6E Task 33 opens, is listed only so (measured on Windows 11 build 26300 with an AMD
/// adapter: `SORTANDFILTER` or `HARDWARE` alone leave it out).
pub(crate) fn all_hardware(
    mf: &Mfplat,
    category: &GUID,
    subtype: &GUID,
    side: Side,
    luid: Option<u64>,
) -> Result<Vec<Found>, Hr> {
    let flags = MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_ASYNCMFT.0;
    with_flags(mf, category, subtype, side, flags, luid)
}

fn with_flags(
    mf: &Mfplat,
    category: &GUID,
    subtype: &GUID,
    side: Side,
    flags: i32,
    luid: Option<u64>,
) -> Result<Vec<Found>, Hr> {
    let hardware = flags & MFT_ENUM_FLAG_HARDWARE.0 != 0;
    let ty = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: *subtype,
    };
    let (input, output) = match side {
        Side::Input => (&ty as *const _, std::ptr::null()),
        Side::Output => (std::ptr::null(), &ty as *const _),
    };
    let (mut list, mut n) = (std::ptr::null_mut(), 0u32);
    let hr = match luid.filter(|_| hardware) {
        Some(l) => {
            let attrs = mf.attributes(1)?;
            // SAFETY: a fresh attribute store.
            unsafe { attrs.SetUINT64(&MFT_ENUM_ADAPTER_LUID, l) }.map_err(|e| e.code().0)?;
            // SAFETY: valid type info and out-pointers; `attrs` lives through the call.
            unsafe {
                (mf.enum2)(
                    *category,
                    flags as u32,
                    input,
                    output,
                    windows::core::Interface::as_raw(&attrs),
                    &mut list,
                    &mut n,
                )
            }
        }
        // SAFETY: valid type info and out-pointers.
        None => unsafe { (mf.enum_ex)(*category, flags as u32, input, output, &mut list, &mut n) },
    };
    Ok(mf.activates(hr, list, n)?.into_iter().map(found).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_ids_parse() {
        assert_eq!(vendor_of("VEN_1002"), Some(0x1002));
        assert_eq!(vendor_of("VEN_10DE&DEV_2204"), Some(0x10de));
        assert_eq!(vendor_of("1002"), None);
        assert_eq!(vendor_of("VEN_"), None);
    }
}
