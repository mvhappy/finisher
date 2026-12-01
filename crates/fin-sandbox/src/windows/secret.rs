//! Server data the agent CLI tree may not open on Windows (owner decisions 2026-11-28, #189
//! options B and (d)). The tree runs as the same user, so an allow-only DACL cannot keep it
//! out. Instead its token ([`super::restricted::token`]) carries a fixed marker SID
//! ([`marker_sid`]) among its *restricting* SIDs, and every object of the secret set gets a deny
//! ACE for that marker: Windows' second access check, made with the restricting SIDs alone,
//! refuses the tree, while the server's and the user's own tokens, which lack the marker, are
//! untouched in every logon session (an SSH session's `fin` included). An `OWNER RIGHTS` ACE
//! (read-control only) replaces the owner's implicit `WRITE_DAC`, which a deny ACE cannot take
//! back and which the tree, the files' owner, would otherwise use to rewrite the DACL.
//!
//! **The set** ([`server_data_set`], under `agent_deny_read`'s server-data entry): `auth/` (every
//! key: `local.key`, `console.key`, `credential.master`, `approval.key`), `secrets/` (the file
//! store of the vault), `events/` (the journal) and `agent-traces/` (the trace store), each with
//! an inheritable entry, so what is written there later is covered; and the files directly in
//! server data (`control.db` with the audit log and SQLite's `-wal` and `-shm`, `settings.json`,
//! the lock and identity files), through an entry on server data itself that its files alone
//! inherit, never its folders: a session's own folders under `agents/` stay the tree's. Server
//! data itself is closed to change by the tree (no DACL or owner change, no delete, rename or
//! new entry): it only traverses it.
//!
//! **The per-start keys** (`local.key`, `console.key`, B): [`protect`] gives each a protected
//! DACL through the server's logon SID alone, with the marker's deny: a tree whose restricting
//! SIDs were ever wrong still has its logon SID deny-only. The persistent keys cannot use the
//! logon SID (a reboot makes a new one), so they rely on the marker alone.
//!
//! What it leaves (spec 7 §25.4): the rest of server data (other sessions' folders, caches,
//! jobs, plugins) stays readable and writable to the tree, which runs as the user (another
//! session's credential among them); and a process it starts outside its token
//! (another unhardened process of the user, a broker) is not the tree.

use std::io;
use std::path::{Path, PathBuf};

use super::acl;
use super::sid::{Sid, logon_sid};

pub use super::capability::{MARKER, marker_sid};

/// `FILE_ALL_ACCESS`.
const ALL: u32 = 0x001F_01FF;
/// `READ_CONTROL`.
const READ_CONTROL: u32 = 0x0002_0000;
/// `OWNER RIGHTS`.
const OWNER_RIGHTS: &str = "S-1-3-4";
// `OBJECT_INHERIT_ACE`, `CONTAINER_INHERIT_ACE`, `NO_PROPAGATE_INHERIT_ACE`, `INHERIT_ONLY_ACE`.
const OI: u32 = 0x1;
const CI: u32 = 0x2;
const NP: u32 = 0x4;
const IO: u32 = 0x8;

/// The folders of the set, relative to server data, each covered with what it will hold.
pub const FOLDERS: [&str; 4] = ["auth", "secrets", "events", "agent-traces"];

/// The set's roots in `server_data` (module docs): its folders, and server data itself for the
/// files directly in it.
pub fn server_data_set(server_data: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = FOLDERS.iter().map(|f| server_data.join(f)).collect();
    out.push(server_data.to_path_buf());
    out
}

/// The SDDL of a per-start key of logon session `logon` (module docs).
pub fn sddl(logon: &str) -> String {
    format!(
        "D:P(D;;FA;;;{})(A;;FA;;;{logon})(A;;FA;;;SY)(A;;RC;;;OW)",
        marker_sid()
    )
}

/// Gives the per-start key `path` its DACL (module docs). Call it on the file while it is still
/// empty, before the secret is written through a handle opened earlier.
pub fn protect(path: &Path) -> io::Result<()> {
    acl::set_sddl(path, &sddl(&logon_sid()?.string()))
}

/// What the tree may not do to server data's own folder (it only traverses it): change its DACL
/// or owner, delete or rename it or an entry in it, or add one (#189 review: through the user's
/// grant it could otherwise strip the inheritable deny before SQLite's next `-shm`, or rename
/// `auth/` away).
const FOLDER: u32 = 0x0004_0000 | 0x0008_0000 | 0x0001_0000 | 0x40 | 0x2 | 0x4;

/// Adds the entry unless an explicit one already holds it (idempotent; parsed ACEs).
fn ensure(path: &Path, sid: &Sid, mask: u32, deny: bool, inheritance: u32) -> io::Result<()> {
    if !acl::has_entry(path, sid, mask, deny, inheritance)? {
        acl::add_entry(path, sid, mask, deny, inheritance)?;
    }
    Ok(())
}

/// The folders of the set a journal makes when it first writes (`events/`, `agent-traces/`):
/// never made here, since recording off leaves no `events/` (#228), and an entry there that is
/// not a folder is the journal's to report (`JOURNAL_UNWRITABLE`), not a failed start.
const MADE_BY_A_JOURNAL: [&str; 2] = ["events", "agent-traces"];

/// One folder of the set: the marker denied everything, inherited by all it will hold.
fn cover(dir: &Path, marker: &Sid, owner: &Sid) -> io::Result<()> {
    ensure(dir, marker, ALL, true, OI | CI)?;
    ensure(dir, owner, READ_CONTROL, false, OI | CI)
}

/// Covers a journal's folder of the set (`events/`, `agent-traces/`) as
/// [`protect_server_data`] does, when the journal makes it while the server runs (fin-journal's
/// `prepare_dir`, before its key or any line is written there; idempotent).
pub fn protect_journal_folder(dir: &Path) -> io::Result<()> {
    cover(dir, &Sid::parse(&marker_sid())?, &Sid::parse(OWNER_RIGHTS)?)
}

/// Covers the set in `server_data` (module docs); idempotent, run at every start. `auth/` and
/// `secrets/`, made before this runs, are made if missing (inheriting server data's owner-only
/// DACL), so they are covered before anything is written there. A journal's folder is covered
/// when it is a folder; one it makes later in this run is covered then, by
/// [`protect_journal_folder`] (fin-node passes it as the journal's `prepare_dir`).
pub fn protect_server_data(server_data: &Path) -> io::Result<()> {
    let marker = Sid::parse(&marker_sid())?;
    let owner = Sid::parse(OWNER_RIGHTS)?;
    for f in FOLDERS {
        let dir = server_data.join(f);
        if MADE_BY_A_JOURNAL.contains(&f) {
            if !std::fs::metadata(&dir).is_ok_and(|m| m.is_dir()) {
                continue;
            }
        } else {
            std::fs::create_dir_all(&dir)?;
        }
        cover(&dir, &marker, &owner)?;
    }
    // Server data's own files (not its folders), and server data itself: no change to it but
    // traversal, and no implicit `WRITE_DAC` for its owner (the user's explicit grant keeps the
    // server's).
    ensure(server_data, &marker, ALL, true, OI | IO | NP)?;
    ensure(server_data, &owner, READ_CONTROL, false, OI | IO | NP)?;
    ensure(server_data, &marker, FOLDER, true, 0)?;
    ensure(server_data, &owner, READ_CONTROL, false, 0)?;
    Ok(())
}
