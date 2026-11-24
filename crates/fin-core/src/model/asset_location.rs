//! Where an asset's file is (arch D40, plan arch-schema9 Task 6): a root named by kind and id,
//! and a path relative to it. Records travel between machines, so they never hold an absolute
//! path: each server maps a root to a folder of its own (a library root, a linked folder, the
//! project folder). `legacy` is the one exception: a schema-8 `path` string, kept verbatim by
//! the upcast and resolved as schema 8 resolved it.
//!
//! The checks here are structural and pure: `fin-core` never resolves a root or touches a file.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;

/// The longest relative path, in bytes.
pub const MAX_LOCATION_PATH_BYTES: usize = 4096;

/// An asset file's location: `path` below `root`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetLocation {
    // No doc comment: a schema `$ref` with a sibling `description` would be inlined in the
    // generated TypeScript instead of naming `AssetRoot`.
    pub root: AssetRoot,
    /// Relative to the root: `/`-separated, as given (no Unicode normalisation). For a
    /// `legacy` root, schema 8's `path` string verbatim (absolute or relative).
    pub path: String,
}

/// The folder an asset's path is relative to, by kind. A library or linked-folder id is a
/// lower-case ULID, checked by shape only; the server maps it to a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AssetRoot {
    /// The project's own folder.
    Project,
    /// A media library's root (`library.add`).
    Library { id: String },
    /// A linked folder: a folder outside the project and every library that the server
    /// registered when a file below it was linked (owner decision 1, 2026-11-23).
    Folder { id: String },
    /// The upcast of a schema-8 `path`: accepted by replay and internal applies, refused from
    /// clients.
    Legacy,
}

impl AssetLocation {
    /// `path` below the project's own folder.
    pub fn project(path: impl Into<String>) -> AssetLocation {
        AssetLocation {
            root: AssetRoot::Project,
            path: path.into(),
        }
    }

    /// `path` below the library `id`.
    pub fn library(id: impl Into<String>, path: impl Into<String>) -> AssetLocation {
        AssetLocation {
            root: AssetRoot::Library { id: id.into() },
            path: path.into(),
        }
    }

    /// `path` below the linked folder `id`.
    pub fn folder(id: impl Into<String>, path: impl Into<String>) -> AssetLocation {
        AssetLocation {
            root: AssetRoot::Folder { id: id.into() },
            path: path.into(),
        }
    }

    /// Schema 8's `path` string, verbatim.
    pub fn legacy(path: impl Into<String>) -> AssetLocation {
        AssetLocation {
            root: AssetRoot::Legacy,
            path: path.into(),
        }
    }

    /// The structural check of a location an op carries: a library or folder id of ULID shape
    /// and, for every root but `legacy`, the relative path grammar ([`check_location_path`]).
    /// A `legacy` path is taken as schema 8 stored it. `INVALID_OP {field, reason}`.
    pub fn check(&self) -> Result<(), CoreError> {
        match &self.root {
            AssetRoot::Legacy => Ok(()),
            AssetRoot::Project => check_location_path(&self.path),
            AssetRoot::Library { id } | AssetRoot::Folder { id } => {
                if !is_lower_ulid(id) {
                    return Err(invalid("location.root.id", "notUlid"));
                }
                check_location_path(&self.path)
            }
        }
    }

    /// [`AssetLocation::check`] for a location from a client, which may not name `legacy`
    /// (`INVALID_OP {field: "location.root", reason: "legacyRoot"}`).
    pub fn check_from_client(&self) -> Result<(), CoreError> {
        if self.root == AssetRoot::Legacy {
            return Err(invalid("location.root", "legacyRoot"));
        }
        self.check()
    }
}

/// The relative path grammar: 1 to [`MAX_LOCATION_PATH_BYTES`] bytes of UTF-8, `/`-separated,
/// no empty, `.` or `..` component, no leading `/`, no `\`, NUL or other control character,
/// and no drive prefix (`C:`). A path any server can hold, Windows' too: no `:` in a component
/// (an NTFS stream), none of `< > " | ? *` ([`WINDOWS_CHARS`]), no component ending in `.` or a
/// space, and no reserved device name ([`is_reserved_name`]). A violation is
/// `INVALID_OP {field: "location.path", reason}`, the first in this order; finisherd's
/// `locationPathProblem` is its twin, and both read the vectors in
/// `asset_location_vectors.json`.
pub fn check_location_path(path: &str) -> Result<(), CoreError> {
    let reason = if path.is_empty() {
        "empty"
    } else if path.len() > MAX_LOCATION_PATH_BYTES {
        "tooLong"
    } else if path.contains('\\') {
        "backslash"
    } else if path.chars().any(char::is_control) {
        "control"
    } else if path.starts_with('/') {
        "absolute"
    } else if matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic()) {
        "drivePrefix"
    } else if path.split('/').any(str::is_empty) {
        "emptyComponent"
    } else if path.split('/').any(|c| c == "." || c == "..") {
        "dotComponent"
    } else if path.contains(':') {
        "colon"
    } else if path.contains(WINDOWS_CHARS) {
        "windowsChar"
    } else if path
        .split('/')
        .any(|c| c.ends_with('.') || c.ends_with(' '))
    {
        "trailingDotOrSpace"
    } else if path.split('/').any(is_reserved_name) {
        "reservedName"
    } else {
        return Ok(());
    };
    Err(invalid("location.path", reason))
}

/// The characters Windows refuses in a name, besides `:`, `\`, `/` and controls (owner decision,
/// 2026-11-24): a path any server can hold.
const WINDOWS_CHARS: [char; 6] = ['<', '>', '"', '|', '?', '*'];

/// A Windows device name, in any ASCII case, with or without an extension: `CON`, `PRN`, `AUX`,
/// `NUL`, `CONIN$`, `CONOUT$`, `COM0`–`COM9` and `LPT0`–`LPT9`, the last two also with a
/// superscript `¹`, `²` or `³`.
/// The name is the component up to its first `.`, without trailing spaces (`NUL .txt`).
fn is_reserved_name(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or(component);
    let name = stem.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(rest) = name
        .strip_prefix("COM")
        .or_else(|| name.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut chars = rest.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)
    )
}

/// A ULID as the server mints its ids: 26 lower-case Crockford base-32 characters, the first
/// `0`–`7` (128 bits).
fn is_lower_ulid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 26
        && matches!(b[0], b'0'..=b'7')
        && b.iter().all(|&c| {
            let letter = c.is_ascii_lowercase() && !matches!(c, b'i' | b'l' | b'o' | b'u');
            c.is_ascii_digit() || letter
        })
}

fn invalid(field: &str, reason: &str) -> CoreError {
    CoreError::new(
        "INVALID_OP",
        format!("invalid asset location: {field} ({reason})"),
    )
    .with_details(json!({ "field": field, "reason": reason }))
    .with_fix(match reason {
        "legacyRoot" => "probe the file again and send the location it answers",
        "notUlid" => "name a library or linked folder by the id the server gave it",
        "colon" | "windowsChar" | "trailingDotOrSpace" | "reservedName" => {
            "rename the file or folder: a name may not hold `:`, `<`, `>`, `\"`, `|`, `?` or `*`, \
                 end in `.` or a space, or be a Windows device name (CON, PRN, AUX, NUL, CONIN$, \
                 CONOUT$, COM0-9, LPT0-9)"
        }
        _ => {
            "give a path relative to the root, its components joined by `/`, without `.`, \
                 `..`, `\\` or control characters"
        }
    })
}

#[cfg(test)]
#[path = "asset_location_tests.rs"]
mod tests;
