//! This server's identity (plan Decision 5): a lowercase ULID in `<server-data>/server-id`,
//! created on first use. Segment headers carry it as `writerId`; the lease (Task 9) names its
//! probe file after it.
//!
//! The file is written to a temp file (mode 0600 on unix), fsynced, then moved into place by
//! `fsio`'s no-replace rename (a hard link where supported, else the kernel's no-replace
//! rename): when two processes race on first use, one wins and both read the winner's id.
//!
//! # Clones ([`server_identity`])
//!
//! The server id belongs to the server-data directory (spec 4 §4.9.1). A copy of the server
//! data (`cp -a`, a backup restored beside the original, a cloned VM) must not be the same
//! server: it would take the original's lease as its own through the restart shortcut, and
//! the two would write in turns. So `server-id.origin` records, beside the id, the identity of
//! the server-data directory (`identity::dir_identity`, the one signal a copy cannot carry),
//! the OS machine id (`identity::machine_id`) and this process's instance where the OS has
//! one (`identity::instance`: on Linux the container id and the DMI `product_uuid`). The rules,
//! for values recorded and readable now:
//! - **The directory identity differs**: a copy, and a **new** id is minted (the reason
//!   reported); it follows like any other server. The word names what else differs:
//!   `otherMachine`, else `otherInstance` (container id or `product_uuid`), else
//!   `otherDirectory`. A server data moved to another filesystem gets a new id too,
//!   harmlessly.
//! - **Same directory, only the container id differs**: a recreated container (an image
//!   upgrade, a pod restart). The id is kept and the origin records the new container.
//! - **Same directory, the machine id or `product_uuid` differs**: kept when a container id
//!   is readable now (the host's identifiers do not describe a container's server data), and
//!   the origin records the new values; else renewed (`otherMachine`, else `otherInstance`;
//!   owner, 2026-11-21, spec 4 §4.9.7 question 9).
//!
//! Without a readable machine id or directory identity a clone cannot be told apart, so the
//! restart shortcut is off ([`ServerIdentity::shortcut_ok`]); an unreadable directory
//! identity compares as the same directory. The check runs under an OS lock on
//! `server-id.lock`, so racing processes of one server data mint at most once.
//!
//! The instance ids are optional, so their rules are exact:
//! - **Absent from the origin** (written by older code, or never readable): no evidence, no
//!   renewal. The values read now are filled in at this open, keeping the id.
//! - **Recorded, now unreadable** (`product_uuid` recorded as root, now run as a user; a
//!   container id under a cgroup namespace that hides it): no renewal, and the recorded
//!   value is kept in the origin, so a later readable read is still compared with it.
//! - **After a renewal** the origin records only what is read now: the source's values do not
//!   follow the new id.
//!
//! **The directory identity** (#408): device numbers are not stable (a volume re-attached on
//! another node, a reboot that renumbers devices), and volume roots share an inode number, so
//! on Linux the origin also records the directory's birth time (`dirBorn`) and filesystem id
//! (`dirFs`, `identity::DirOrigin`). With both recorded and read now, the directory differs
//! when its inode, birth time or filesystem id does, whatever the device number: a
//! re-attach keeps the id where the filesystem id is stable (ext4, Btrfs: derived from the
//! UUID), not on XFS (derived from the device). Plain `cp -a`, `rsync -a` and tar give a copy
//! a new birth time; a Btrfs snapshot or a copy between volume roots made in the same second
//! keeps inode and birth time but not the filesystem id. Tools that set birth times
//! (`rsync --crtimes` where supported, SMB, `debugfs`) can carry them, and a block-level
//! clone carries all three: the machine id, `product_uuid` and twin rules catch those.
//! Without them on either side (an origin from before them, a filesystem without birth
//! times, macOS, Windows) the identity compares whole, as before, with one migration
//! exception: a legacy origin whose inode matches on another device keeps the id while a
//! container id is readable (the upgrade that first records them is often itself a pod
//! moved to another node; a legacy copy between volume roots opened in a container is taken
//! for it).
//!
//! The directory identity and machine id are rewritten with what is read now; the birth
//! time and filesystem id, like the instance ids, keep their recorded values while they
//! cannot be read.
//!
//! # Twins ([`mark_shared`])
//!
//! Two live servers sharing one id (a clone run beside its source, found by a foreign claim
//! nonce) cannot be told apart from files. The server that finds it calls [`mark_shared`],
//! which adds the current id to `server-id.shared`; the next [`server_identity`] mints a new
//! id (`sharedId`) under the same lock. The marker is kept: stores still open under the old
//! id find it there ([`marked_shared`]), and a renewed id is not in it.
//!
//! # A copy is a new device ([`copied`])
//!
//! A copy-class renewal (`otherDirectory`, `otherMachine`, `sharedId`: the server data is a
//! copy, or runs beside its source) starts a new device (spec 4 §4.9.1, option B, and
//! §4.9.2 "Privacy"): the copy must not take what its source wrote as its own. The id it mints
//! is appended to `server-id.copied` under the lock. A database opened under a listed id drops
//! every other id from its `meta serverIds` before noting the current one
//! (`history::forget_past_server_ids`): no other id can have joined it while the copy's id is
//! current, so every one there is from before the copy. Applying it again is a no-op, so the
//! marker needs no per-database state: each database of the server data is cleared at its
//! first open under the copy's id, whenever that is. `otherInstance` (a recreated container or
//! VM on the same directory) and `reset` keep past ids, as before. A listed id is never minted
//! again, so the marker only grows, like the others.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use crate::{StoreError, fsio, names};

/// The file under the server data dir.
pub const SERVER_ID_FILE: &str = "server-id";

/// Reads `<server_data>/server-id`, creating it (and `server_data`) on first use.
/// A file that does not hold a ULID is `IO_ERROR` (`InvalidData`): replacing it would give the
/// server a new identity behind the user's back.
pub fn server_id(server_data: &Path) -> Result<String, StoreError> {
    server_identity(server_data).map(|i| i.id)
}

/// This server's id, renewed when the server data is a clone (module docs).
///
/// Its fields are private: only [`server_identity`] makes one that may serve the restart
/// shortcut ([`ServerIdentity::shortcut_ok`]), so holding one that does proves the copy-class
/// renewal ran (`lease::BeatLock::after_renewal`, the restart shortcut's order). The crate's
/// other paths (a rebuild) make one without it ([`ServerIdentity::without_shortcut`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerIdentity {
    id: String,
    renewed: Option<String>,
    renewed_reason: Option<&'static str>,
    shortcut_ok: bool,
}

impl ServerIdentity {
    /// `id` as read, not renewed, never serving the restart shortcut.
    pub(crate) fn without_shortcut(id: String) -> ServerIdentity {
        ServerIdentity {
            id,
            renewed: None,
            renewed_reason: None,
            shortcut_ok: false,
        }
    }

    /// The server id (after any renewal).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Why the id was just renewed (the server data is a copy, or moved machines).
    pub fn renewed(&self) -> Option<&str> {
        self.renewed.as_deref()
    }

    /// The same as a closed word (`otherMachine`, `otherInstance`, `otherDirectory`,
    /// `sharedId` or `reset`), for audit rows.
    pub fn renewed_reason(&self) -> Option<&'static str> {
        self.renewed_reason
    }

    /// A clone would have been detected: the directory identity and machine id are known.
    pub fn shortcut_ok(&self) -> bool {
        self.shortcut_ok
    }
}

const ORIGIN_FILE: &str = "server-id.origin";
/// The twin marker ([`mark_shared`]): the id found shared, renewed at the next open.
const SHARED_FILE: &str = "server-id.shared";
/// The reset marker ([`mark_reset`]): the id the user reset, renewed at the next open.
const RESET_FILE: &str = "server-id.reset";
/// The copy marker ([`copied`]): the ids a copy-class renewal minted.
const COPIED_FILE: &str = "server-id.copied";

/// The renewal words that start a new device (module docs, [`copied`]).
const COPY_CLASS: [&str; 3] = ["otherDirectory", "otherMachine", "sharedId"];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Origin {
    server_id: String,
    dir: Option<String>,
    /// The directory's birth time ([`crate::identity::dir_born`]); absent in origins written
    /// before it (#408).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dir_born: Option<String>,
    /// The filesystem id ([`crate::identity::DirOrigin::fs`]), recorded with `dir_born`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dir_fs: Option<String>,
    machine: Option<String>,
    /// Absent in origins written before instance ids (module docs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    container: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    product_uuid: Option<String>,
}

/// Each closed renewal word and the message shown with it.
fn renewal_message(reason: &str) -> &'static str {
    match reason {
        "otherMachine" => {
            "the server data was made on another machine (a copy or a cloned machine): this is a new server"
        }
        "otherInstance" => {
            "the server data was made in another container or virtual machine (a clone): this is a new server"
        }
        "sharedId" => {
            "another live server was found using this server id (a clone running at the same time): this is a new server"
        }
        "reset" => "the server id was reset (fin server reset-id): this is a new server",
        _ => {
            "the server data directory is not the one this server id was made in (a copy, or moved to another disk): this is a new server"
        }
    }
}

/// Takes the OS lock on `server-id.lock` (creating `server_data`), held while the guard lives.
fn lock(server_data: &Path) -> Result<std::fs::File, StoreError> {
    fs::create_dir_all(server_data).map_err(StoreError::io(server_data))?;
    let lock_path = server_data.join("server-id.lock");
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(StoreError::io(&lock_path))?;
    let _ = lock.lock(); // best effort: without it, only racing first uses could both mint
    Ok(lock)
}

/// [`server_id`], checking that the server data is the one the id was made in (module docs).
pub fn server_identity(server_data: &Path) -> Result<ServerIdentity, StoreError> {
    let _lock = lock(server_data)?;
    let mut id = read_or_create(server_data)?;
    let here = crate::identity::dir_origin(server_data);
    let dir = here.dir.clone();
    let machine = crate::identity::machine_id();
    let instance = crate::identity::instance();
    let origin_path = server_data.join(ORIGIN_FILE);
    let origin: Option<Origin> = fs::read(&origin_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let shared_path = server_data.join(SHARED_FILE);
    // Any line naming the current id renews it (the marker lists every id found shared).
    let shared = fs::read_to_string(&shared_path)
        .ok()
        .map(|s| s.lines().any(|l| l.trim() == id));
    // Only a value recorded and read now, and different, tells a clone.
    let differs = |then: &Option<String>, now: &Option<String>| {
        then.is_some() && now.is_some() && then != now
    };
    let clone = origin.as_ref().filter(|o| o.server_id == id).and_then(|o| {
        let machine_differs = differs(&o.machine, &machine);
        let uuid_differs = differs(&o.product_uuid, &instance.product_uuid);
        if dir_differs(o, &here, instance.container.is_some()) {
            // A copy: the instance values only name the reason.
            Some(if machine_differs {
                "otherMachine"
            } else if uuid_differs || differs(&o.container, &instance.container) {
                "otherInstance"
            } else {
                "otherDirectory"
            })
        } else if (machine_differs || uuid_differs) && instance.container.is_none() {
            // Owner (2026-11-21, spec 4 §4.9.7 question 9): on the same directory, a machine id
            // or DMI UUID that differs outside a container (a cloned disk image, a reinstall or
            // a moved disk) renews. Inside one (a container id readable now) they describe the
            // host, not the server data, and the id is kept.
            Some(if machine_differs {
                "otherMachine"
            } else {
                "otherInstance"
            })
        } else {
            // A container id that differs alone is a recreated container, and a container on
            // another host keeps it too: the id is kept, and the origin below records the new
            // values.
            None
        }
    });
    let reset = fs::read_to_string(server_data.join(RESET_FILE))
        .is_ok_and(|s| s.lines().any(|l| l.trim() == id));
    let renewed_reason = clone
        .or((shared == Some(true)).then_some("sharedId"))
        .or(reset.then_some("reset"));
    if renewed_reason.is_some() {
        id = ulid::Ulid::new().to_string().to_ascii_lowercase();
        let path = server_data.join(SERVER_ID_FILE);
        crate::paths::write_atomic(&path, format!("{id}\n").as_bytes())
            .map_err(StoreError::io(&path))?;
        if renewed_reason.is_some_and(|r| COPY_CLASS.contains(&r)) {
            append_line(&server_data.join(COPIED_FILE), &id)?;
        }
    }
    // An instance value now unreadable keeps the one recorded for this id; a new id records
    // only what is read now.
    let kept = origin.as_ref().filter(|o| o.server_id == id);
    let keep = |now: Option<String>, then: fn(&Origin) -> &Option<String>| {
        now.or_else(|| kept.and_then(|o| then(o).clone()))
    };
    let now = Origin {
        server_id: id.clone(),
        dir: dir.clone(),
        dir_born: keep(here.born.clone(), |o| &o.dir_born),
        dir_fs: keep(here.fs.clone(), |o| &o.dir_fs),
        machine: machine.clone(),
        container: keep(instance.container, |o| &o.container),
        product_uuid: keep(instance.product_uuid, |o| &o.product_uuid),
    };
    if origin.as_ref() != Some(&now) {
        let bytes = serde_json::to_vec(&now)?;
        crate::paths::write_atomic(&origin_path, &bytes).map_err(StoreError::io(&origin_path))?;
    }
    Ok(ServerIdentity {
        id,
        renewed: renewed_reason.map(|r| renewal_message(r).to_string()),
        renewed_reason,
        shortcut_ok: dir.is_some() && machine.is_some(),
    })
}

/// The device and inode of a `unix:<dev>:<ino>` directory identity.
fn unix_parts(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("unix:")?.split_once(':')
}

/// Whether the server data is another directory than the one origin `o` recorded (module
/// docs, #408). With a birth time and a filesystem id on both sides, the inode, birth time
/// and filesystem id decide, and the device number is ignored (a re-attached volume, a
/// renumbering reboot): another filesystem id differs even on the same device number (an
/// image mounted where another was). Without them, the recorded
/// identity compares whole, except that a legacy origin (no birth time yet) with the same
/// inode on another device keeps the id inside a container (a migration trade-off: the
/// upgrade's own pod restart may have moved the volume, and a copy of a legacy server data
/// between volume roots, opened in a container, is taken for it).
fn dir_differs(o: &Origin, here: &crate::identity::DirOrigin, in_container: bool) -> bool {
    let (Some(then), Some(now)) = (&o.dir, &here.dir) else {
        return false;
    };
    let (Some((_, ino0)), Some((_, ino1))) = (unix_parts(then), unix_parts(now)) else {
        return then != now;
    };
    match (&o.dir_born, &here.born, &o.dir_fs, &here.fs) {
        (Some(b0), Some(b1), Some(f0), Some(f1)) => ino0 != ino1 || b0 != b1 || f0 != f1,
        (None, Some(_), _, _) if ino0 == ino1 && in_container => false,
        (Some(b0), Some(b1), _, _) if b0 != b1 => true,
        _ => then != now,
    }
}

/// Records that this server's current id is shared with another live server (spec §4.9.1
/// "Twins detected at run time"): the next [`server_identity`] renews it (`sharedId`). The
/// marker lists every id found shared, one per line, rewritten atomically under the
/// `server-id.lock` and never removed: a store still open under an old id (another project
/// of this server data, or a database rebuilt) keeps finding its id there after another open
/// renewed it (#429 re-check). `id` is the id the detecting store runs under, not the one
/// on disk now (another open may have renewed it since: the fresh id is not shared). No
/// id file yet, no marker.
pub(crate) fn mark_shared(server_data: &Path, id: &str) -> Result<(), StoreError> {
    if !server_data.join(SERVER_ID_FILE).exists() {
        return Ok(());
    }
    let _lock = lock(server_data)?;
    append_line(&server_data.join(SHARED_FILE), id)
}

/// Marks this server data's current id for renewal at the next open (`fin server reset-id`,
/// spec 4 §4.9.7 check 4): the next [`server_identity`] mints a new id (`reset`), so every
/// project sees a new device hash. Like [`mark_shared`]'s, the marker lists ids, one per line,
/// under the `server-id.lock`; an id it lists is renewed once, a fresh one is not in it. The
/// marker only grows, never pruned: harmless, since an id is minted once, so a listed id never
/// comes back as the current one, and a server data reset a few times lists a few ids. The
/// caller makes sure no server runs on this server data. No id file yet: nothing to reset
/// (`None`); otherwise the id marked.
pub fn mark_reset(server_data: &Path) -> Result<Option<String>, StoreError> {
    if !server_data.join(SERVER_ID_FILE).exists() {
        return Ok(None);
    }
    let _lock = lock(server_data)?;
    let path = server_data.join(SERVER_ID_FILE);
    let id = read(&path).map_err(StoreError::io(&path))?;
    append_line(&server_data.join(RESET_FILE), &id)?;
    Ok(Some(id))
}

/// Whether `id` was minted by a copy-class renewal (module docs): a database opened under it
/// keeps no server id from before the copy.
pub(crate) fn copied(server_data: &Path, id: &str) -> bool {
    fs::read_to_string(server_data.join(COPIED_FILE))
        .is_ok_and(|s| s.lines().any(|l| l.trim() == id))
}

/// Appends `id` as a line of `marker` (rewritten atomically), unless it is there; the caller
/// holds the `server-id.lock`.
fn append_line(marker: &Path, id: &str) -> Result<(), StoreError> {
    let mut ids = fs::read_to_string(marker).unwrap_or_default();
    if ids.lines().any(|l| l.trim() == id) {
        return Ok(());
    }
    if !ids.is_empty() && !ids.ends_with('\n') {
        ids.push('\n');
    }
    ids.push_str(&format!("{id}\n"));
    crate::paths::write_atomic(marker, ids.as_bytes()).map_err(StoreError::io(marker))
}

/// Whether [`mark_shared`] listed `id`: a twin's other projects, and a database rebuilt
/// since, refuse as the one that found it (#429 review).
pub(crate) fn marked_shared(server_data: &Path, id: &str) -> bool {
    fs::read_to_string(server_data.join(SHARED_FILE))
        .is_ok_and(|s| s.lines().any(|l| l.trim() == id))
}

fn read_or_create(server_data: &Path) -> Result<String, StoreError> {
    let path = server_data.join(SERVER_ID_FILE);
    let io = StoreError::io(&path);
    match read(&path) {
        Ok(id) => return Ok(id),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(io(e)),
    }
    fs::create_dir_all(server_data).map_err(StoreError::io(server_data))?;
    let id = ulid::Ulid::new().to_string().to_ascii_lowercase();
    let _ = fs::create_dir_all(server_data);
    match create(server_data, &path, &id) {
        Ok(()) => Ok(id),
        // Another process created it first: its id wins.
        Err(e) if e.kind() == ErrorKind::AlreadyExists => read(&path).map_err(io),
        Err(e) => Err(io(e)),
    }
}

fn read(path: &Path) -> io::Result<String> {
    let text = fs::read_to_string(path)?;
    let id = text.trim();
    if id.len() == 26 && ulid::Ulid::from_string(id).is_ok() {
        Ok(id.to_ascii_lowercase())
    } else {
        Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("{} does not hold a ULID", path.display()),
        ))
    }
}

fn create(dir: &Path, path: &Path, id: &str) -> io::Result<()> {
    let tmp = dir.join(names::temp_name());
    let result = (|| {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(format!("{id}\n").as_bytes())?;
        fsio::sync_file(&file)?;
        drop(file);
        fsio::rename_noreplace(&tmp, path)?;
        fsio::sync_dir(dir)
    })();
    let _ = fs::remove_file(&tmp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_id_is_stable() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let a = server_id(&data).unwrap();
        assert_eq!(a.len(), 26);
        assert_eq!(a, a.to_ascii_lowercase());
        assert_eq!(server_id(&data).unwrap(), a);
        let leftovers: Vec<_> = fs::read_dir(&data)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with(".~fin-"))
            .collect();
        assert!(leftovers.is_empty(), "no temp file is left: {leftovers:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(data.join(SERVER_ID_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn damaged_server_id_is_an_error_not_a_new_identity() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(SERVER_ID_FILE), "not a ulid").unwrap();
        assert_eq!(server_id(tmp.path()).unwrap_err().code(), "IO_ERROR");
    }
}

#[cfg(test)]
mod clone_tests {
    use super::*;
    use crate::identity::set_machine_id_for_test;

    #[test]
    fn another_machine_or_directory_mints_a_new_id() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        // Not a container: a machine id that differs on the same directory renews.
        crate::identity::set_instance_for_test(None, None);
        let first = server_identity(&data).unwrap();
        assert!(first.renewed.is_none() && first.shortcut_ok);
        assert_eq!(server_identity(&data).unwrap(), first, "stable");
        // The same files on a cloned machine.
        set_machine_id_for_test(Some("machine-2"));
        let clone = server_identity(&data).unwrap();
        assert_ne!(clone.id, first.id);
        assert!(clone.renewed.unwrap().contains("another machine"));
        assert_eq!(server_identity(&data).unwrap().renewed, None, "once");
        // A copy of the directory on the same machine.
        let copy = tmp.path().join("copy");
        fs::create_dir(&copy).unwrap();
        for f in [SERVER_ID_FILE, ORIGIN_FILE] {
            fs::copy(data.join(f), copy.join(f)).unwrap();
        }
        let c = server_identity(&copy).unwrap();
        assert_ne!(c.id, server_id(&data).unwrap());
        assert!(c.renewed.is_some());
        // Unknown machine id: nothing to compare, so no restart shortcut.
        set_machine_id_for_test(None);
        assert!(!server_identity(&data).unwrap().shortcut_ok);
    }

    /// A copy-class renewal lists the id it mints in `server-id.copied`; a reset does not.
    #[test]
    fn only_a_copy_class_renewal_marks_the_id_copied() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        crate::identity::set_instance_for_test(None, None);
        let first = server_identity(&data).unwrap();
        assert!(!copied(&data, &first.id));
        set_machine_id_for_test(Some("machine-2"));
        let moved = server_identity(&data).unwrap();
        assert_eq!(moved.renewed_reason, Some("otherMachine"));
        assert!(copied(&data, &moved.id) && !copied(&data, &first.id));
        mark_reset(&data).unwrap();
        let reset = server_identity(&data).unwrap();
        assert_eq!(reset.renewed_reason, Some("reset"));
        assert!(!copied(&data, &reset.id) && copied(&data, &moved.id));
        set_machine_id_for_test(None);
    }

    #[test]
    fn a_server_data_from_before_the_origin_file_keeps_its_id() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join(SERVER_ID_FILE),
            "01m6kvqb80p491nh8nfcg5bx1s\n",
        )
        .unwrap();
        let i = server_identity(tmp.path()).unwrap();
        assert_eq!(
            (i.id.as_str(), i.renewed),
            ("01m6kvqb80p491nh8nfcg5bx1s", None)
        );
    }
}

#[cfg(test)]
#[path = "server_id_instance_tests.rs"]
mod instance_tests;
