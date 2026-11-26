//! Who wrote a quarantined record, and the names of recovered branches (plan 4B Decision 27):
//! `recovered-<dev8>-<YYYYMMDD-HHMMSS>`, `<dev8>` the writer's device hash's first 8 hex
//! (spec 4 §4.9.2 "Privacy"; a segment of an older folder names the raw server id).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::Connection;

use super::groups::Row;
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::{StoreError, db};

/// The writer of each row's record, for names (Decision 27).
pub(crate) struct Writers {
    ours: String,
    /// The project folder's files (`Store::folder`).
    files: Arc<dyn SegmentStore>,
    folder: HashMap<String, String>,
}

impl Writers {
    /// Scans the folder now, before any write lock, when a row may be the folder's.
    pub(super) fn new(
        conn: &Connection,
        ours: &str,
        files: Arc<dyn SegmentStore>,
    ) -> Result<Writers, StoreError> {
        let folder_rows = conn
            .prepare_cached(
                "SELECT 1 FROM quarantine WHERE current = 1 AND origin = 'folder' LIMIT 1",
            )?
            .exists([])?;
        let mut folder = HashMap::new();
        if folder_rows {
            let scanned = crate::scan::Scanner::new().scan_folder(files.as_ref());
            for e in scanned.unwrap_or_default() {
                if let crate::scan::Entry::Segment { seg, .. } = e {
                    for b in &seg.records {
                        folder.insert(db::hash_bytes(b), seg.header.writer_id.clone());
                    }
                }
            }
        }
        Ok(Writers {
            ours: ours.to_string(),
            files,
            folder,
        })
    }

    pub(super) fn of(&self, row: &Row) -> Option<String> {
        match row.origin.as_str() {
            "local" | "salvage" => Some(self.ours.clone()),
            "foreign" => {
                let path = PathBuf::from(&row.detail);
                // Relative: a file of the project folder's (quarantine keeps it so); absolute:
                // a file `recover --import` read from a directory the user named.
                let bytes = if path.is_absolute() {
                    std::fs::read(path).ok()?
                } else {
                    let files = self.files.as_ref();
                    let key = files.key_at(&files.describe(&FolderKey::root()).join(path))?;
                    files.read(&key, ReadHow::Plain).ok()?
                };
                let seg = crate::segment::decode(&bytes).ok()?;
                seg.records
                    .iter()
                    .any(|b| db::hash_bytes(b) == row.hash)
                    .then_some(seg.header.writer_id)
            }
            _ => self.folder.get(&row.hash).cloned(),
        }
    }
}

/// `<dev8>` of a writer id (a device hash): its first 8 characters when they are letters or
/// digits.
pub(super) fn server8(writer: Option<&str>) -> String {
    match writer {
        Some(w)
            if w.len() >= 8
                && w.is_char_boundary(8)
                && w[..8].bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            w[..8].to_ascii_lowercase()
        }
        _ => "unknown".to_string(),
    }
}

/// `YYYYMMDD-HHMMSS` (UTC) of unix ms `ms`.
pub(super) fn utc_stamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = crate::backup::civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
