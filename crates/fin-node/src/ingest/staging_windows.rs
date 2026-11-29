//! The staging file's Windows side (`staging.rs`): owner-only DACLs from creation
//! (fin-registry's `private`), a reparse point at the session folder or `data` refused.
// The session folder in the server's private data, checked by path and handle; never a library path.
#![allow(clippy::disallowed_methods)]

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use fin_registry::private::{self, Kind};

use super::{DATA, OpenErr};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// `Ok` when `path` is a plain folder (`folder`) or file, else what it is.
fn kind_problem(path: &Path, folder: bool) -> Result<(), OpenErr> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(OpenErr::Missing),
        Err(e) => return Err(OpenErr::Io("inspect", e)),
    };
    let problem = if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        "symlink"
    } else if folder && !m.is_dir() {
        "notAFolder"
    } else if !folder && !m.is_file() {
        "notAFile"
    } else {
        return Ok(());
    };
    Err(OpenErr::Unsafe(vec![problem.into()]))
}

fn private_problems(path: &Path, kind: Kind) -> Result<(), OpenErr> {
    match private::check(path, kind) {
        Ok(None) => Ok(()),
        Ok(Some(u)) => Err(OpenErr::Unsafe(u.problems)),
        Err(e) => Err(OpenErr::Io("inspect", e)),
    }
}

pub(super) fn create(dir: &Path, session: &str) -> Result<File, OpenErr> {
    let folder = dir.join(session);
    if let Err(e) = private::create_dir(&folder) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(OpenErr::Io("create", e));
        }
        return match kind_problem(&folder, true) {
            Ok(()) => Err(OpenErr::Exists),
            Err(OpenErr::Missing) => Err(OpenErr::Io("create", e)),
            Err(other) => Err(other),
        };
    }
    kind_problem(&folder, true)?;
    private_problems(&folder, Kind::Folder)?;
    let data = folder.join(DATA);
    let file = private::create_new(&data).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => OpenErr::Unsafe(vec!["exists".into()]),
        _ => OpenErr::Io("create", e),
    })?;
    kind_problem(&data, false)?;
    private_problems(&data, Kind::File)?;
    Ok(file)
}

pub(super) fn reopen(dir: &Path, session: &str) -> Result<File, OpenErr> {
    let folder = dir.join(session);
    kind_problem(&folder, true)?;
    private_problems(&folder, Kind::Folder)?;
    let data = folder.join(DATA);
    kind_problem(&data, false)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&data)
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => OpenErr::Missing,
            _ => OpenErr::Io("open", e),
        })?;
    let m = file.metadata().map_err(|e| OpenErr::Io("inspect", e))?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !m.is_file() {
        return Err(OpenErr::Unsafe(vec!["symlink".into()]));
    }
    private_problems(&data, Kind::File)?;
    Ok(file)
}

pub(super) fn remove(dir: &Path, session: &str) -> io::Result<()> {
    let folder = dir.join(session);
    let m = match fs::symlink_metadata(&folder) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        // A link or junction: it goes, what it leads to stays.
        return if m.is_dir() {
            fs::remove_dir(&folder)
        } else {
            fs::remove_file(&folder)
        };
    }
    if !m.is_dir() {
        return fs::remove_file(&folder);
    }
    // `remove_dir_all` never follows a link or junction beneath it.
    fs::remove_dir_all(&folder)
}

pub(super) fn write_all_at(f: &File, mut buf: &[u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match f.seek_write(buf, at) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                buf = &buf[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn read_exact_at(f: &File, mut buf: &mut [u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match f.seek_read(buf, at) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                buf = &mut buf[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
