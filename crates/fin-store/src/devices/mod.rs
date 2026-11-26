//! Devices and their id namespaces (spec 4 §4.9.1, U2 stage 1).
//!
//! A device is a server data directory; its id is the server id. Per project it mints ids in
//! a namespace `n` whose tag is `fin_core::ids::device_tag(projectId, serverId, n)`. The
//! namespace is recorded in the folder, never only in the database, so a rebuild recovers it:
//! before its first id in namespace `n` a device writes the claim
//! `devices/<deviceHash12>-<n:04>.json` ([`claims`]).
//!
//! [`ensure`] runs before the first real write of an open store (claims are lazy: followers,
//! verifiers, read-only openers and dry runs never write one) and again after import passes
//! that may have brought other devices' claims:
//! 1. List `devices/` (claims and claim sets). The current namespace is the device's highest
//!    listed `n`, or `meta` `namespaceN` when that is higher (a directory cache that does not
//!    show the claim yet); with neither, the **first claim** takes the smallest `n` whose tag
//!    no listed claim and no log id holds.
//! 2. **Collision:** another device's claim with the same tag. The rule is clock-free, as both
//!    see the same listing: the greater device hash moves to the smallest `n' > n` whose tag
//!    nothing holds. Both record `DEVICE_TAG_COLLISION` (shown for 24 h).
//! 3. The claim is read by name and written (`write_once`) when missing. Its `nonce` is kept
//!    in `meta` `namespaceNonce.<n>`; a claim read back with another nonce means a twin (two
//!    live servers with one id): `SERVER_ID_SHARED`. The store drops its lease at once and
//!    takes none (no poll, no takeover), and every write is refused (each one finds `meta`
//!    `serverIdShared`, or the server data's `server-id.shared`, which the other projects of
//!    this server id find too) until the next open renews the server id. A database that
//!    never saw the nonce (rebuilt from the folder) adopts the claim's.
//!
//! `meta` `namespaceDevice` names the device the cached namespace belongs to: a server data
//! that is a clone gets a new id, so a new device, and the copied cache is ignored.

pub mod claims;
mod twin;

use std::collections::BTreeSet;
use std::path::Path;

use fin_core::CoreError;
use fin_core::ids::device_tag;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use claims::{Claim, ClaimSet};
pub(crate) use twin::TwinMark;

use crate::counters::{NAMESPACE_TAG, log_tags};
use crate::db::{meta, set_meta};
use crate::names::ClaimName;
use crate::{StoreError, Warning};

const NAMESPACE_N: &str = "namespaceN";
const NAMESPACE_DEVICE: &str = "namespaceDevice";
const COLLISION: &str = "deviceTagCollision";
const SHARED: &str = "serverIdShared";
/// How long `DEVICE_TAG_COLLISION` shows.
const COLLISION_SHOWN_MS: i64 = 24 * 3600 * 1000;

fn nonce_key(n: u32) -> String {
    format!("namespaceNonce.{n}")
}

/// `blake3(projectId ‖ serverId)` in lower-case hex: a device's name in the folder.
pub fn device_hash(project_id: &str, server_id: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(project_id.as_bytes());
    h.update(server_id.as_bytes());
    h.finalize().to_hex().to_string()
}

/// The writer ids that are this server's own in the project (spec 4 §4.9.2 "Privacy"): the
/// device hash of the current server id and of every id this database has known (`meta`
/// `serverIds`, so a renewal keeps its earlier segments as its own), and those raw ids too
/// (older folders' segments carry them). Shared by import, rewind, compaction cleanup.
pub(crate) fn own_hashes(
    conn: &Connection,
    project_id: &str,
    server_id: &str,
) -> Result<BTreeSet<String>, crate::StoreError> {
    let mut ids = crate::history::server_ids(conn)?;
    ids.push(server_id.to_string());
    let mut out = BTreeSet::new();
    for id in ids {
        out.insert(device_hash(project_id, &id));
        out.insert(id);
    }
    Ok(out)
}

/// The first 8 hex of a device hash (a writer id), as names and messages show it.
pub(crate) fn short(writer: &str) -> &str {
    writer.get(..8).unwrap_or(writer)
}

/// A device's current namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Namespace {
    pub n: u32,
    pub tag: String,
}

/// Who the namespace is for.
pub(crate) struct Device<'a> {
    pub folder: &'a dyn crate::folder::SegmentStore,
    pub project_id: &'a str,
    pub server_id: &'a str,
    /// Wall-clock unix ms, for the warnings.
    pub now: i64,
    /// The server data, whose id a twin renews at the next open.
    pub server_data: &'a Path,
}

impl Device<'_> {
    fn hash(&self) -> String {
        device_hash(self.project_id, self.server_id)
    }

    fn tag(&self, n: u32) -> String {
        device_tag(self.project_id, self.server_id, n)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Collision {
    devices: Vec<String>,
    tag: String,
    at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Shared {
    device: String,
    tag: String,
    at: i64,
}

fn shared_error(tag: &str) -> StoreError {
    CoreError::new(
        "SERVER_ID_SHARED",
        format!(
            "another live server uses this server's id (tag {tag}): every write is refused until the next open renews the id"
        ),
    )
    .with_details(json!({ "tag": tag }))
    .with_fix("reopen the project: this server renews its id at the next open")
    .into()
}

fn read_json<T: for<'de> Deserialize<'de>>(conn: &Connection, key: &str) -> Option<T> {
    meta(conn, key)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
}

/// The device's current namespace as `meta` caches it, without touching the folder.
pub(crate) fn cached(conn: &Connection, project_id: &str, server_id: &str) -> Option<Namespace> {
    let me = device_hash(project_id, server_id);
    (meta(conn, NAMESPACE_DEVICE).ok()?? == me).then_some(())?;
    let n = meta(conn, NAMESPACE_N).ok()??.parse().ok()?;
    let tag = meta(conn, NAMESPACE_TAG).ok()??;
    Some(Namespace { n, tag })
}

/// The smallest `n ≥ from` whose tag nothing holds.
fn free_from(d: &Device<'_>, from: u32, holds: impl Fn(&str) -> bool) -> u32 {
    (from..=u32::MAX)
        .find(|n| !holds(&d.tag(*n)))
        .expect("20-bit tags leave free namespaces")
}

/// The namespace [`ensure`] would take (steps 1 and 2 of the module docs), and the collision
/// it saw, without writing anything. A choice that picks a new `n` (a first claim, a
/// collision move) depends on every claim set, so it lists again strictly
/// ([`claims::list_strict`], #431); a device keeping its namespace stays tolerant.
fn choose(conn: &Connection, d: &Device<'_>) -> Result<(u32, Option<Collision>), StoreError> {
    let log: BTreeSet<String> = log_tags(conn)?;
    if let Some(kept) = choose_in(conn, d, &claims::list(d.folder)?, &log) {
        return Ok(kept);
    }
    let strict = claims::list_strict(d.folder)?;
    Ok(choose_in(conn, d, &strict, &log).expect("a strict listing always chooses"))
}

/// [`choose`] on `listing`; `None` when a tolerant listing would have to pick a new `n`.
fn choose_in(
    conn: &Connection,
    d: &Device<'_>,
    listing: &claims::Listing,
    log: &BTreeSet<String>,
) -> Option<(u32, Option<Collision>)> {
    let me = d.hash();
    let mine: BTreeSet<String> = listing.of(&me).map(|c| c.tag.clone()).collect();
    let listed = listing.of(&me).map(|c| c.n).max();
    let cached = cached(conn, d.project_id, d.server_id).map(|ns| ns.n);
    let holds = |t: &str| listing.holds(t) || (log.contains(t) && !mine.contains(t));
    let mut n = match listed.max(cached) {
        Some(n) => n,
        None if listing.tolerant => return None,
        None => free_from(d, 0, holds),
    };
    let tag = d.tag(n);
    let rivals: Vec<&Claim> = listing
        .claims
        .values()
        .filter(|c| c.tag == tag && c.device != me)
        .collect();
    let mut collision = None;
    if !rivals.is_empty() {
        let mut devices: Vec<String> = rivals.iter().map(|c| c.device.clone()).collect();
        devices.push(me.clone());
        devices.sort();
        devices.dedup();
        collision = Some(Collision {
            devices,
            tag: tag.clone(),
            at: d.now,
        });
        if rivals.iter().any(|r| r.device < me) {
            if listing.tolerant {
                return None;
            }
            n = free_from(d, n + 1, |t| listing.holds(t) || log.contains(t));
        }
    }
    Some((n, collision))
}

/// The tag a plan (a dry run, a recovery listing) mints under on a device that has not
/// claimed in this open: the namespace [`ensure`] would take, chosen as it chooses (a cached
/// namespace a lower device hash now also claims moves on), with nothing written.
/// A folder that cannot be listed plans under the cached namespace, if any (its write would
/// fail at the claim anyway).
pub(crate) fn planned_tag(conn: &Connection, d: &Device<'_>) -> Result<String, StoreError> {
    match choose(conn, d) {
        Ok((n, _)) => Ok(d.tag(n)),
        Err(e) => cached(conn, d.project_id, d.server_id)
            .map(|ns| ns.tag)
            .ok_or(e),
    }
}

/// Whether this device found its server id shared with a live twin (`SERVER_ID_SHARED`):
/// nothing it does may change the folder until the next open renews the id.
pub(crate) fn shared_here(conn: &Connection, d: &Device<'_>) -> bool {
    shared_refusal(conn, d).is_some()
}

/// `SERVER_ID_SHARED` when [`shared_here`]: what every write and lease acquisition answers.
/// Found by this database (`meta` `serverIdShared`) or by any project of the server data
/// (`server_id::marked_shared`: another project of this server id, or this one before a
/// rebuild replaced its database); the latter is kept in `meta` too, so it holds even after
/// another open renews the id beside this one.
pub(crate) fn shared_refusal(conn: &Connection, d: &Device<'_>) -> Option<StoreError> {
    let me = d.hash();
    if let Some(s) = read_json::<Shared>(conn, SHARED).filter(|s| s.device == me) {
        return Some(shared_error(&s.tag));
    }
    if !crate::server_id::marked_shared(d.server_data, d.server_id) {
        return None;
    }
    let tag = cached(conn, d.project_id, d.server_id).map_or_else(|| d.tag(0), |ns| ns.tag);
    let s = Shared {
        device: me,
        tag: tag.clone(),
        at: d.now,
    };
    if let Ok(v) = serde_json::to_string(&s) {
        let _ = set_meta(conn, SHARED, &v);
    }
    Some(shared_error(&tag))
}

/// The device's current namespace, claimed in the folder (module docs).
pub(crate) fn ensure(conn: &Connection, d: &Device<'_>) -> Result<Namespace, StoreError> {
    let me = d.hash();
    if let Some(e) = shared_refusal(conn, d) {
        return Err(e);
    }
    let (n, collision) = choose(conn, d)?;
    if let Some(c) = collision {
        set_meta(conn, COLLISION, &serde_json::to_string(&c)?)?;
    }
    let tag = d.tag(n);
    claim(conn, d, &me, n, &tag)?;
    set_meta(conn, NAMESPACE_DEVICE, &me)?;
    set_meta(conn, NAMESPACE_N, &n.to_string())?;
    set_meta(conn, NAMESPACE_TAG, &tag)?;
    Ok(Namespace { n, tag })
}

/// Makes sure claim `n` of `me` is in the folder with this database's nonce.
fn claim(conn: &Connection, d: &Device<'_>, me: &str, n: u32, tag: &str) -> Result<(), StoreError> {
    let name = ClaimName::new(&me[..12], n).expect("a device hash is hex");
    let key = nonce_key(n);
    let known = meta(conn, &key)?;
    // A claim compaction folded into a claim set counts as its file would (review, 2026-11-21).
    // A folder that cannot be listed now fails the claim rather than hide a folded one.
    let found = match claims::read_by_name(d.folder, &name) {
        Some(c) => Some(c),
        // Strict: an unreadable claim set may hold the folded claim and its nonce (#431).
        None => claims::list_strict(d.folder)?
            .of(me)
            .find(|c| c.n == n)
            .cloned(),
    };
    let nonce = match (found, known) {
        (Some(c), None) => {
            // Rebuilt from the folder: the claim is ours.
            set_meta(conn, &key, &c.nonce)?;
            return Ok(());
        }
        (Some(c), Some(k)) if c.nonce == k => return Ok(()),
        (Some(_), Some(_)) => return twin(conn, d, me, tag),
        (None, Some(k)) => k,
        (None, None) => {
            let fresh = ulid::Ulid::new().to_string().to_ascii_lowercase();
            // Kept before the write, so a crash after it still knows the nonce.
            set_meta(conn, &key, &fresh)?;
            fresh
        }
    };
    let c = Claim {
        device: me.to_string(),
        n,
        tag: tag.to_string(),
        nonce: nonce.clone(),
    };
    let back = claims::write(d.folder, &c)?;
    if back.nonce != nonce {
        return twin(conn, d, me, tag);
    }
    Ok(())
}

fn twin(conn: &Connection, d: &Device<'_>, me: &str, tag: &str) -> Result<(), StoreError> {
    let s = Shared {
        device: me.to_string(),
        tag: tag.to_string(),
        at: d.now,
    };
    set_meta(conn, SHARED, &serde_json::to_string(&s)?)?;
    crate::server_id::mark_shared(d.server_data, d.server_id)?;
    Err(shared_error(tag))
}

/// Status warnings: `DEVICE_TAG_COLLISION` for 24 h after it was seen, and
/// `SERVER_ID_SHARED` while this server's id is the shared one.
pub(crate) fn warnings(
    conn: &Connection,
    project_id: &str,
    server_id: &str,
    now: i64,
) -> Vec<Warning> {
    let mut out = Vec::new();
    if let Some(c) = read_json::<Collision>(conn, COLLISION)
        && now.saturating_sub(c.at) < COLLISION_SHOWN_MS
    {
        out.push(Warning {
            code: "DEVICE_TAG_COLLISION".into(),
            message: format!(
                "two devices claimed the id tag {}: the greater device hash moved to a new namespace",
                c.tag
            ),
            details: Some(json!({ "devices": c.devices, "tag": c.tag })),
            fix: Some(
                "nothing to do; ids both devices minted before they met are settled as id collisions (fin project status)"
                    .into(),
            ),
        });
    }
    if let Some(s) = read_json::<Shared>(conn, SHARED)
        && s.device == device_hash(project_id, server_id)
    {
        out.push(Warning {
            code: "SERVER_ID_SHARED".into(),
            message: "another live server uses this server's id (a cloned server data or machine)"
                .into(),
            details: Some(json!({ "tag": s.tag })),
            fix: Some("reopen the project: this server renews its id at the next open".into()),
        });
    }
    out
}
