//! Drive letters learned from job directories (#870). Inside an AppContainer the drive
//! letters' own links are refused too (`QueryDosDeviceW`: `ERROR_ACCESS_DENIED`, measured on
//! Windows 11), so where the DOS volume name is refused as well, the NT final path's device
//! cannot be asked for its letter. `anchor::record` teaches it instead: it opened the job
//! directory the host handed it, `\\?\C:\<rest>`, and when that handle's NT path is
//! `\Device\X\<rest>` (the same remainder, without case) the open went nowhere else, so
//! `C:` is `\Device\X`. Only `record` learns, from a path the host gave; nothing a worker asks
//! for teaches anything.
//!
//! An equal remainder alone does not prove the volume: a junction made by the host above the
//! job directory to the same folders on another volume (`C:\jobs` → `D:\jobs`) gives one. So a
//! witness vouches first ([`vouch`]): the system directory (`GetSystemDirectoryW`), which only
//! an administrator moves and every AppContainer may read, names its letter's device and serial.
//! The system letter is learned only as that device and serial, and no other letter as it. That
//! covers the common case (server data on the system volume) and any redirect into or out of
//! it. What it leaves: between two other volumes, a host-made link with an identical remainder
//! still teaches its target; the container cannot make such a link, the walk before #870
//! followed the host's links too (`canonicalize`), and opens through the letter elsewhere then
//! reach the real device, which maps to no letter, and fail closed.
//!
//! A mapping fails closed: a handle maps only when its device is one learned, and its volume
//! serial the one learned with it (a device name reused by another volume is `Changed`). A
//! letter reassigned or a volume remounted later sends opens through the letter to another
//! device, which maps to no letter or another one, and the walked path then does not match.
//! The map is one-to-one: a second device for a letter, or a second letter for a device, is
//! refused (that job directory fails), and what was learned first stands until the worker
//! restarts.
//!
//! The map is process-wide; while a test refuses the drive letters' lookup on its thread
//! (`hooks::deny_dos_device_query`) that thread has its own, so parallel tests share nothing.

use std::cell::RefCell;
use std::sync::Mutex;

/// A drive letter, the device it was learned to be and that volume's serial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) letter: u8,
    pub(super) device: Vec<u16>,
    pub(super) serial: u64,
}

static GLOBAL: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

thread_local! { static HERE: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) }; }

fn with<R>(f: impl FnOnce(&mut Vec<Entry>) -> R) -> R {
    if crate::hooks::denies_dos_device_query() {
        HERE.with(|m| f(&mut m.borrow_mut()))
    } else {
        f(&mut GLOBAL.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// The letter learned for `device`: `Ok(None)` when none is; `Err` when the volume behind it is
/// not the one learned (`serial`).
pub(super) fn letter_of(device: &[u16], serial: u64) -> Result<Option<u8>, String> {
    with(|m| find_in(m, device, serial))
}

/// Learns `letter` as `device` with the volume serial `serial`.
pub(super) fn learn(letter: u8, device: &[u16], serial: u64) -> Result<(), String> {
    with(|m| learn_in(m, letter, device, serial))
}

/// Whether `system` (the system directory's letter, device and serial) lets `letter` be learned
/// as `device` with `serial`: the system letter only as the system volume, no other letter as
/// it.
pub(super) fn vouch(letter: u8, device: &[u16], serial: u64, system: &Entry) -> Result<(), String> {
    let is_system = same_device(device, &system.device) && serial == system.serial;
    let shown = || String::from_utf16_lossy(device);
    match (letter.eq_ignore_ascii_case(&system.letter), is_system) {
        (true, true) | (false, false) => Ok(()),
        (true, false) => Err(format!(
            "{}: is the system volume `{}`, but the job directory is on `{}`: a link above it \
             leads to another volume",
            char::from(system.letter),
            String::from_utf16_lossy(&system.device),
            shown()
        )),
        (false, true) => Err(format!(
            "the job directory under {}: is on the system volume `{}` ({}:): a link above it \
             leads there",
            char::from(letter),
            shown(),
            char::from(system.letter)
        )),
    }
}

fn same_device(a: &[u16], b: &[u16]) -> bool {
    super::final_path::eq_ascii_fold(a, b)
}

fn find_in(map: &[Entry], device: &[u16], serial: u64) -> Result<Option<u8>, String> {
    match map.iter().find(|e| same_device(&e.device, device)) {
        None => Ok(None),
        Some(e) if e.serial == serial => Ok(Some(e.letter)),
        Some(e) => Err(format!(
            "the volume behind `{}` is not the one learned for {}: (serial {:08x}, now {serial:08x})",
            String::from_utf16_lossy(device),
            char::from(e.letter),
            e.serial
        )),
    }
}

fn learn_in(map: &mut Vec<Entry>, letter: u8, device: &[u16], serial: u64) -> Result<(), String> {
    let letter = letter.to_ascii_uppercase();
    let by_letter = map.iter().find(|e| e.letter == letter);
    let by_device = map.iter().find(|e| same_device(&e.device, device));
    let conflict = |e: &Entry| {
        format!(
            "{}: was learned as `{}` (serial {:08x}), now `{}` (serial {serial:08x}) is seen as {}: \
             refused; the first stands until this worker restarts",
            char::from(e.letter),
            String::from_utf16_lossy(&e.device),
            e.serial,
            String::from_utf16_lossy(device),
            char::from(letter)
        )
    };
    match (by_letter, by_device) {
        (None, None) => {
            map.push(Entry {
                letter,
                device: device.to_vec(),
                serial,
            });
            Ok(())
        }
        (Some(e), _) if same_device(&e.device, device) && e.serial == serial => Ok(()),
        (Some(e), _) | (None, Some(e)) => Err(conflict(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn a_pair_is_learned_once_and_found_by_device_and_serial() {
        let mut m = Vec::new();
        let v3 = w(r"\Device\HarddiskVolume3");
        learn_in(&mut m, b'c', &v3, 7).unwrap();
        learn_in(&mut m, b'C', &w(r"\device\harddiskvolume3"), 7).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(find_in(&m, &v3, 7), Ok(Some(b'C')));
        assert_eq!(
            find_in(&m, &w(r"\DEVICE\HARDDISKVOLUME3"), 7),
            Ok(Some(b'C'))
        );
        assert_eq!(find_in(&m, &w(r"\Device\HarddiskVolume30"), 7), Ok(None));
        assert!(
            find_in(&m, &v3, 8).is_err(),
            "another volume under the name"
        );
    }

    #[test]
    fn the_system_directory_vouches_for_its_letter_only() {
        let sys = Entry {
            letter: b'C',
            device: w(r"\Device\HarddiskVolume3"),
            serial: 7,
        };
        let (v3, v4) = (w(r"\Device\HarddiskVolume3"), w(r"\Device\HarddiskVolume4"));
        assert_eq!(vouch(b'C', &v3, 7, &sys), Ok(()));
        assert_eq!(vouch(b'c', &w(r"\device\harddiskvolume3"), 7, &sys), Ok(()));
        assert_eq!(vouch(b'D', &v4, 9, &sys), Ok(()));
        // `C:\jobs` a junction to `D:\jobs`: the system letter on another volume.
        assert!(vouch(b'C', &v4, 9, &sys).is_err());
        // The same volume name under another serial.
        assert!(vouch(b'C', &v3, 8, &sys).is_err());
        // `D:\jobs` a junction to `C:\jobs`: another letter on the system volume.
        assert!(vouch(b'D', &v3, 7, &sys).is_err());
    }

    #[test]
    fn the_map_stays_one_to_one() {
        let mut m = Vec::new();
        let v3 = w(r"\Device\HarddiskVolume3");
        learn_in(&mut m, b'C', &v3, 7).unwrap();
        assert!(learn_in(&mut m, b'C', &w(r"\Device\HarddiskVolume4"), 9).is_err());
        assert!(learn_in(&mut m, b'D', &v3, 7).is_err());
        assert!(learn_in(&mut m, b'C', &v3, 8).is_err());
        assert_eq!(m.len(), 1);
    }
}
