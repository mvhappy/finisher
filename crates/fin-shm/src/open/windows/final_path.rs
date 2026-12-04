//! A handle's final path (`GetFinalPathNameByHandleW`), verbatim with its drive letter
//! (`\\?\C:\…`), which every check here compares with the walked path (`spelling.rs`).
//!
//! A contained worker on GitHub's Windows runner (Server 2025) opened its job directory but was
//! refused both queries that name the volume by its drive letter, normalised and as opened
//! (#870); a Windows 11 PC answers them. What the two share is the step that asks the mount
//! manager for the volume's DOS name. So a refused query (`ERROR_ACCESS_DENIED`, nothing else)
//! is asked next with the NT volume name (`\Device\HarddiskVolume3\…`), normalised and then as
//! opened, and the device is mapped back to its drive letter through the drive letters' own
//! object-manager links (`QueryDosDeviceW`, no mount manager):
//!
//! - the remainder after the volume is the same string in both forms, so the spelling and link
//!   checks are unchanged; the opened name is the one after Windows followed any reparse point on
//!   the way, spelled as on disk (measured on Windows 11), taken at the open;
//! - exactly one drive letter must link to the device itself (`\Device\<name>`, nothing below
//!   it: a raw target naming a folder inside a volume never counts); a device with no letter (a
//!   volume mounted in a folder) is `Link`: the open went off the walked volume, unless a
//!   letter's lookup failed, whose failure then stands; a `subst` letter's target is a DOS path
//!   (`\??\…`), never a device, so it never matches;
//! - inside an AppContainer that lookup is refused too (Windows 11): then the letter learned
//!   from the job directory stands (`learned.rs`), which `anchor::record` teaches from the path
//!   the host handed it ([`final_path_learning`]);
//! - when every query is refused, the error names each step and what it answered, with the
//!   volume-relative name and the drive letters' lookup, so one run tells the mount manager, a
//!   filter on the name query and a refused drive-letter lookup apart. The last refusal's cause
//!   stays (`anchor::by_full_path` keys on it).

use std::io;
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_NAME_NORMALIZED, FILE_NAME_OPENED, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetFinalPathNameByHandleW, GetLogicalDrives, OPEN_EXISTING,
    QueryDosDeviceW, VOLUME_NAME_DOS, VOLUME_NAME_GUID, VOLUME_NAME_NONE, VOLUME_NAME_NT,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

use super::{last_error, learned};
use crate::checks::{Fail, Reason};
use crate::hooks::DenyFinalPath;

/// The queries in order, each asked only when the one before was refused.
const STEPS: [(&str, u32); 4] = [
    ("normalised/DOS", FILE_NAME_NORMALIZED | VOLUME_NAME_DOS),
    ("opened/DOS", FILE_NAME_OPENED | VOLUME_NAME_DOS),
    ("normalised/NT", FILE_NAME_NORMALIZED | VOLUME_NAME_NT),
    ("opened/NT", FILE_NAME_OPENED | VOLUME_NAME_NT),
];

/// The handle's final path, verbatim with its drive letter (see the module docs).
pub(super) fn final_path(h: &impl AsRawHandle) -> Result<Vec<u16>, Fail> {
    final_path_with(h, None)
}

/// [`final_path`] of the job directory `full` (`\\?\C:\…`, the path the host handed and the
/// handle was opened by): where its drive letter's device can be learned only from it
/// (`learned.rs`), it is, if the handle's NT path is `full` but for the volume part and case.
pub(super) fn final_path_learning(h: &impl AsRawHandle, full: &[u16]) -> Result<Vec<u16>, Fail> {
    final_path_with(h, Some(full))
}

fn final_path_with(h: &impl AsRawHandle, full: Option<&[u16]>) -> Result<Vec<u16>, Fail> {
    let mut said: Vec<String> = Vec::new();
    let mut refused = None;
    for (label, flags) in STEPS {
        match query(h, flags) {
            Ok(p) if flags & VOLUME_NAME_NT == 0 => return Ok(p),
            Ok(nt) => {
                said.push(format!("{label}: ok {}", lossy(&nt)));
                return to_dos(h, &nt, full).map_err(|f| with_steps(&said, f));
            }
            Err(f) if denied(&f) => {
                said.push(format!("{label}: {}", f.message));
                refused = Some(f);
            }
            Err(f) if said.is_empty() => return Err(f),
            Err(f) => {
                said.push(format!("{label}: {}", f.message));
                return Err(Fail {
                    message: said.join("; "),
                    ..f
                });
            }
        }
    }
    said.push(answer(
        "opened/GUID",
        query(h, FILE_NAME_OPENED | VOLUME_NAME_GUID),
    ));
    said.push(answer(
        "opened/NONE",
        query(h, FILE_NAME_OPENED | VOLUME_NAME_NONE),
    ));
    said.push(match drive_devices() {
        Ok((d, None)) => format!("drives: {}", shown(&d)),
        Ok((d, Some(f))) => format!("drives: {}, one refused: {}", shown(&d), f.message),
        Err(f) => format!("drives: {}", f.message),
    });
    let last = refused.expect("every step was refused");
    Err(Fail {
        message: said.join("; "),
        ..last
    })
}

fn answer(label: &str, r: Result<Vec<u16>, Fail>) -> String {
    match r {
        Ok(p) => format!("{label}: ok {}", lossy(&p)),
        Err(f) => format!("{label}: {}", f.message),
    }
}

fn with_steps(said: &[String], f: Fail) -> Fail {
    Fail {
        message: format!("{}; {}", said.join("; "), f.message),
        ..f
    }
}

fn denied(f: &Fail) -> bool {
    f.cause
        .as_ref()
        .is_some_and(|e| e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32))
}

/// Whether a test refuses the query `flags` (`hooks::deny_final_path`).
fn refused_by_test(flags: u32) -> bool {
    let volume = flags & (VOLUME_NAME_GUID | VOLUME_NAME_NT | VOLUME_NAME_NONE);
    match crate::hooks::final_path_denial() {
        DenyFinalPath::Nothing => false,
        DenyFinalPath::Normalized => flags == FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        DenyFinalPath::DosVolume => volume == VOLUME_NAME_DOS || volume == VOLUME_NAME_GUID,
        DenyFinalPath::AllButOpenedNt => flags != FILE_NAME_OPENED | VOLUME_NAME_NT,
        DenyFinalPath::All => true,
    }
}

fn query(h: &impl AsRawHandle, flags: u32) -> Result<Vec<u16>, Fail> {
    if refused_by_test(flags) {
        return Err(Fail::io(io::Error::from_raw_os_error(
            ERROR_ACCESS_DENIED as i32,
        )));
    }
    let mut buf = vec![0u16; 512];
    loop {
        // SAFETY: a valid handle and a buffer of `buf.len()` u16s.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                h.as_raw_handle() as HANDLE,
                buf.as_mut_ptr(),
                buf.len() as u32,
                flags,
            )
        };
        if n == 0 {
            return Err(last_error());
        }
        if (n as usize) < buf.len() {
            buf.truncate(n as usize);
            return Ok(buf);
        }
        buf.resize(n as usize + 1, 0);
    }
}

/// The NT path `nt` of `h` with its drive letter: by the drive letters' own links
/// (`dos_from_nt`); where that lookup is refused, by a letter learned (`learned.rs`), or one
/// `full` teaches. A letter whose lookup failed might have named the device: with no letter
/// found, that failure stands (its cause too), not `Link`. A letter found is a true name of the
/// device even if another one went unanswered; one unanswered could only name it too, which the
/// walked path's own letter then fails to match.
fn to_dos(h: &impl AsRawHandle, nt: &[u16], full: Option<&[u16]>) -> Result<Vec<u16>, Fail> {
    let asked = match drive_devices() {
        Ok((drives, failed)) => match (dos_from_nt(nt, &drives), failed) {
            (Ok(p), _) => return Ok(p),
            (Err((Reason::Link, _)), Some(f)) => Fail {
                message: format!("no drive letter that answered: {}", f.message),
                ..f
            },
            (Err((reason, m)), _) => return Err(Fail::new(reason, m)),
        },
        Err(f) => f,
    };
    let asked = Fail {
        message: format!("QueryDosDevice: {}", asked.message),
        ..asked
    };
    let Some(at) = device_len(nt).filter(|_| denied(&asked)) else {
        return Err(asked);
    };
    let (device, rest) = nt.split_at(at);
    let serial = super::info(h)?.id.0;
    let with_letter = |letter: u8| {
        let mut out: Vec<u16> = r"\\?\".encode_utf16().collect();
        out.extend([u16::from(letter), u16::from(b':')]);
        out.extend_from_slice(rest);
        out
    };
    match learned::letter_of(device, serial) {
        Ok(Some(letter)) => return Ok(with_letter(letter)),
        Ok(None) => {}
        Err(m) => return Err(Fail::new(Reason::Changed, m)),
    }
    let Some(full) = full else {
        return Err(Fail {
            message: format!(
                "{}; no drive letter was learned for `{}`",
                asked.message,
                lossy(device)
            ),
            ..asked
        });
    };
    match drive_and_rest(full) {
        Some((letter, frest)) if fold(frest) == fold(rest) => {
            let letter = letter.to_ascii_uppercase();
            let system = system_volume().map_err(|m| {
                Fail::new(
                    Reason::Io,
                    format!(
                        "the system directory, which vouches for {}: {m}",
                        char::from(letter)
                    ),
                )
            })?;
            learned::vouch(letter, device, serial, &system)
                .map_err(|m| Fail::new(Reason::Link, m))?;
            learned::learn(letter, device, serial).map_err(|m| Fail::new(Reason::Io, m))?;
            Ok(with_letter(letter))
        }
        _ => Err(Fail::new(
            Reason::Link,
            format!(
                "the job directory's NT path `{}` is not the path it was opened by (a link above \
                 it, or a short name), and its drive letter's device is not known otherwise ({})",
                lossy(nt),
                asked.message
            ),
        )),
    }
}

/// The system directory's drive letter, device and volume serial (`learned.rs`): a folder only
/// an administrator moves, which every AppContainer may read (`ALL APPLICATION PACKAGES`).
fn system_volume() -> Result<learned::Entry, String> {
    let mut buf = vec![0u16; 260];
    // SAFETY: a buffer of `buf.len()` u16s.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(format!(
            "GetSystemDirectoryW: {}",
            io::Error::last_os_error()
        ));
    }
    buf.truncate(n);
    let letter = u8::try_from(buf[0])
        .ok()
        .filter(|l| l.is_ascii_alphabetic() && buf.get(1) == Some(&u16::from(b':')))
        .ok_or_else(|| format!("`{}` names no drive letter", lossy(&buf)))?;
    let mut full: Vec<u16> = r"\\?\".encode_utf16().collect();
    full.extend_from_slice(&buf);
    let h = super::create_file(
        &full,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS,
    )
    .map_err(|f| f.message)?;
    let nt = query(&h, FILE_NAME_NORMALIZED | VOLUME_NAME_NT)
        .or_else(|_| query(&h, FILE_NAME_OPENED | VOLUME_NAME_NT))
        .map_err(|f| f.message)?;
    let at = device_len(&nt).ok_or_else(|| format!("`{}` names no device", lossy(&nt)))?;
    Ok(learned::Entry {
        letter: letter.to_ascii_uppercase(),
        device: nt[..at].to_vec(),
        serial: super::info(&h).map_err(|f| f.message)?.id.0,
    })
}

/// `\\?\C:\<rest>` as `C` and `\<rest>`.
fn drive_and_rest(full: &[u16]) -> Option<(u8, &[u16])> {
    let head: Vec<u16> = r"\\?\".encode_utf16().collect();
    let letter = u8::try_from(*full.get(4)?).ok()?;
    let ok = full.starts_with(&head)
        && letter.is_ascii_alphabetic()
        && full.get(5) == Some(&u16::from(b':'))
        && full.get(6).is_none_or(|c| *c == u16::from(b'\\'));
    ok.then(|| (letter, &full[6..]))
}

fn fold(w: &[u16]) -> String {
    String::from_utf16_lossy(w).to_lowercase()
}

/// Every drive letter with the volume device it links to (the first target `QueryDosDeviceW`
/// gives, the one in force), where that is one (`\Device\<name>`, nothing below it), and the
/// last lookup that failed. Refused when no letter answers and one was refused.
fn drive_devices() -> Result<(Drives, Option<Fail>), Fail> {
    if crate::hooks::denies_dos_device_query() {
        return Err(Fail::io(io::Error::from_raw_os_error(
            ERROR_ACCESS_DENIED as i32,
        )));
    }
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(last_error());
    }
    let mut out = Vec::new();
    let mut failed = None;
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = b'A' + i;
        match dos_device(letter) {
            Ok(Some(dev)) => out.push((letter, dev)),
            Ok(None) => {}
            Err(f) => failed = Some(f),
        }
    }
    match failed {
        Some(f) if out.is_empty() => Err(f),
        failed => Ok((out, failed)),
    }
}

/// The device the drive letter `letter` links to, if it is one.
fn dos_device(letter: u8) -> Result<Option<Vec<u16>>, Fail> {
    let name = [u16::from(letter), u16::from(b':'), 0];
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: a NUL-terminated name and a buffer of `buf.len()` u16s.
        let n = unsafe { QueryDosDeviceW(name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if n == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_INSUFFICIENT_BUFFER as i32) && buf.len() < 32_768 {
                buf.resize(buf.len() * 2, 0);
                continue;
            }
            return Err(Fail::io(e));
        }
        let first = buf[..n as usize].split(|c| *c == 0).next().unwrap_or(&[]);
        return Ok(is_device(first).then(|| first.to_vec()));
    }
}

/// Drive letters with their volume devices.
type Drives = Vec<(u8, Vec<u16>)>;

const DEVICE: &str = r"\Device\";

/// The length of `p`'s device part, `\Device\<name>`, if it starts with one.
fn device_len(p: &[u16]) -> Option<usize> {
    let d: Vec<u16> = DEVICE.encode_utf16().collect();
    if p.len() <= d.len() || !eq_ascii_fold(&p[..d.len()], &d) {
        return None;
    }
    let name = p[d.len()..].iter().position(|c| *c == u16::from(b'\\'));
    match name {
        Some(0) => None,
        Some(n) => Some(d.len() + n),
        None => Some(p.len()),
    }
}

/// Whether `p` is a volume device, `\Device\<name>` and nothing below it: a raw target with a
/// folder below the device (`DefineDosDeviceW(DDD_RAW_TARGET_PATH)`) is not one, so no letter
/// stands for a folder inside a volume.
fn is_device(p: &[u16]) -> bool {
    device_len(p) == Some(p.len())
}

pub(super) fn eq_ascii_fold(a: &[u16], b: &[u16]) -> bool {
    let fold = |c: u16| match u8::try_from(c) {
        Ok(c) => u16::from(c.to_ascii_lowercase()),
        Err(_) => c,
    };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| fold(*x) == fold(*y))
}

fn lossy(w: &[u16]) -> String {
    String::from_utf16_lossy(w)
}

fn shown(drives: &[(u8, Vec<u16>)]) -> String {
    let all: Vec<String> = drives
        .iter()
        .map(|(l, d)| format!("{}:={}", char::from(*l), lossy(d)))
        .collect();
    if all.is_empty() {
        "none".into()
    } else {
        all.join(",")
    }
}

/// `nt` (`\Device\HarddiskVolume3\…`) as `\\?\C:\…`: the one drive letter in `drives` whose
/// device is exactly `nt`'s device part (`\Device\<name>`), compared without ASCII case.
fn dos_from_nt(nt: &[u16], drives: &[(u8, Vec<u16>)]) -> Result<Vec<u16>, (Reason, String)> {
    let Some(at) = device_len(nt) else {
        return Err((
            Reason::Io,
            format!("the final path `{}` names no device", lossy(nt)),
        ));
    };
    let dev = &nt[..at];
    let hits: Vec<&(u8, Vec<u16>)> = drives
        .iter()
        .filter(|(_, d)| eq_ascii_fold(d, dev))
        .collect();
    match hits.as_slice() {
        [(letter, _)] => {
            let mut out: Vec<u16> = r"\\?\".encode_utf16().collect();
            out.extend([u16::from(*letter), u16::from(b':')]);
            out.extend_from_slice(&nt[at..]);
            Ok(out)
        }
        [] => Err((
            Reason::Link,
            format!(
                "the final path `{}` is on a device no drive letter names",
                lossy(nt)
            ),
        )),
        many => Err((
            Reason::Io,
            format!(
                "drive letters {} all name the device of `{}`",
                many.iter()
                    .map(|(l, _)| format!("{}:", char::from(*l)))
                    .collect::<Vec<_>>()
                    .join(", "),
                lossy(nt)
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn drives(list: &[(u8, &str)]) -> Vec<(u8, Vec<u16>)> {
        list.iter().map(|(l, d)| (*l, w(d))).collect()
    }

    fn dos(nt: &str, list: &[(u8, &str)]) -> Result<String, Reason> {
        dos_from_nt(&w(nt), &drives(list))
            .map(|p| String::from_utf16_lossy(&p))
            .map_err(|(r, _)| r)
    }

    #[test]
    fn the_one_drive_letter_of_the_device_replaces_it() {
        let c = [
            (b'C', r"\Device\HarddiskVolume3"),
            (b'D', r"\Device\HarddiskVolume4"),
        ];
        assert_eq!(
            dos(r"\Device\HarddiskVolume3\Users\a\jobs\j", &c),
            Ok(r"\\?\C:\Users\a\jobs\j".into())
        );
        assert_eq!(dos(r"\Device\HarddiskVolume4\", &c), Ok(r"\\?\D:\".into()));
        assert_eq!(
            dos(r"\device\harddiskvolume3\X", &c),
            Ok(r"\\?\C:\X".into())
        );
    }

    #[test]
    fn a_device_matches_only_as_whole_components() {
        let c = [(b'C', r"\Device\HarddiskVolume3")];
        assert_eq!(dos(r"\Device\HarddiskVolume30\x", &c), Err(Reason::Link));
        assert_eq!(dos(r"\Device\HarddiskVolume\x", &c), Err(Reason::Link));
    }

    #[test]
    fn no_letter_is_link_and_two_letters_are_refused() {
        let c = [(b'C', r"\Device\HarddiskVolume3")];
        assert_eq!(dos(r"\Device\Mup\srv\share\x", &c), Err(Reason::Link));
        let two = [
            (b'C', r"\Device\HarddiskVolume3"),
            (b'E', r"\Device\HarddiskVolume3"),
        ];
        assert_eq!(dos(r"\Device\HarddiskVolume3\x", &two), Err(Reason::Io));
    }

    #[test]
    fn only_device_targets_count() {
        assert!(is_device(&w(r"\Device\HarddiskVolume3")));
        assert!(is_device(&w(r"\DEVICE\Mup")));
        assert!(!is_device(&w(r"\??\C:\subst\target")));
        assert!(!is_device(&w(r"\Device\")));
        assert!(!is_device(&w(r"\Device\\x")));
        // A raw target with a folder below the device stands for no volume.
        assert!(!is_device(&w(r"\Device\HarddiskVolume3\some\dir")));
    }

    #[test]
    fn the_system_volume_is_a_lettered_device() {
        let e = system_volume().unwrap();
        assert!(e.letter.is_ascii_uppercase(), "{e:?}");
        assert!(is_device(&e.device), "{e:?}");
    }

    #[test]
    fn a_verbatim_drive_path_splits_into_letter_and_rest() {
        let full = w(r"\\?\c:\Users\a\jobs\j");
        let (letter, rest) = drive_and_rest(&full).unwrap();
        assert_eq!(
            (letter, String::from_utf16_lossy(rest)),
            (b'c', r"\Users\a\jobs\j".into())
        );
        assert!(drive_and_rest(&w(r"\\?\UNC\srv\share\x")).is_none());
        assert!(drive_and_rest(&w(r"C:\x")).is_none());
        assert!(drive_and_rest(&w(r"\\?\C:x")).is_none());
    }

    #[test]
    fn a_letter_for_a_folder_inside_a_volume_never_matches() {
        let raw = [(b'X', r"\Device\HarddiskVolume3\some\dir")];
        assert_eq!(
            dos(r"\Device\HarddiskVolume3\some\dir\jobs\j", &raw),
            Err(Reason::Link)
        );
        assert_eq!(dos(r"\Device", &raw), Err(Reason::Io));
    }
}
