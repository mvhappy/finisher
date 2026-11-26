//! `server_id`'s instance-id rules (container id, DMI `product_uuid`).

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
    set_instance_for_test(None, Some("u1"));
    let first = server_identity(&data).unwrap();
    assert_eq!(first.renewed, None);
    // A cloned VM on the same files: the hypervisor's UUID differs (the image's machine id
    // is the same), and no container id is readable.
    set_instance_for_test(None, Some("u2"));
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
    set_instance_for_test(None, Some("u3"));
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

/// Owner (2026-11-21, spec 4 §4.9.7 question 9): inside a container, the host's machine id
/// and DMI UUID do not describe the server data, so on the same directory a container
/// whose host differs keeps the id and the origin records the new host.
#[test]
fn a_container_on_another_host_keeps_its_server_id() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    set_machine_id_for_test(Some("machine-1"));
    set_instance_for_test(Some("c1"), Some("u1"));
    let first = server_identity(&data).unwrap();
    // The same volume under a container on another host: new machine id and DMI UUID.
    set_machine_id_for_test(Some("machine-2"));
    set_instance_for_test(Some("c2"), Some("u2"));
    let next = server_identity(&data).unwrap();
    assert_eq!(
        (next.id.as_str(), next.renewed_reason),
        (first.id.as_str(), None)
    );
    let o = origin(&data);
    assert_eq!(
        (
            o["machine"].as_str(),
            o["container"].as_str(),
            o["productUuid"].as_str()
        ),
        (Some("machine-2"), Some("c2"), Some("u2"))
    );
    // Only the DMI UUID differs, still in a container: kept.
    set_instance_for_test(Some("c2"), Some("u3"));
    assert_eq!(server_identity(&data).unwrap().id, first.id);
    // The container id is no longer readable: a differing UUID renews again.
    set_instance_for_test(None, Some("u4"));
    assert_eq!(
        server_identity(&data).unwrap().renewed_reason,
        Some("otherInstance")
    );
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
    // Another machine outside a container renews; the renewed id records only what is
    // read now, not the source's values.
    set_instance_for_test(None, None);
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
    mark_shared(&data, &first.id).unwrap();
    assert!(data.join(SHARED_FILE).exists());
    let next = server_identity(&data).unwrap();
    assert_ne!(next.id, first.id);
    assert_eq!(next.renewed_reason, Some("sharedId"));
    assert!(next.renewed.unwrap().contains("another live server"));
    // The marker is kept for stores still open under the old id (#429 re-check).
    assert!(marked_shared(&data, &first.id));
    assert!(!marked_shared(&data, &next.id));
    let again = server_identity(&data).unwrap();
    assert_eq!((again.id.as_str(), again.renewed), (next.id.as_str(), None));
    // A second twin of the new id is listed beside the first.
    mark_shared(&data, &next.id).unwrap();
    assert!(marked_shared(&data, &first.id) && marked_shared(&data, &next.id));
    assert_eq!(
        server_identity(&data).unwrap().renewed_reason,
        Some("sharedId")
    );
}

/// A marker naming only an older id (the id was renewed since) renews nothing; a twin found
/// under the old id after the renewal marks the old id, never the fresh one.
#[test]
fn a_marker_for_an_older_id_renews_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let old = server_identity(&data).unwrap();
    mark_shared(&data, &old.id).unwrap();
    let newer = "01m6kvqb80p491nh8nfcg5bx1s";
    fs::write(data.join(SERVER_ID_FILE), format!("{newer}\n")).unwrap();
    let i = server_identity(&data).unwrap();
    assert_eq!((i.id.as_str(), i.renewed), (newer, None));
    mark_shared(&data, &old.id).unwrap();
    assert!(!marked_shared(&data, newer));
    assert_eq!(server_identity(&data).unwrap().renewed, None);
    // Marking a server data without an id marks nothing.
    let fresh = tmp.path().join("fresh");
    mark_shared(&fresh, &old.id).unwrap();
    assert!(!fresh.join(SHARED_FILE).exists());
}

#[test]
fn racing_opens_of_a_shared_id_mint_once() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let first = server_identity(&data).unwrap();
    mark_shared(&data, &first.id).unwrap();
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

/// #408: identities the tests give, for one server data.
fn ident(dir: &str, born: Option<&str>) {
    // One filesystem id per device number unless a test says otherwise.
    let fs = dir.split(':').nth(1).map(|d| format!("fs{d}"));
    crate::identity::set_dir_identity_for_test(Some(dir), born, fs.as_deref());
}

fn ident_fs(dir: &str, born: &str, fs: &str) {
    crate::identity::set_dir_identity_for_test(Some(dir), Some(born), Some(fs));
}

fn setup(container: Option<&str>) -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    set_machine_id_for_test(Some("machine-1"));
    set_instance_for_test(container, None);
    (tmp, data)
}

/// A volume re-attached on another node, or a reboot that renumbers devices: the device
/// number changes, the inode, birth time and filesystem id do not, and the id is kept (#408).
#[test]
fn a_renumbered_device_keeps_the_server_id() {
    let (_t, data) = setup(None);
    ident_fs("unix:1:100", "5", "ext4-uuid");
    let first = server_identity(&data).unwrap();
    ident_fs("unix:2:100", "5", "ext4-uuid");
    let next = server_identity(&data).unwrap();
    assert_eq!(
        (next.id.as_str(), next.renewed_reason),
        (first.id.as_str(), None)
    );
    assert_eq!(origin(&data)["dir"].as_str(), Some("unix:2:100"));
    // XFS: its filesystem id follows the device number, so a re-attach renews there.
    ident_fs("unix:3:100", "5", "xfs-dev3");
    assert_eq!(
        server_identity(&data).unwrap().renewed_reason,
        Some("otherDirectory")
    );
}

/// Two ext4 volume roots made in the same second share inode 2 and the birth time; a copy
/// from one to the other (or a Btrfs snapshot, whose inodes keep their birth times) is on
/// another filesystem and device, and is renewed (review of #408).
#[test]
fn a_copy_onto_another_filesystem_with_the_same_inode_and_birth_time_is_renewed() {
    let (_t, data) = setup(Some("c1"));
    ident_fs("unix:1:2", "5", "fs-a");
    let first = server_identity(&data).unwrap();
    ident_fs("unix:2:2", "5", "fs-b");
    let next = server_identity(&data).unwrap();
    assert_ne!(next.id, first.id);
    assert_eq!(next.renewed_reason, Some("otherDirectory"));
    // The copy's image mounted on the device number the source had: still another
    // filesystem (review of #408).
    ident_fs("unix:2:2", "5", "fs-c");
    assert_eq!(
        server_identity(&data).unwrap().renewed_reason,
        Some("otherDirectory")
    );
}

/// Volume roots share an inode number: a copy onto another volume's root has the same inode
/// and another birth time, so it is renewed.
#[test]
fn a_copy_with_the_same_inode_on_another_volume_is_renewed() {
    let (_t, data) = setup(Some("c1"));
    ident("unix:1:2", Some("5"));
    let first = server_identity(&data).unwrap();
    ident("unix:2:2", Some("9"));
    let next = server_identity(&data).unwrap();
    assert_ne!(next.id, first.id);
    assert_eq!(next.renewed_reason, Some("otherDirectory"));
    // The same directory with a new birth time but the same device: a restore in place.
    ident("unix:2:2", Some("11"));
    assert_eq!(
        server_identity(&data).unwrap().renewed_reason,
        Some("otherDirectory")
    );
}

/// An origin written before birth times keeps its id on the same directory, and records the
/// birth time from then on.
#[test]
fn an_origin_without_a_birth_time_fills_it_in_without_renewing() {
    let (_t, data) = setup(None);
    ident("unix:1:100", None);
    let first = server_identity(&data).unwrap();
    assert!(origin(&data).get("dirBorn").is_none());
    ident("unix:1:100", Some("5"));
    let next = server_identity(&data).unwrap();
    assert_eq!(
        (next.id.as_str(), next.renewed_reason),
        (first.id.as_str(), None)
    );
    assert_eq!(origin(&data)["dirBorn"].as_str(), Some("5"));
}

/// The upgrade that first records the birth time is often a pod moved to another node: a
/// legacy origin with the same inode on another device keeps the id inside a container, once;
/// after that the birth time decides.
#[test]
fn a_legacy_origin_in_a_container_survives_a_device_change_once() {
    let (_t, data) = setup(Some("c1"));
    ident("unix:1:100", None);
    let first = server_identity(&data).unwrap();
    ident("unix:2:100", Some("5"));
    let next = server_identity(&data).unwrap();
    assert_eq!(
        (next.id.as_str(), next.renewed_reason),
        (first.id.as_str(), None)
    );
    assert_eq!(origin(&data)["dirBorn"].as_str(), Some("5"));
    ident("unix:3:100", Some("7"));
    assert_eq!(
        server_identity(&data).unwrap().renewed_reason,
        Some("otherDirectory")
    );
}

/// Outside a container a legacy origin compares whole: another device renews.
#[test]
fn a_legacy_origin_outside_a_container_still_renews_on_another_device() {
    let (_t, data) = setup(None);
    ident("unix:1:100", None);
    let first = server_identity(&data).unwrap();
    ident("unix:2:100", Some("5"));
    let next = server_identity(&data).unwrap();
    assert_ne!(next.id, first.id);
    assert_eq!(next.renewed_reason, Some("otherDirectory"));
}

/// Without a birth time read now (a filesystem without one), device and inode decide as
/// before, and a recorded birth time is kept for a later readable read.
#[test]
fn without_a_birth_time_the_device_and_inode_decide() {
    let (_t, data) = setup(None);
    ident("unix:1:100", Some("5"));
    let first = server_identity(&data).unwrap();
    ident("unix:1:100", None);
    assert_eq!(server_identity(&data).unwrap().id, first.id);
    assert_eq!(origin(&data)["dirBorn"].as_str(), Some("5"));
    ident("unix:2:100", None);
    let next = server_identity(&data).unwrap();
    assert_eq!(next.renewed_reason, Some("otherDirectory"));
}

/// `fin server reset-id` (spec 4 §4.9.7 check 4): the current id is marked for renewal, and the
/// next open has a new id (`reset`), so a new device hash in every project; once only. A
/// server data without an id has nothing to reset.
#[test]
fn a_reset_id_is_renewed_once_at_the_next_open() {
    let tmp = tempfile::tempdir().unwrap();
    let fresh = tmp.path().join("fresh");
    assert_eq!(mark_reset(&fresh).unwrap(), None);
    assert!(!fresh.join(SERVER_ID_FILE).exists(), "no id minted");
    let data = tmp.path().join("data");
    let first = server_identity(&data).unwrap();
    assert_eq!(
        mark_reset(&data).unwrap().as_deref(),
        Some(first.id.as_str())
    );
    let next = server_identity(&data).unwrap();
    assert_ne!(next.id, first.id);
    assert_eq!(next.renewed_reason, Some("reset"));
    assert!(next.renewed.unwrap().contains("reset"));
    let p = "01jbcdefghjkmnpqrstvwxyz00";
    assert_ne!(
        crate::devices::device_hash(p, &first.id),
        crate::devices::device_hash(p, &next.id)
    );
    let again = server_identity(&data).unwrap();
    assert_eq!((again.id.as_str(), again.renewed), (next.id.as_str(), None));
    // Twice before an open: one renewal.
    mark_reset(&data).unwrap();
    mark_reset(&data).unwrap();
    let third = server_identity(&data).unwrap();
    assert_eq!(third.renewed_reason, Some("reset"));
    assert_eq!(server_identity(&data).unwrap().renewed, None);
}
