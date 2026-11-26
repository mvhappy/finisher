//! The format-4 record fields (U2 stage 2, spec 4 §4.9.2, §4.9.4): their shape, which holds
//! whatever file a record is in ([`check_link_shape`]), and which shapes each record format
//! allows ([`check_record_format`]).
//!
//! Records do not store their format; the file that holds them does (its header's
//! `formatVersion`). A format-4 `branch` record names its `parent` and `appender`, a format-4
//! `merge` its `sourceAt`; older folders' records have neither, and readers keep decoding them.

use serde::Deserialize;
use serde::de::IgnoredAny;

use super::{Link, RecordKind, invalid_format};
use crate::error::CoreError;

/// The record format that introduced the fields of this module.
const BRANCH_LOGS: u32 = 4;

/// What a transfer's `from` names on an untransferred `main`: the home folder (§4.9.4).
pub const FROM_HOME: &str = "home";

/// Whether `s` is a device hash: 64 lowercase hex (`devices::device_hash`, spec 4 §4.9.1).
pub fn is_device_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn bad(why: impl std::fmt::Display) -> CoreError {
    invalid_format("record", why)
}

/// The format-4 fields of `link`, whatever the file: a `branch` names `parent` and
/// `appender` together, never itself as parent, its appender a device hash; a `branchSet`
/// with an `appender` is a transfer and names `from` (a device hash, or `"home"`) and `at`;
/// `from` is a transfer's only; one with `at` and no `appender` is a foreign archive and only
/// archives. `INVALID_FORMAT` otherwise.
pub(super) fn check_link_shape(link: &Link) -> Result<(), CoreError> {
    let appender_ok = |a: &str| {
        if is_device_hash(a) {
            Ok(())
        } else {
            Err(bad(format!("appender {a:?} is not a device hash")))
        }
    };
    match link {
        Link::Branch {
            branch_id,
            parent,
            appender,
            ..
        } => match (parent, appender) {
            (None, None) => Ok(()),
            (Some(_), None) => Err(bad("a branch record with parent needs appender")),
            (None, Some(_)) => Err(bad("a branch record with appender needs parent")),
            (Some(p), Some(_)) if p == branch_id => {
                Err(bad(format!("branch {branch_id} is its own parent")))
            }
            (Some(_), Some(a)) => appender_ok(a),
        },
        Link::BranchSet {
            name,
            archived,
            appender,
            from,
            at,
            ..
        } => match (appender, from, at) {
            (Some(a), Some(f), Some(_)) => {
                appender_ok(a)?;
                if f != FROM_HOME && !is_device_hash(f) {
                    return Err(bad(format!(
                        "a transfer's from {f:?} is neither a device hash nor \"home\""
                    )));
                }
                Ok(())
            }
            (Some(_), None, _) => Err(bad("a transfer (branchSet with appender) needs from")),
            (Some(_), _, None) => Err(bad("a transfer (branchSet with appender) needs at")),
            (None, Some(_), _) => Err(bad("a branchSet has from only as a transfer")),
            (None, None, Some(_)) if *archived != Some(true) || name.is_some() => Err(bad(
                "a branchSet with at and no appender is a foreign archive and only archives",
            )),
            _ => Ok(()),
        },
        _ => Ok(()),
    }
}

/// The fields this module checks, read from a record's bytes without decoding its ops (which
/// may be of an older model).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shape {
    kind: Option<RecordKind>,
    parent: Option<IgnoredAny>,
    appender: Option<IgnoredAny>,
    at: Option<IgnoredAny>,
    source_at: Option<IgnoredAny>,
    from: Option<IgnoredAny>,
}

/// Checks a stored record's bytes against the record format of the file that holds them
/// (§4.9.6): a `present` record needs format 5 ([`super::PRESENT_FORMAT`], #639); at format 4
/// a `branch` record needs `parent` and `appender` and a `merge` or `present` needs
/// `sourceAt`; below 4 none of the format-4 fields (`parent`, `appender`, `at`, `sourceAt`, a
/// `branchSet`'s `from`) may appear. Older shapes keep decoding at 1-3. `INVALID_FORMAT` for
/// bytes that are not a record object.
pub fn check_record_format(bytes: &[u8], format: u32) -> Result<(), CoreError> {
    let s: Shape = serde_json::from_slice(bytes).map_err(bad)?;
    let kind = s.kind.ok_or_else(|| bad("a record needs kind"))?;
    if kind == RecordKind::Present && format < super::PRESENT_FORMAT {
        return Err(bad(format!(
            "a present record needs format {}, not {format}",
            super::PRESENT_FORMAT
        )));
    }
    if format >= BRANCH_LOGS {
        let missing = match kind {
            RecordKind::Branch if s.parent.is_none() => Some("parent"),
            RecordKind::Branch if s.appender.is_none() => Some("appender"),
            RecordKind::Merge | RecordKind::Present if s.source_at.is_none() => Some("sourceAt"),
            _ => None,
        };
        if let Some(field) = missing {
            return Err(bad(format!(
                "a format {format} {} record needs {field}",
                super::kind_name(kind)
            )));
        }
        return Ok(());
    }
    let from = kind == RecordKind::BranchSet && s.from.is_some();
    if s.parent.is_some() || s.appender.is_some() || s.at.is_some() || s.source_at.is_some() || from
    {
        return Err(bad(format!(
            "a record in a format {format} file has format 4 fields"
        )));
    }
    Ok(())
}
