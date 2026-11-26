//! Project copies (plan Decision 6): the database records the folder it belongs to
//! (`meta.projectDir`). Opening a folder whose project id this server data already knows from
//! a *different, existing* folder that still holds the same project is `PROJECT_COPY`: a copy
//! of a project folder must never share the original's database.
//!
//! The recorded folder no longer holds the project: it **moved** (and `projectDir` is updated)
//! only if all of
//! - the mount it was on is still mounted: `projectMount`, recorded with `projectDir`, names
//!   the nearest mount root at or above the folder (and whether it is network storage), and
//!   that path must still be a mount root (#52). A share or drive that is not mounted, even
//!   where an empty mount point stays at its place (`/srv/nas`, a mount point in the home
//!   folder), is unreachable, never a move; a folder renamed below the top folder of a
//!   mounted share is a move (at its top, the next rule finds a mount root and refuses);
//! - its absence can be trusted: the nearest existing ancestor is not a mount root, a mount
//!   base or an empty mount point right below one, and can be listed (so it is not an
//!   unmounted share or a disconnected drive; a renamed parent folder is a move), and
//! - the folder being opened holds, per branch, the newest segment the database knows from
//!   the folder (so it is not an older copy).
//!
//! Otherwise `PROJECT_ORIGINAL_UNREACHABLE`, unless the caller says the project moved
//! ([`OpenOptions::relocate`](crate::OpenOptions::relocate)).
//!
//! Two spellings of one folder (a symlink, a second mount of the same share) are the same
//! folder when they canonicalise alike or the project *directories* are one directory
//! (`identity::dir_identity`). Files are not compared: a hard-linked copy (`cp -al`,
//! rsnapshot, `rsync --link-dest`) shares them.
//!
//! `projectDir` is JSON, lossless for any OS path: `{"utf8": "<path>"}`, or for a path that is
//! not valid Unicode `{"unix": "<hex bytes>"}` / `{"wide": "<hex of UTF-16 units>"}`.
//!
//! A database recorded before #52 has no `projectMount`: only the last two rules apply, and a
//! share unmounted with its mount point left behind still counts as moved until the next
//! open of the original records its mount.

use std::path::{Path, PathBuf};

use fin_core::CoreError;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::folder::{FolderKey, SegmentStore, What};
use crate::{StoreError, db, project_file};

const KEY: &str = "projectDir";
/// The mount `projectDir` was on when last recorded (module docs).
pub(crate) const MOUNT_KEY: &str = "projectMount";

/// The folder as recorded: canonical while it exists, else absolute.
fn canonical(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir)
        .or_else(|_| std::path::absolute(dir))
        .unwrap_or_else(|_| dir.to_path_buf())
}

pub(crate) fn encode(path: &Path) -> String {
    encode_value(path).to_string()
}

fn encode_value(path: &Path) -> Value {
    match path.to_str() {
        Some(s) => json!({ "utf8": s }),
        None => raw(path),
    }
}

#[cfg(unix)]
fn raw(path: &Path) -> Value {
    use std::os::unix::ffi::OsStrExt;
    json!({ "unix": hex(path.as_os_str().as_bytes()) })
}

#[cfg(windows)]
fn raw(path: &Path) -> Value {
    use std::os::windows::ffi::OsStrExt;
    let bytes: Vec<u8> = path
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect();
    json!({ "wide": hex(&bytes) })
}

#[cfg(not(any(unix, windows)))]
fn raw(path: &Path) -> Value {
    json!({ "utf8": path.to_string_lossy() })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len().is_multiple_of(2))
        .then(|| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
                .collect()
        })
        .flatten()
}

pub(crate) fn decode(s: &str) -> Option<PathBuf> {
    decode_value(&serde_json::from_str(s).ok()?)
}

fn decode_value(v: &Value) -> Option<PathBuf> {
    if let Some(p) = v.get("utf8").and_then(Value::as_str) {
        return Some(PathBuf::from(p));
    }
    #[cfg(unix)]
    if let Some(h) = v.get("unix").and_then(Value::as_str) {
        use std::os::unix::ffi::OsStringExt;
        return Some(PathBuf::from(std::ffi::OsString::from_vec(unhex(h)?)));
    }
    #[cfg(windows)]
    if let Some(h) = v.get("wide").and_then(Value::as_str) {
        use std::os::windows::ffi::OsStringExt;
        let units: Vec<u16> = unhex(h)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return Some(PathBuf::from(std::ffi::OsString::from_wide(&units)));
    }
    let _ = unhex;
    None
}

/// Whether `a` and `b` are one folder.
fn same_folder(a: &Path, b: &Path) -> bool {
    if canonical(a) == canonical(b) {
        return true;
    }
    // The directories themselves: a hard-linked copy shares the files, never the directories.
    let id = crate::identity::dir_identity;
    matches!((id(a), id(b)), (Some(x), Some(y)) if x == y)
}

/// Whether `dir` holds, per branch, the newest segment the database knows from the folder.
/// A database without any (nothing exported yet) cannot tell an old copy apart: yes.
fn holds_newest_segments(conn: &Connection, folder: &dyn SegmentStore) -> bool {
    let newest = conn
        .prepare(
            "SELECT branch, name FROM segments s WHERE state IN ('exported', 'imported')
             AND last_seq = (SELECT MAX(last_seq) FROM segments t
                             WHERE t.branch = s.branch AND t.state IN ('exported', 'imported'))",
        )
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()
        });
    let Ok(newest) = newest else {
        return false;
    };
    // Per branch, any of the rows ending at its newest seq (a segment or the pack replacing
    // it) will do.
    let mut by_branch: std::collections::BTreeMap<&str, bool> = Default::default();
    for (branch, name) in &newest {
        // Never through a link (`crate::reserved`).
        let present = FolderKey::segments(branch).is_ok_and(|dir| {
            folder.validate(std::slice::from_ref(&dir)).is_ok()
                && dir.child(name).is_ok_and(|key| {
                    folder
                        .stat(&key)
                        .is_ok_and(|m| m.is_some_and(|m| m.what == What::File))
                })
        });
        *by_branch.entry(branch).or_default() |= present;
    }
    by_branch.values().all(|p| *p)
}

/// Directories a share is typically mounted under: a missing folder right below one is an
/// unmounted share.
const MOUNT_BASES: [&str; 6] = [
    "/Volumes",
    "/mnt",
    "/media",
    "/run/media",
    "/net",
    "/Network",
];

/// Whether `dir` is a mount root: its device differs from its parent's, or it has no parent
/// (`/`, a drive root `C:\`, a share root `\\host\share\`).
fn is_mount_root(dir: &Path) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if MOUNT_ROOTS.with(|m| m.borrow().contains(&canonical(dir))) {
        return true;
    }
    let Some(parent) = dir.parent() else {
        return true;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(dir), std::fs::metadata(parent)) {
            return a.dev() != b.dev();
        }
    }
    let _ = parent;
    false
}

/// Whether the absence of `recorded` (a folder that no longer holds the project) can be
/// trusted: walk up to the nearest ancestor that exists. It is unreachable (perhaps an
/// unmounted share, a disconnected drive) when that ancestor is a mount root, a mount base
/// (`/Volumes`, `/mnt`, …) or right below one (an empty mount point), or cannot be listed;
/// otherwise the folder (or a parent of it) was renamed or deleted, so the project moved.
fn reachable(recorded: &Path) -> bool {
    let Some(ancestor) = recorded.ancestors().skip(1).find(|a| a.exists()) else {
        return false; // nothing of the path exists: a missing drive or volume
    };
    if std::fs::read_dir(ancestor).is_err() || is_mount_root(ancestor) {
        return false;
    }
    let base = |p: &Path| MOUNT_BASES.iter().any(|b| p == Path::new(b));
    !(base(ancestor) || ancestor.parent().is_some_and(base))
}

/// The mount a project folder is on (`projectMount`, module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    /// The nearest mount root at or above the folder.
    root: PathBuf,
    /// Network storage (a share) by its file system's type, `Some(false)` a local volume,
    /// `None` when that could not be told (`storage_kind::is_network_fs`, never a guess).
    network: Option<bool>,
}

/// The mount `dir` is on: the nearest of `dir` and its ancestors (canonical) that is a mount
/// root. `None` only if none can be found.
fn mount_of(dir: &Path) -> Option<Mount> {
    let dir = canonical(dir);
    let root = dir.ancestors().find(|a| is_mount_root(a))?.to_path_buf();
    #[cfg(any(test, feature = "test-hooks"))]
    if crate::project_file::network_hook().is_some() {
        return Some(Mount {
            root,
            network: Some(true),
        });
    }
    let network = crate::storage_kind::is_network_fs(&root);
    Some(Mount { root, network })
}

/// Whether `mount` is still mounted: its root exists and is a mount root.
fn mounted(mount: &Mount) -> bool {
    mount.root.is_dir() && is_mount_root(&mount.root)
}

fn recorded_mount(conn: &Connection) -> Result<Option<Mount>, StoreError> {
    let Some(stored) = db::meta(conn, MOUNT_KEY)? else {
        return Ok(None);
    };
    let Ok(v) = serde_json::from_str::<Value>(&stored) else {
        return Ok(None);
    };
    Ok(v.get("root").and_then(decode_value).map(|root| Mount {
        root,
        network: v.get("network").and_then(Value::as_bool),
    }))
}

/// Refuses `project_dir` if the database belongs to another copy of the project, or to a
/// folder that cannot be reached to tell (module docs). `relocate`: the caller says the project
/// moved here. Reads only.
pub(crate) fn check(
    conn: &Connection,
    project_dir: &Path,
    folder: &dyn SegmentStore,
    id: &str,
    relocate: bool,
) -> Result<(), StoreError> {
    let Some(stored) = db::meta(conn, KEY)? else {
        return Ok(());
    };
    let Some(recorded) = decode(&stored) else {
        return Ok(());
    };
    if same_folder(&recorded, project_dir) {
        return Ok(());
    }
    let still_there = project_file::read_project_file_once(&recorded).is_ok_and(|f| f.id == id);
    let here = canonical(project_dir);
    if !still_there {
        let unmounted = recorded_mount(conn)?.filter(|m| !mounted(m));
        // Still what it says (review D2): whether the folder's parent can be reached.
        let parent_reachable = reachable(&recorded);
        if relocate
            || (unmounted.is_none() && parent_reachable && holds_newest_segments(conn, folder))
        {
            return Ok(()); // moved
        }
        return Err(unreachable(
            id,
            &recorded,
            &here,
            parent_reachable,
            unmounted.as_ref(),
        ));
    }
    Err(CoreError::new(
        "PROJECT_COPY",
        format!(
            "{} is a copy of the project at {}, which this server already uses",
            here.display(),
            recorded.display()
        ),
    )
    .with_details(json!({
        "projectId": id,
        "path": here.to_string_lossy(),
        "original": recorded.to_string_lossy(),
    }))
    .with_fix("open the original folder; to keep the copy as a separate project, create a new project and import its media")
    .into())
}

/// `PROJECT_ORIGINAL_UNREACHABLE`: the original at `recorded` cannot be reached to tell
/// whether `here` is a copy; `unmounted`: the share or drive it was on is not mounted (#52).
fn unreachable(
    id: &str,
    recorded: &Path,
    here: &Path,
    reachable: bool,
    unmounted: Option<&Mount>,
) -> StoreError {
    let relocate = "if the project really moved here, open this folder with relocate (`fin project open --relocate`, `project.open {relocate: true}`)";
    let (why, fix) = match unmounted {
        Some(m) => {
            let what = match m.network {
                Some(true) => "share",
                Some(false) => "drive",
                None => "volume",
            };
            let at = m.root.display();
            (
                format!("the {what} it is on ({at}) is not mounted"),
                format!("mount the {what} at {at} and open the original folder there; {relocate}"),
            )
        }
        None => (
            "it cannot be reached".to_string(),
            format!(
                "connect the drive or share that holds the original folder and open it there; {relocate}"
            ),
        ),
    };
    CoreError::new(
        "PROJECT_ORIGINAL_UNREACHABLE",
        format!(
            "this server uses project {id} at {}, but {why}, and {} may be a copy of it",
            recorded.display(),
            here.display()
        ),
    )
    .with_details(json!({
        "projectId": id,
        "path": here.to_string_lossy(),
        "original": recorded.to_string_lossy(),
        "originalParentReachable": reachable,
        "originalMount": unmounted.map(|m| m.root.to_string_lossy()),
        "originalMountNetwork": unmounted.map(|m| m.network),
    }))
    .with_fix(fix)
    .into()
}

/// Records `project_dir` as the project's folder (after [`check`] passed), with its mount.
pub(crate) fn record(conn: &Connection, project_dir: &Path) -> Result<(), StoreError> {
    db::set_meta(conn, KEY, &encode(&canonical(project_dir)))?;
    record_mount(conn, mount_of(project_dir))
}

fn record_mount(conn: &Connection, mount: Option<Mount>) -> Result<(), StoreError> {
    match mount {
        Some(m) => {
            let v = json!({ "root": encode_value(&m.root), "network": m.network });
            db::set_meta(conn, MOUNT_KEY, &v.to_string())
        }
        // An older mount would judge this folder by another place's (review D4).
        None => db::delete_meta(conn, MOUNT_KEY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta_db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .unwrap();
        c
    }

    /// Review D4: no mount found clears the recorded one rather than keep another place's.
    #[test]
    fn no_mount_clears_the_recorded_one() {
        let c = meta_db();
        let m = Mount {
            root: PathBuf::from("/srv/nas"),
            network: Some(true),
        };
        record_mount(&c, Some(m.clone())).unwrap();
        assert_eq!(recorded_mount(&c).unwrap(), Some(m));
        record_mount(&c, None).unwrap();
        assert_eq!(recorded_mount(&c).unwrap(), None);
    }

    /// Review D3: a share only when network storage was told positively; unknown is a volume.
    #[test]
    fn an_untold_mount_is_called_a_volume() {
        let words = |network| {
            let m = Mount {
                root: PathBuf::from("/srv/nas"),
                network,
            };
            let e = CoreError::from(unreachable(
                "p",
                Path::new("/srv/nas/p"),
                Path::new("/tmp/c"),
                true,
                Some(&m),
            ));
            (
                e.message,
                e.fix.unwrap(),
                e.details["originalMountNetwork"].clone(),
            )
        };
        let (msg, fix, net) = words(None);
        assert!(msg.contains("the volume it is on"), "{msg}");
        assert!(fix.starts_with("mount the volume at /srv/nas"), "{fix}");
        assert_eq!(net, Value::Null);
        assert!(words(Some(true)).1.starts_with("mount the share at"));
        assert!(words(Some(false)).1.starts_with("mount the drive at"));
        // D2: the parent's reachability is reported as given, not folded into the mount's.
        let e = CoreError::from(unreachable(
            "p",
            Path::new("/a"),
            Path::new("/b"),
            true,
            None,
        ));
        assert_eq!(e.details["originalParentReachable"], true);
    }

    #[test]
    fn paths_round_trip() {
        let p = PathBuf::from("/Volumes/NAS/Мой проект 1");
        assert_eq!(decode(&encode(&p)), Some(p));
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_round_trip() {
        use std::os::unix::ffi::OsStringExt;
        let p = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/\xff\xfe x".to_vec()));
        let e = encode(&p);
        assert!(e.contains("unix"), "{e}");
        assert_eq!(decode(&e), Some(p));
    }
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static MOUNT_ROOTS: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Test hook: on this thread, `dir` counts as a mount root (a share's mount base).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn mount_root_for_test(dir: &Path) {
    MOUNT_ROOTS.with(|m| m.borrow_mut().push(canonical(dir)));
}

/// Test hook: undoes [`mount_root_for_test`] for `dir` on this thread (the share is unmounted;
/// its mount point stays as a plain folder).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn unmount_for_test(dir: &Path) {
    let dir = canonical(dir);
    MOUNT_ROOTS.with(|m| m.borrow_mut().retain(|d| *d != dir));
}
