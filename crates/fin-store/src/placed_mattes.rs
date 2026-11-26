//! The matte files this server placed in the project folder (#363, owner decision 2026-11-26,
//! option 2): the record the orphan matte sweep consults on storage that is not local.
//!
//! On sync or network storage another machine's matte can arrive before the segment whose
//! `asset.add` names it, so an unreferenced `assets/matte-<blake3>.mp4` there is not proof of
//! an orphan. The sweep may still reclaim a file this server placed itself: before the matte
//! hook places one it records the digest here ([`Store::note_placed_matte`]), durably
//! (`synchronous=FULL`), so a file in the folder under a recorded name is this server's, or a
//! byte-identical copy (the accepted residual, sub-project 6 spec). On storage that is not
//! local the sweep considers only recorded files; every other doubt still applies.
//!
//! Where: `meta` `placedMattes`, `{server, digests}` (the id of the server that wrote it, and
//! the digests sorted and unique), in this server's
//! database of the project, which no other machine reads (the folder holds segments, never
//! the database) and a rebuild does not carry over (a lost record only keeps files). A `meta`
//! key and not a table: no migration, so no database version bump that older binaries would
//! refuse, and the set stays small (below).
//!
//! An entry goes when nothing more is to be learnt from it:
//! - a commit that names its digest (the matte hook's `asset.add`), in the commit's own
//!   transaction ([`forget_named`]): the file is referenced and never an orphan again;
//! - a sweep that reads the log drops the entries of files it removed, of files that are not in
//!   `assets/` (a crash between the record and the placement), and of digests some record names.
//!
//! A value that does not parse counts as no entry: a lost record keeps files, never removes one.
//! So does a record of another server id (a database copied into another server's data: its
//! `serverIds` would hold both, and the other server's mattes would pass for this one's), and
//! a copy-class renewal of this server's id clears it (`history::forget_past_server_ids`).

use std::collections::BTreeSet;

use fin_core::{CoreError, Tx};
use rusqlite::Connection;
use serde_json::json;

use crate::db::{meta, set_meta};
use crate::{Store, StoreError};

/// The `meta` key of the record (module docs).
pub(crate) const PLACED_MATTES: &str = "placedMattes";

impl Store {
    /// Records, durably, that this server is about to place `assets/matte-<digest>.mp4`
    /// (module docs); `true` when it was not recorded before. `digest` is 64 lower-case hex
    /// digits (`INVALID_REQUEST` otherwise). A record of another server id is replaced.
    pub fn note_placed_matte(&self, digest: &str) -> Result<bool, StoreError> {
        if !is_digest(digest) {
            return Err(CoreError::new(
                "INVALID_REQUEST",
                "a placed matte is recorded by its BLAKE3: 64 lower-case hex digits",
            )
            .with_details(json!({ "field": "digest" }))
            .into());
        }
        let mut set = self.placed_mattes()?;
        if !set.insert(digest.to_owned()) {
            return Ok(false);
        }
        write(&self.conn, &self.server_id, &set)?;
        Ok(true)
    }

    /// The digests of the mattes this server recorded as placed (module docs): none when the
    /// record names another server id (a database copied from another server).
    pub fn placed_mattes(&self) -> Result<BTreeSet<String>, StoreError> {
        Ok(match stored(&self.conn)? {
            Some(r) if r.server == self.server_id => r.digests,
            _ => BTreeSet::new(),
        })
    }

    /// Drops `digests` from this server's record.
    pub fn forget_placed_mattes(&self, digests: &BTreeSet<String>) -> Result<(), StoreError> {
        let set = self.placed_mattes()?;
        let kept: BTreeSet<String> = set.difference(digests).cloned().collect();
        if kept.len() != set.len() {
            write(&self.conn, &self.server_id, &kept)?;
        }
        Ok(())
    }
}

/// Drops the recorded digests the ops of `intent` (a commit's) name, inside the commit's
/// transaction `conn` (module docs), whichever server the record names (only entries go).
/// Matched as the sweep matches a mention: the digest anywhere in the ops' JSON, ASCII
/// case-insensitive.
pub(crate) fn forget_named(conn: &Connection, intent: &Tx) -> Result<(), StoreError> {
    let Some(r) = stored(conn)? else {
        return Ok(());
    };
    if r.digests.is_empty() {
        return Ok(());
    }
    let lower = serde_json::to_string(&intent.ops)?.to_ascii_lowercase();
    let kept: BTreeSet<String> = r
        .digests
        .iter()
        .filter(|d| !lower.contains(d.as_str()))
        .cloned()
        .collect();
    if kept.len() != r.digests.len() {
        write(conn, &r.server, &kept)?;
    }
    Ok(())
}

/// Clears the record: its server id is a past one (`history::forget_past_server_ids`).
pub(crate) fn clear(conn: &Connection) -> Result<(), StoreError> {
    conn.execute("DELETE FROM meta WHERE key = ?1", [PLACED_MATTES])?;
    Ok(())
}

/// 64 lower-case hex digits.
fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The record as stored: the server id that wrote it and its digests.
#[derive(serde::Serialize, serde::Deserialize)]
struct Record {
    server: String,
    digests: BTreeSet<String>,
}

/// The stored record; a value that does not parse, or holds anything but digests, is none.
fn stored(conn: &Connection) -> Result<Option<Record>, StoreError> {
    let Some(raw) = meta(conn, PLACED_MATTES)? else {
        return Ok(None);
    };
    Ok(serde_json::from_str::<Record>(&raw)
        .ok()
        .filter(|r| r.digests.iter().all(|d| is_digest(d))))
}

fn write(conn: &Connection, server: &str, digests: &BTreeSet<String>) -> Result<(), StoreError> {
    let r = Record {
        server: server.to_owned(),
        digests: digests.clone(),
    };
    set_meta(conn, PLACED_MATTES, &serde_json::to_string(&r)?)
}

#[cfg(test)]
#[path = "placed_mattes_tests.rs"]
mod tests;
