//! [`resolve_program`]: the one absolute path a [`crate::ProcessTree`] runs, found once, so a
//! caller that validates a program (runs it for its version, say) and then spawns it runs the
//! same file both times.
//!
//! A program with a path separator is made absolute against the current directory, as std does;
//! on Windows a name without the `.exe` suffix gets it when that file exists (std's rule). A bare
//! name is searched the way std's `Command` searches it, with this process's `PATH`, and never in
//! the current directory: on Windows `CreateProcessW`'s own search (which looks in the current
//! directory first) is never used. Empty and relative `PATH` entries, which would name the
//! current directory, are skipped.
//!
//! - Unix: each `PATH` entry in order; the first regular file with an execute bit wins.
//! - Windows: std's order without the current directory: this executable's directory, the system
//!   directory, the Windows directory, then each `PATH` entry; a name with no `.` gets `.exe`.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

/// The absolute path `program` names (see the module docs); `NotFound` when a bare name is on no
/// search directory, `InvalidInput` for an empty name or one ending in a separator.
pub fn resolve_program(program: &Path) -> io::Result<PathBuf> {
    resolve_with(program, std::env::var_os("PATH").as_deref(), &os_dirs())
}

/// [`resolve_program`] with the `PATH` value and the directories searched before it given.
pub(crate) fn resolve_with(
    program: &Path,
    path_var: Option<&OsStr>,
    first: &[PathBuf],
) -> io::Result<PathBuf> {
    let s = program.as_os_str();
    if s.is_empty() || ends_with_separator(s) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("program path {program:?} has no file name"),
        ));
    }
    if has_separator(s) {
        let abs = std::path::absolute(program)?;
        if cfg!(windows) && !has_exe_suffix(s) {
            let with = append(&abs, ".exe");
            if runnable(&with) {
                return Ok(with);
            }
        }
        return Ok(abs);
    }
    let name = if cfg!(windows) && !s.as_encoded_bytes().contains(&b'.') {
        append(Path::new(s), ".exe")
    } else {
        program.to_path_buf()
    };
    let path_dirs = path_var.map(|p| std::env::split_paths(p).collect::<Vec<_>>());
    first
        .iter()
        .chain(path_dirs.iter().flatten())
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&name))
        .find(|c| runnable(c))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{program:?} is not on PATH"),
            )
        })
}

fn has_separator(s: &OsStr) -> bool {
    s.as_encoded_bytes()
        .iter()
        .any(|&b| b == b'/' || (cfg!(windows) && (b == b'\\' || b == b':')))
}

fn ends_with_separator(s: &OsStr) -> bool {
    s.as_encoded_bytes()
        .last()
        .is_some_and(|&b| b == b'/' || (cfg!(windows) && b == b'\\'))
}

fn has_exe_suffix(s: &OsStr) -> bool {
    let b = s.as_encoded_bytes();
    b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".exe")
}

fn append(p: &Path, suffix: &str) -> PathBuf {
    let mut s = OsString::from(p.as_os_str());
    s.push(suffix);
    PathBuf::from(s)
}

/// A regular file (Unix: with an execute bit).
fn runnable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        m.is_file()
    }
}

/// The directories std searches before `PATH`: none on Unix.
#[cfg(unix)]
fn os_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// The directories std searches before `PATH` (its "application path", the system and the
/// Windows directories).
#[cfg(windows)]
fn os_dirs() -> Vec<PathBuf> {
    use windows_sys::Win32::System::SystemInformation::{
        GetSystemDirectoryW, GetWindowsDirectoryW,
    };
    let mut dirs: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    // SAFETY: each call writes at most `len` u16s into the buffer it is given.
    let calls: [unsafe extern "system" fn(*mut u16, u32) -> u32; 2] =
        [GetSystemDirectoryW, GetWindowsDirectoryW];
    for call in calls {
        let mut buf = vec![0u16; 1024];
        // SAFETY: `buf` holds `buf.len()` u16s.
        let n = unsafe { call(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n > 0 && n < buf.len() {
            use std::os::windows::ffi::OsStringExt as _;
            dirs.push(PathBuf::from(OsString::from_wide(&buf[..n])));
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        p
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fin-resolve-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const NAME: &str = if cfg!(windows) {
        "fin-tool.exe"
    } else {
        "fin-tool"
    };

    /// A bare name is found on `PATH` in order, after the directories searched first; empty and
    /// relative entries are skipped; a missing name is `NotFound`.
    #[test]
    fn a_bare_name_is_searched_on_path_in_order() {
        let root = scratch("order");
        let (a, b, c) = (root.join("a"), root.join("b"), root.join("c"));
        for d in [&a, &b, &c] {
            std::fs::create_dir_all(d).unwrap();
        }
        let in_b = tool(&b, NAME);
        tool(&c, NAME);
        let path = std::env::join_paths([
            PathBuf::new(),
            PathBuf::from("."),
            a.clone(),
            b.clone(),
            c.clone(),
        ])
        .unwrap();
        assert_eq!(
            resolve_with(Path::new("fin-tool"), Some(&path), &[]).unwrap(),
            in_b
        );
        let first = tool(&a, NAME);
        assert_eq!(
            resolve_with(Path::new("fin-tool"), Some(&path), &[]).unwrap(),
            first
        );
        let in_c = c.join(NAME);
        assert_eq!(
            resolve_with(Path::new("fin-tool"), Some(&path), std::slice::from_ref(&c)).unwrap(),
            in_c,
            "the directories searched first come before PATH"
        );
        let e = resolve_with(Path::new("fin-missing"), Some(&path), &[]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        let e = resolve_with(Path::new("fin-tool"), None, &[]).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A path with a separator is made absolute and not searched; an empty name or a trailing
    /// separator is refused.
    #[test]
    fn a_path_is_made_absolute_not_searched() {
        let root = scratch("abs");
        let exe = tool(&root, NAME);
        assert_eq!(resolve_with(&exe, None, &[]).unwrap(), exe);
        let rel = Path::new("some").join("rel").join(NAME);
        assert_eq!(
            resolve_with(&rel, None, &[]).unwrap(),
            std::env::current_dir().unwrap().join(&rel)
        );
        for bad in ["", "dir/"] {
            let e = resolve_with(Path::new(bad), None, &[]).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A file without an execute bit is not a program (Unix).
    #[cfg(unix)]
    #[test]
    fn a_file_without_an_execute_bit_is_skipped() {
        let root = scratch("mode");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join(NAME), b"").unwrap();
        let good = tool(&b, NAME);
        let path = std::env::join_paths([&a, &b]).unwrap();
        assert_eq!(
            resolve_with(Path::new(NAME), Some(&path), &[]).unwrap(),
            good
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Windows: a bare name without a `.` gets `.exe`; a path gets it only when that file exists.
    #[cfg(windows)]
    #[test]
    fn exe_is_appended_as_std_does() {
        let root = scratch("exe");
        let exe = tool(&root, "fin-tool.exe");
        let path = std::env::join_paths([&root]).unwrap();
        assert_eq!(
            resolve_with(Path::new("fin-tool"), Some(&path), &[]).unwrap(),
            exe
        );
        assert_eq!(
            resolve_with(&root.join("fin-tool"), None, &[]).unwrap(),
            exe
        );
        let other = root.join("other");
        assert_eq!(resolve_with(&other, None, &[]).unwrap(), other);
        let _ = std::fs::remove_dir_all(&root);
    }
}
