//! [`open_absolute`] (#583): a file named by an absolute path, opened through [`open_for_read`]
//! with its directory as the root and its name as the one component. Not a second open: the
//! path is only split ([`split_absolute`]). The look worker (`fin-workers`' `open_original`)
//! splits a manifest's original with [`split_absolute`] and opens it with [`open_for_read`] (its
//! manifest check sits between the two); the host checks it with [`open_absolute`] (fin-node
//! `originalMatches`), so the two judge a file alike. Keep them in step: a check added here
//! must be added to `open_original` too. The directory's own
//! components may be links (the manifest is the host's); the file itself never is.

use std::fs::File;
use std::path::Path;

use super::open_for_read;
use crate::raw::RawRel;
use crate::types::{Expect, OpenError};

/// Why [`open_absolute`] opened nothing.
#[derive(Debug)]
pub enum AbsoluteOpenError {
    /// The path names no file (a root).
    NoFile,
    /// The path is relative.
    NotAbsolute,
    /// The file name is not UTF-8.
    NotUtf8,
    /// The file name is not a component the opener takes.
    BadName(String),
    /// [`open_for_read`]'s refusal.
    Open(OpenError),
}

/// `path` (absolute) as [`open_for_read`] takes it: its directory and its name as the one
/// component.
pub fn split_absolute(path: &Path) -> Result<(&Path, RawRel), AbsoluteOpenError> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(AbsoluteOpenError::NoFile);
    };
    if !path.is_absolute() {
        return Err(AbsoluteOpenError::NotAbsolute);
    }
    let name = name.to_str().ok_or(AbsoluteOpenError::NotUtf8)?;
    let rel = RawRel::new(vec![name.as_bytes().to_vec()])
        .map_err(|e| AbsoluteOpenError::BadName(e.to_string()))?;
    Ok((dir, rel))
}

/// Opens the file at `path` (absolute) through [`open_for_read`] from its directory, checked
/// against `expect` (with no `dev`, the handle must be on the directory's volume).
pub fn open_absolute(
    path: &Path,
    expect: &Expect,
    hydrate: bool,
) -> Result<File, AbsoluteOpenError> {
    let (dir, rel) = split_absolute(path)?;
    open_for_read(dir, &rel, expect, hydrate).map_err(AbsoluteOpenError::Open)
}
