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
//! - **Same directory, the machine id or `product_uuid` differs**: renewed (`otherMachine`,
//!   else `otherInstance`), pending an owner question (spec 4 §4.9.7).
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
//! The directory identity and machine id are rewritten with what is read now.
//!
//! # Twins ([`mark_shared`])
//!
//! Two live servers sharing one id (a clone run beside its source, found by a foreign claim
//! nonce) cannot be told apart from files. The server that finds it calls [`mark_shared`],
//! which writes `server-id.shared` holding the current id; the next [`server_identity`] mints
//! a new id (`sharedId`) under the same lock, then removes the marker. A marker naming another
//! id (a crash after the new id was written) is removed without renewing again.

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerIdentity {
    pub id: String,
    /// Why the id was just renewed (the server data is a copy, or moved machines).
    pub renewed: Option<String>,
    /// The same as a closed word (`otherMachine`, `otherInstance`, `otherDirectory` or
    /// `sharedId`), for audit rows.
    pub renewed_reason: Option<&'static str>,
    /// A clone would have been detected: the directory identity and machine id are known.
    pub shortcut_ok: bool,
}

const ORIGIN_FILE: &str = "server-id.origin";
/// The twin marker ([`mark_shared`]): the id found shared, renewed at the next open.
const SHARED_FILE: &str = "server-id.shared";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Origin {
    server_id: String,
    dir: Option<String>,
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
    let dir = crate::identity::dir_identity(server_data);
    let machine = crate::identity::machine_id();
    let instance = crate::identity::instance();
    let origin_path = server_data.join(ORIGIN_FILE);
    let origin: Option<Origin> = fs::read(&origin_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let shared_path = server_data.join(SHARED_FILE);
    let shared = fs::read_to_string(&shared_path)
        .ok()
        .map(|s| s.trim() == id);
    // Only a value recorded and read now, and different, tells a clone.
    let differs = |then: &Option<String>, now: &Option<String>| {
        then.is_some() && now.is_some() && then != now
    };
    let clone = origin.as_ref().filter(|o| o.server_id == id).and_then(|o| {
        let machine_differs = differs(&o.machine, &machine);
        let uuid_differs = differs(&o.product_uuid, &instance.product_uuid);
        if differs(&o.dir, &dir) {
            // A copy: the instance values only name the reason.
            Some(if machine_differs {
                "otherMachine"
            } else if uuid_differs || differs(&o.container, &instance.container) {
                "otherInstance"
            } else {
                "otherDirectory"
            })
        } else if machine_differs || uuid_differs {
            // Owner question (2026-11-20): on the same directory, a machine id or DMI UUID that
            // differs (a cloned disk image, a reinstall or a moved disk) still renews, as
            // before; spec 4 §4.9.7 asks whether to keep the id instead.
            Some(if machine_differs {
                "otherMachine"
            } else {
                "otherInstance"
            })
        } else {
            // A container id that differs alone is a recreated container: the id is kept, and
            // the origin below records the new container.
            None
        }
    });
    let renewed_reason = clone.or((shared == Some(true)).then_some("sharedId"));
    if renewed_reason.is_some() {
        id = ulid::Ulid::new().to_string().to_ascii_lowercase();
        let path = server_data.join(SERVER_ID_FILE);
        crate::paths::write_atomic(&path, format!("{id}\n").as_bytes())
            .map_err(StoreError::io(&path))?;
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
        machine: machine.clone(),
        container: keep(instance.container, |o| &o.container),
        product_uuid: keep(instance.product_uuid, |o| &o.product_uuid),
    };
    if origin.as_ref() != Some(&now) {
        let bytes = serde_json::to_vec(&now)?;
        crate::paths::write_atomic(&origin_path, &bytes).map_err(StoreError::io(&origin_path))?;
    }
    if shared.is_some() {
        // The marker goes last: left behind, it names an id that is no longer this one.
        let _ = fs::remove_file(&shared_path);
    }
    Ok(ServerIdentity {
        id,
        renewed: renewed_reason.map(|r| renewal_message(r).to_string()),
        renewed_reason,
        shortcut_ok: dir.is_some() && machine.is_some(),
    })
}

/// Records that this server's current id is shared with another live server (spec §4.9.1
/// "Twins detected at run time"): the next [`server_identity`] renews it (`sharedId`). The
/// marker holds the id, written atomically under the `server-id.lock`; no id yet, no marker.
pub(crate) fn mark_shared(server_data: &Path) -> Result<(), StoreError> {
    let path = server_data.join(SERVER_ID_FILE);
    if !path.exists() {
        return Ok(());
    }
    let _lock = lock(server_data)?;
    let id = match read(&path) {
        Ok(id) => id,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(StoreError::io(&path)(e)),
    };
    let marker = server_data.join(SHARED_FILE);
    crate::paths::write_atomic(&marker, format!("{id}\n").as_bytes())
        .map_err(StoreError::io(&marker))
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
mod instance_tests {
    use super::*;
    use crate::identity::{set_instance_for_test, set_machine_id_for_test};

    fn origin(data: &Path) -> serde_json::Value {
        serde_json::from_slice(&fs::read(data.join(ORIGIN_FILE)).unwrap()).unwrap()
    }

    #[test]
    fn another_vm_instance_or_machine_mints_a_new_id() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        set_instance_for_test(Some("c1"), Some("u1"));
        let first = server_identity(&data).unwrap();
        assert_eq!(first.renewed, None);
        // A cloned VM on the same files: the hypervisor's UUID differs (the image's machine id
        // is the same).
        set_instance_for_test(Some("c1"), Some("u2"));
        let vm = server_identity(&data).unwrap();
        assert_ne!(vm.id, first.id);
        assert_eq!(vm.renewed_reason, Some("otherInstance"));
        assert!(
            vm.renewed
                .unwrap()
                .contains("another container or virtual machine")
        );
        assert_eq!(server_identity(&data).unwrap().renewed, None, "once");
        // Another machine as well: that word wins.
        set_machine_id_for_test(Some("machine-2"));
        set_instance_for_test(Some("c3"), Some("u3"));
        assert_eq!(
            server_identity(&data).unwrap().renewed_reason,
            Some("otherMachine")
        );
    }

    /// The server id belongs to the server-data directory: a new container on the same
    /// directory (an image upgrade, a pod restart) keeps it, and the origin names the new one.
    #[test]
    fn a_recreated_container_keeps_its_server_id() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        set_instance_for_test(Some("c1"), Some("u1"));
        let first = server_identity(&data).unwrap();
        set_instance_for_test(Some("c2"), Some("u1"));
        let next = server_identity(&data).unwrap();
        assert_eq!(
            (next.id.as_str(), next.renewed.as_deref()),
            (first.id.as_str(), None)
        );
        assert_eq!(next.renewed_reason, None);
        assert_eq!(origin(&data)["container"].as_str(), Some("c2"));
        assert_eq!(server_identity(&data).unwrap(), next, "stable");
    }

    /// Copies `server-id` and its origin to a new directory `name` beside `data`.
    fn copy_of(data: &Path, name: &str) -> std::path::PathBuf {
        let copy = data.parent().unwrap().join(name);
        fs::create_dir(&copy).unwrap();
        for f in [SERVER_ID_FILE, ORIGIN_FILE] {
            fs::copy(data.join(f), copy.join(f)).unwrap();
        }
        copy
    }

    #[test]
    fn a_copied_data_dir_in_another_container_is_renewed() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        set_instance_for_test(Some("c1"), Some("u1"));
        let first = server_identity(&data).unwrap();
        let copy = copy_of(&data, "copy");
        set_instance_for_test(Some("c2"), Some("u1"));
        let c = server_identity(&copy).unwrap();
        assert_ne!(c.id, first.id);
        assert_eq!(c.renewed_reason, Some("otherInstance"));
        assert_eq!(origin(&copy)["container"].as_str(), Some("c2"));
    }

    #[test]
    fn a_copied_data_dir_alone_is_renewed() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        set_instance_for_test(Some("c1"), Some("u1"));
        let first = server_identity(&data).unwrap();
        let copy = copy_of(&data, "copy");
        let c = server_identity(&copy).unwrap();
        assert_ne!(c.id, first.id);
        assert_eq!(c.renewed_reason, Some("otherDirectory"));
        assert!(
            c.renewed
                .unwrap()
                .contains("not the one this server id was made in")
        );
        assert_eq!(
            server_identity(&data).unwrap(),
            first,
            "the source keeps its id"
        );
    }

    #[test]
    fn an_origin_from_before_instance_ids_fills_them_in_without_renewing() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        set_instance_for_test(None, None);
        let first = server_identity(&data).unwrap();
        let o = origin(&data);
        assert!(
            o.get("container").is_none() && o.get("productUuid").is_none(),
            "{o}"
        );
        set_instance_for_test(Some("c1"), Some("u1"));
        let next = server_identity(&data).unwrap();
        assert_eq!(
            (next.id.as_str(), next.renewed.as_deref()),
            (first.id.as_str(), None)
        );
        let o = origin(&data);
        assert_eq!(
            (o["container"].as_str(), o["productUuid"].as_str()),
            (Some("c1"), Some("u1"))
        );
    }

    #[test]
    fn a_recorded_value_now_unreadable_neither_renews_nor_is_forgotten() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        set_machine_id_for_test(Some("machine-1"));
        set_instance_for_test(Some("c1"), Some("u1"));
        let first = server_identity(&data).unwrap();
        // Recorded as root, now run as a user: the DMI file is unreadable.
        set_instance_for_test(Some("c1"), None);
        assert_eq!(server_identity(&data).unwrap(), first);
        assert_eq!(origin(&data)["productUuid"].as_str(), Some("u1"), "kept");
        set_instance_for_test(None, None);
        assert_eq!(server_identity(&data).unwrap(), first);
        assert_eq!(origin(&data)["container"].as_str(), Some("c1"), "kept");
        // Readable again and different on the same directory: a recreated container keeps
        // the id, records the new container and still keeps the unreadable UUID.
        set_instance_for_test(Some("c2"), None);
        assert_eq!(server_identity(&data).unwrap(), first);
        assert_eq!(origin(&data)["container"].as_str(), Some("c2"));
        assert_eq!(origin(&data)["productUuid"].as_str(), Some("u1"), "kept");
        // Another machine renews; the renewed id records only what is read now, not the
        // source's values.
        set_machine_id_for_test(Some("machine-2"));
        let clone = server_identity(&data).unwrap();
        assert_eq!(clone.renewed_reason, Some("otherMachine"));
        assert!(
            origin(&data).get("productUuid").is_none(),
            "{}",
            origin(&data)
        );
        set_instance_for_test(Some("c2"), Some("u9"));
        assert_eq!(server_identity(&data).unwrap().renewed, None);
    }

    #[test]
    fn a_shared_id_is_renewed_once_at_the_next_open() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let first = server_identity(&data).unwrap();
        mark_shared(&data).unwrap();
        assert!(data.join(SHARED_FILE).exists());
        let next = server_identity(&data).unwrap();
        assert_ne!(next.id, first.id);
        assert_eq!(next.renewed_reason, Some("sharedId"));
        assert!(next.renewed.unwrap().contains("another live server"));
        assert!(!data.join(SHARED_FILE).exists(), "the marker is removed");
        let again = server_identity(&data).unwrap();
        assert_eq!((again.id, again.renewed), (next.id, None));
    }

    /// A crash after the new id was written but before the marker went: the marker names an
    /// id that is no longer this server's, so it is dropped without a second renewal.
    #[test]
    fn a_marker_for_an_older_id_is_dropped_without_renewing() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        server_identity(&data).unwrap();
        mark_shared(&data).unwrap();
        let newer = "01m6kvqb80p491nh8nfcg5bx1s";
        fs::write(data.join(SERVER_ID_FILE), format!("{newer}\n")).unwrap();
        let i = server_identity(&data).unwrap();
        assert_eq!((i.id.as_str(), i.renewed), (newer, None));
        assert!(!data.join(SHARED_FILE).exists());
        // Marking a server data without an id marks nothing.
        let fresh = tmp.path().join("fresh");
        mark_shared(&fresh).unwrap();
        assert!(!fresh.join(SHARED_FILE).exists());
    }

    #[test]
    fn racing_opens_of_a_shared_id_mint_once() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let first = server_identity(&data).unwrap();
        mark_shared(&data).unwrap();
        let barrier = std::sync::Barrier::new(8);
        let results: Vec<ServerIdentity> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        server_identity(&data).unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let renewed = results.iter().filter(|r| r.renewed.is_some()).count();
        assert_eq!(renewed, 1, "{results:?}");
        assert!(
            results
                .iter()
                .all(|r| r.id == results[0].id && r.id != first.id)
        );
    }
}
