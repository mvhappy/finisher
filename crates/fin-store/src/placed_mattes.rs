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
//! Where: `meta` `placedMattes`, a JSON array of digests (sorted, unique), in this server's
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
    /// digits (`INVALID_REQUEST` otherwise).
    pub fn note_placed_matte(&self, digest: &str) -> Result<bool, StoreError> {
        if !is_digest(digest) {
            return Err(CoreError::new(
                "INVALID_REQUEST",
                "a placed matte is recorded by its BLAKE3: 64 lower-case hex digits",
            )
            .with_details(json!({ "field": "digest" }))
            .into());
        }
        let mut set = recorded(&self.conn)?;
        if !set.insert(digest.to_owned()) {
            return Ok(false);
        }
        write(&self.conn, &set)?;
        Ok(true)
    }

    /// The digests of the mattes this server recorded as placed (module docs).
    pub fn placed_mattes(&self) -> Result<BTreeSet<String>, StoreError> {
        recorded(&self.conn)
    }

    /// Drops `digests` from the record.
    pub fn forget_placed_mattes(&self, digests: &BTreeSet<String>) -> Result<(), StoreError> {
        let set = recorded(&self.conn)?;
        let kept: BTreeSet<String> = set.difference(digests).cloned().collect();
        if kept.len() != set.len() {
            write(&self.conn, &kept)?;
        }
        Ok(())
    }
}

/// Drops the recorded digests the ops of `intent` (a commit's) name, inside the commit's
/// transaction `conn` (module docs). Matched as the sweep matches a mention: the digest
/// anywhere in the ops' JSON, ASCII case-insensitive.
pub(crate) fn forget_named(conn: &Connection, intent: &Tx) -> Result<(), StoreError> {
    let set = recorded(conn)?;
    if set.is_empty() {
        return Ok(());
    }
    let lower = serde_json::to_string(&intent.ops)?.to_ascii_lowercase();
    let kept: BTreeSet<String> = set
        .iter()
        .filter(|d| !lower.contains(d.as_str()))
        .cloned()
        .collect();
    if kept.len() != set.len() {
        write(conn, &kept)?;
    }
    Ok(())
}

/// 64 lower-case hex digits.
fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The record; a value that does not parse, or holds anything but digests, is none.
fn recorded(conn: &Connection) -> Result<BTreeSet<String>, StoreError> {
    let Some(raw) = meta(conn, PLACED_MATTES)? else {
        return Ok(BTreeSet::new());
    };
    Ok(serde_json::from_str::<BTreeSet<String>>(&raw)
        .ok()
        .filter(|set| set.iter().all(|d| is_digest(d)))
        .unwrap_or_default())
}

fn write(conn: &Connection, set: &BTreeSet<String>) -> Result<(), StoreError> {
    set_meta(conn, PLACED_MATTES, &serde_json::to_string(set)?)
}

#[cfg(test)]
#[path = "placed_mattes_tests.rs"]
mod tests;
