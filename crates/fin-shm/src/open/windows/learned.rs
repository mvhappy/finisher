//! Drive letters learned from job directories (#870). Inside an AppContainer the drive
//! letters' own links are refused too (`QueryDosDeviceW`: `ERROR_ACCESS_DENIED`, measured on
//! Windows 11), so where the DOS volume name is refused as well, the NT final path's device
//! cannot be asked for its letter. `anchor::record` teaches it instead: it opened the job
//! directory the host handed it, `\\?\C:\<rest>`, and when that handle's NT path is
//! `\Device\X\<rest>` (the same remainder, without case) the open went nowhere else, so
//! `C:` is `\Device\X`. Only `record` learns, from a path the host gave; nothing a worker asks
//! for teaches anything.
//!
//! A mapping fails closed: a handle maps only when its device is one learned, and its volume
//! serial the one learned with it (a device name reused by another volume is `Changed`). A
//! letter reassigned or a volume remounted later sends opens through the letter to another
//! device, which maps to no letter or another one, and the walked path then does not match.
//! The map is one-to-one: a second device for a letter, or a second letter for a device, is
//! refused, and that letter stays unusable in this worker until it restarts.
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
             either stays unusable in this worker until it restarts",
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
