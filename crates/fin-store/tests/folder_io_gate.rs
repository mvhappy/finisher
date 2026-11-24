//! A ratchet on direct project-folder I/O (#326, arch D55; plan
//! `docs/superpowers/plans/2026-11-23-arch-store-seam.md` Task 1).
//!
//! Every non-test source file of `fin-store` is scanned for what touches a filesystem: any
//! `std::fs` or `crate::fsio` item (called or passed as a value; `fsio::is_transient` is pure),
//! `File::{open,create,create_new,options}`, `OpenOptions::new`, `fs::Metadata`, and the
//! methods `.exists()`, `.try_exists()`, `.is_file()`, `.is_dir()`, `.is_symlink()`,
//! `.metadata()`, `.file_type()`, `.canonicalize()`, `.read_dir(`; and the crate's wrappers
//! around them used outside their own module (`reserved::{no_links, dot_is_dir, subdirs}`,
//! `project_file::{read_project_file, read_project_file_once, write}`, `paths::write_atomic`,
//! `scan::{scan, stat_now, refresh_listing}`, `.scan_for(`). Each file's `use` items are
//! resolved, so an imported (or aliased) name is counted where it is used; a glob import from
//! one of those modules fails the gate. Each call site is counted per file and enclosing `fn`
//! (a signature's types count for its fn) and compared with [`ALLOWED`], where it is classed
//! by what it touches: the project folder ([`Class::Folder`], moving behind `SegmentStore`),
//! the lease's own files ([`Class::Lease`], moving behind `LeaseAuthority`), server data
//! ([`Class::ServerData`]) or the local implementation's own primitives
//! ([`Class::LocalImpl`]).
//!
//! A count that rises, or a call site that appears, fails: folder I/O goes through
//! `SegmentStore`. A count that falls fails too, so the table is lowered as the calls move.
//! The gate is a ratchet, not the proof of coverage (that is the seam tests').

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum Class {
    /// Table A: Finisher's own files in the project folder.
    Folder,
    /// Table B: the lease's files.
    Lease,
    /// Table C: the database and server data.
    ServerData,
    /// Table C: the primitives and classification the local implementation is made of.
    LocalImpl,
}

use Class::*;

/// `(file under src/, enclosing fn, call, count, class)`. `<module>` is code outside any fn.
/// One call site may have two rows of different classes (`create.rs` `create_with` makes the
/// project folder and the database directory); their counts add up.
#[rustfmt::skip]
const ALLOWED: &[(&str, &str, &str, usize, Class)] = &[
    ("backup.rs", "backup_to", "File::options", 1, ServerData),
    ("backup.rs", "backup_to", "fs::remove_file", 1, ServerData),
    ("backup.rs", "backup_to", "fsio::rename_noreplace", 1, ServerData),
    ("backup.rs", "backup_to", "fsio::sync_dir", 1, ServerData),
    ("backup.rs", "backup_to", "fsio::sync_file", 1, ServerData),
    ("backup.rs", "daily", ".exists", 1, ServerData),
    ("backup.rs", "daily", "fs::create_dir_all", 1, ServerData),
    ("backup.rs", "daily", "fs::remove_file", 1, ServerData),
    ("backup.rs", "pre_migration", ".exists", 1, ServerData),
    ("backup.rs", "pre_migration", "fs::create_dir_all", 1, ServerData),
    ("backup.rs", "prune", "fs::read_dir", 1, ServerData),
    ("backup.rs", "prune", "fs::remove_file", 1, ServerData),
    ("backup.rs", "remove_stale_temps", ".metadata", 1, ServerData),
    ("backup.rs", "remove_stale_temps", "fs::read_dir", 1, ServerData),
    ("backup.rs", "remove_stale_temps", "fs::remove_file", 1, ServerData),
    ("collect.rs", "set_collect", "File::create", 1, Folder),
    ("collect.rs", "set_collect", "fs::remove_file", 1, Folder),
    ("collect.rs", "set_collect", "fs::rename", 1, Folder),
    ("collect.rs", "set_collect", "fsio::sync_dir", 1, Folder),
    ("collect.rs", "set_collect", "fsio::sync_file", 1, Folder),
    ("collect.rs", "set_collect", "project_file::read_project_file", 1, Folder),
    ("compact/claim_sets.rs", "run", "fs::read", 2, Folder),
    ("compact/claim_sets.rs", "run", "fsio::sync_dir", 1, Folder),
    ("compact/claim_sets.rs", "run", "fsio::write_once", 1, Folder),
    ("compact/claim_sets.rs", "retire_corrupt", "fs::read", 1, Folder),
    ("compact/claim_sets.rs", "retire_corrupt", "fsio::rename_noreplace", 1, Folder),
    ("compact/claim_sets.rs", "retire_corrupt", "fsio::sync_dir", 1, Folder),
    ("compact/claim_sets.rs", "retire_corrupt", "fsio::write_once", 1, Folder),
    ("compact/cleanup.rs", "orphans", "fsio::sync_dir", 1, Folder),
    ("compact/cleanup.rs", "remove_abandoned", "fsio::sync_dir", 1, Folder),
    ("compact/finish.rs", "delete_now", "fs::remove_file", 1, Folder),
    ("compact/finish.rs", "delete_now", "reserved::no_links", 1, Folder),
    ("compact/finish.rs", "run", "fsio::sync_dir", 2, Folder),
    ("compact/manifest.rs", "list", "fs::read_dir", 1, Folder),
    ("compact/manifest.rs", "list", "reserved::no_links", 1, Folder),
    ("compact/manifest.rs", "read", "fsio::read_uncached", 1, Folder),
    ("compact/mod.rs", "fsio_write", "fs::create_dir_all", 1, Folder),
    ("compact/mod.rs", "fsio_write", "fsio::read_uncached", 1, Folder),
    ("compact/mod.rs", "fsio_write", "fsio::write_once", 1, Folder),
    ("compact/mod.rs", "fsio_write", "reserved::no_links", 1, Folder),
    ("compact/pack.rs", "read_snapshot", "fsio::read_uncached", 1, Folder),
    ("compact/pack.rs", "read_snapshot", "reserved::no_links", 1, Folder),
    ("compact/state.rs", "present_files", ".is_file", 1, Folder),
    ("compact/state.rs", "present_files", ".metadata", 1, Folder),
    ("compact/state.rs", "present_files", "fs::read_dir", 1, Folder),
    ("compact/state.rs", "present_files", "fsio::is_placeholder", 1, Folder),
    ("compact/state.rs", "present_files", "reserved::no_links", 1, Folder),
    ("compact/view.rs", "scan", ".scan_for", 1, Folder),
    ("copies.rs", "canonical", "fs::canonicalize", 1, LocalImpl),
    ("copies.rs", "check", "project_file::read_project_file_once", 1, Folder),
    ("copies.rs", "holds_newest_segments", ".is_file", 1, Folder),
    ("copies.rs", "holds_newest_segments", "fs::symlink_metadata", 1, Folder),
    ("copies.rs", "holds_newest_segments", "reserved::no_links", 1, Folder),
    ("copies.rs", "is_mount_root", "fs::metadata", 2, LocalImpl),
    ("copies.rs", "reachable", ".exists", 1, LocalImpl),
    ("copies.rs", "reachable", "fs::read_dir", 1, LocalImpl),
    ("create.rs", "build", "fs::remove_file", 1, ServerData),
    ("create.rs", "build", "fsio::rename_noreplace", 1, ServerData),
    ("create.rs", "build", "fsio::sync_dir", 1, ServerData),
    ("create.rs", "create_with", ".exists", 1, Folder),
    ("create.rs", "create_with", "fs::create_dir_all", 1, Folder),
    ("create.rs", "create_with", "fs::create_dir_all", 1, ServerData),
    ("create.rs", "create_with", "fs::symlink_metadata", 1, Folder),
    ("create.rs", "create_with", "project_file::read_project_file_once", 1, Folder),
    ("create.rs", "existing", "project_file::read_project_file_once", 1, Folder),
    ("create.rs", "run", "fs::remove_dir", 1, Folder),
    ("create.rs", "run", "fs::remove_dir_all", 1, ServerData),
    ("create.rs", "wait_for_creator_lease", ".exists", 1, Lease),
    ("create.rs", "write_marker", "fsio::write_once", 1, Folder),
    ("dblock.rs", "file", "OpenOptions::new", 1, ServerData),
    ("dblock.rs", "file", "fs::create_dir_all", 1, ServerData),
    ("devices/claims.rs", "list_in", "fs::read", 3, Folder),
    ("devices/claims.rs", "list_in", "fs::read_dir", 1, Folder),
    ("devices/claims.rs", "read_claim", "fs::read", 1, Folder),
    ("devices/claims.rs", "write", "fs::create_dir_all", 1, Folder),
    ("devices/claims.rs", "write", "fsio::write_once", 1, Folder),
    ("export/mod.rs", "temp_dirs", ".file_type", 1, Folder),
    ("export/mod.rs", "temp_dirs", ".is_dir", 1, Folder),
    ("export/mod.rs", "temp_dirs", "fs::read_dir", 1, Folder),
    ("export/mod.rs", "temp_dirs", "reserved::no_links", 2, Folder),
    ("export/policy.rs", "sweep", ".metadata", 1, Folder),
    ("export/policy.rs", "sweep", "fs::read_dir", 1, Folder),
    ("export/policy.rs", "sweep", "fs::remove_file", 1, Folder),
    ("export/policy.rs", "sweep", "reserved::no_links", 1, Folder),
    ("export/prepare.rs", "adoptable", "fs::read_dir", 1, Folder),
    ("export/prepare.rs", "adoptable", "fsio::read_uncached", 1, Folder),
    ("export/restore.rs", "write", ".is_dir", 1, Folder),
    ("export/restore.rs", "write", "fs::create_dir_all", 1, Folder),
    ("export/restore.rs", "write", "fsio::read_uncached", 1, Folder),
    ("export/restore.rs", "write", "fsio::write_once", 1, Folder),
    ("export/restore.rs", "write", "reserved::no_links", 2, Folder),
    ("export/step.rs", "read_back", "fsio::read_uncached", 1, Folder),
    ("export/step.rs", "run", "fs::create_dir_all", 1, Folder),
    ("export/step.rs", "run", "reserved::no_links", 2, Folder),
    ("export/step.rs", "write", "fs::write", 1, Folder),
    ("export/step.rs", "write", "fsio::write_once", 1, Folder),
    ("export/step.rs", "write", "reserved::no_links", 2, Folder),
    ("folder/local.rs", "guard", "reserved::no_links", 1, LocalImpl),
    ("folder/local.rs", "guard_listing", "reserved::no_links", 1, LocalImpl),
    ("folder/local.rs", "identity", "fs::symlink_metadata", 1, LocalImpl),
    ("folder/local.rs", "list", ".metadata", 1, LocalImpl),
    ("folder/local.rs", "list", "fs::read_dir", 1, LocalImpl),
    ("folder/local.rs", "make_dir", "fs::create_dir_all", 1, LocalImpl),
    ("folder/local.rs", "meta", ".file_type", 1, LocalImpl),
    ("folder/local.rs", "meta", ".is_dir", 1, LocalImpl),
    ("folder/local.rs", "meta", ".is_file", 1, LocalImpl),
    ("folder/local.rs", "meta", "fs::Metadata", 1, LocalImpl),
    ("folder/local.rs", "meta", "fsio::is_placeholder", 1, LocalImpl),
    ("folder/local.rs", "publish_replacing", "File::create", 1, LocalImpl),
    ("folder/local.rs", "publish_replacing", "fs::remove_file", 1, LocalImpl),
    ("folder/local.rs", "publish_replacing", "fs::rename", 1, LocalImpl),
    ("folder/local.rs", "publish_replacing", "fsio::sync_dir", 1, LocalImpl),
    ("folder/local.rs", "publish_replacing", "fsio::sync_file", 1, LocalImpl),
    ("folder/local.rs", "put_once", "fsio::write_once", 1, LocalImpl),
    ("folder/local.rs", "read", "fs::read", 2, LocalImpl),
    ("folder/local.rs", "read", "fsio::hydrating", 1, LocalImpl),
    ("folder/local.rs", "read", "fsio::read_uncached", 1, LocalImpl),
    ("folder/local.rs", "read", "fsio::read_uncached_once", 1, LocalImpl),
    ("folder/local.rs", "read_through", "File::open", 1, LocalImpl),
    ("folder/local.rs", "refresh_listing", "scan::refresh_listing", 1, LocalImpl),
    ("folder/local.rs", "remove", "fs::remove_file", 1, LocalImpl),
    ("folder/local.rs", "remove_empty_root", "fs::remove_dir", 1, LocalImpl),
    ("folder/local.rs", "stat", "fs::symlink_metadata", 1, LocalImpl),
    ("folder/local.rs", "sync_dir", "fsio::sync_dir", 1, LocalImpl),
    ("folder/local.rs", "validate", "reserved::no_links", 1, LocalImpl),
    ("fsio.rs", "in_place", "OpenOptions::new", 1, LocalImpl),
    ("fsio.rs", "modified_on_server", ".metadata", 1, LocalImpl),
    ("fsio.rs", "read_aligned", ".metadata", 1, LocalImpl),
    ("fsio.rs", "read_uncached_os", "OpenOptions::new", 3, LocalImpl),
    ("fsio.rs", "read_uncached_os", "fs::read", 1, LocalImpl),
    ("fsio.rs", "rename_noreplace", "fs::remove_file", 1, LocalImpl),
    ("fsio.rs", "sync_dir", "File::open", 1, LocalImpl),
    ("fsio.rs", "write_once", "OpenOptions::new", 1, LocalImpl),
    ("fsio.rs", "write_once", "fs::remove_file", 1, LocalImpl),
    ("fsio/place.rs", "blake3_file", "File::open", 1, LocalImpl),
    ("fsio/place.rs", "hard_link", "fs::hard_link", 1, LocalImpl),
    ("fsio/place.rs", "rename_checked", "fs::rename", 1, LocalImpl),
    ("fsio/place.rs", "rename_checked", "fs::symlink_metadata", 1, LocalImpl),
    ("fsio/placeholder.rs", "hydrating_with", "fs::symlink_metadata", 1, LocalImpl),
    ("fsio/placeholder.rs", "is_placeholder", "fs::Metadata", 1, LocalImpl),
    ("identity.rs", "dir_born", "fs::metadata", 1, ServerData),
    ("identity.rs", "dir_identity", "OpenOptions::new", 1, ServerData),
    ("identity.rs", "dir_identity", "fs::metadata", 1, ServerData),
    ("identity.rs", "file_identity", "OpenOptions::new", 1, LocalImpl),
    ("identity.rs", "os_machine_id", "fs::read_to_string", 1, ServerData),
    ("identity.rs", "read", "fs::read_to_string", 2, ServerData),
    ("import/hydrate.rs", "read_through", "File::open", 1, Folder),
    ("import/hydrate.rs", "read_through", "reserved::no_links", 1, Folder),
    ("import/hydrate.rs", "run", "fs::symlink_metadata", 1, Folder),
    ("import/read.rs", "folder", ".is_dir", 1, Folder),
    ("import/read.rs", "folder", ".scan_for", 1, Folder),
    ("import/read.rs", "folder", "scan::stat_now", 1, Folder),
    ("import/read.rs", "read", "project_file::read_project_file_once", 1, Folder),
    ("lease/acquire/publish.rs", "create_in_place", "OpenOptions::new", 1, Lease),
    ("lease/acquire/publish.rs", "create_in_place", "fs::remove_file", 1, Lease),
    ("lease/acquire/publish.rs", "create_in_place", "fsio::sync_file", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "OpenOptions::new", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "fs::remove_file", 2, Lease),
    ("lease/acquire/publish.rs", "create_record", "fsio::read_uncached_once", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "fsio::sync_dir", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "fsio::sync_file", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "reserved::no_links", 1, Lease),
    ("lease/acquire/publish.rs", "publish", "fs::hard_link", 1, Lease),
    ("lease/acquire/publish.rs", "publish", "fsio::links_unsupported", 1, Lease),
    ("lease/acquire/publish.rs", "publish", "fsio::rename_noreplace", 1, Lease),
    ("lease/acquire/publish.rs", "remove_temps", "fs::read_dir", 1, Lease),
    ("lease/acquire/publish.rs", "remove_temps", "fs::remove_file", 1, Lease),
    ("lease/acquire/publish.rs", "remove_temps", "reserved::no_links", 1, Lease),
    ("lease/acquire/take.rs", "restore", "fsio::write_in_place", 2, Lease),
    ("lease/acquire/take.rs", "restore", "reserved::no_links", 1, Lease),
    ("lease/acquire/take.rs", "take", "fsio::write_in_place", 3, Lease),
    ("lease/acquire/take.rs", "take", "reserved::no_links", 2, Lease),
    ("lease/claim.rs", "create", "OpenOptions::new", 1, Lease),
    ("lease/claim.rs", "create", "fs::remove_file", 1, Lease),
    ("lease/claim.rs", "create", "fsio::sync_file", 1, Lease),
    ("lease/claim.rs", "create", "reserved::no_links", 1, Lease),
    ("lease/claim.rs", "highest_segment_epoch", "fs::read_dir", 1, Folder),
    ("lease/claim.rs", "highest_segment_epoch", "reserved::subdirs", 1, Folder),
    ("lease/claim.rs", "list_once", ".metadata", 1, Lease),
    ("lease/claim.rs", "list_once", "File::open", 1, Lease),
    ("lease/claim.rs", "list_once", "fs::read_dir", 1, Lease),
    ("lease/claim.rs", "list_once", "fsio::modified_on_server", 1, Lease),
    ("lease/claim.rs", "owner", "fsio::read_uncached_once", 1, Lease),
    ("lease/claim.rs", "remove", "fs::remove_file", 1, Lease),
    ("lease/claim.rs", "remove", "reserved::no_links", 1, Lease),
    ("lease/claim.rs", "remove_below", "fs::remove_file", 1, Lease),
    ("lease/claim.rs", "remove_below", "reserved::no_links", 1, Lease),
    ("lease/clock.rs", "fresh_mtime", "OpenOptions::new", 1, Lease),
    ("lease/clock.rs", "fresh_mtime", "fsio::modified_on_server", 1, Lease),
    ("lease/clock.rs", "probe", "fsio::write_in_place_or_create", 1, Lease),
    ("lease/folder.rs", "id", "fs::Metadata", 1, Lease),
    ("lease/folder.rs", "identity", ".metadata", 1, Lease),
    ("lease/folder.rs", "identity_at", "fs::metadata", 1, Lease),
    ("lease/folder.rs", "is_at", ".metadata", 1, Lease),
    ("lease/folder.rs", "is_at", "fs::metadata", 1, Lease),
    ("lease/folder.rs", "key_id", "fs::Metadata", 1, Lease),
    ("lease/folder.rs", "open", ".metadata", 1, Lease),
    ("lease/folder.rs", "open", "File::open", 1, Lease),
    ("lease/folder.rs", "path_now", "fs::read_link", 1, Lease),
    ("lease/folder.rs", "read_record", "fsio::read_uncached_by", 1, Lease),
    ("lease/folder.rs", "read_record", "fsio::read_uncached_once", 1, Lease),
    ("lease/folder.rs", "write_record", "fsio::sync_file", 1, Lease),
    ("lease/folder.rs", "write_record", "fsio::write_in_place", 1, Lease),
    ("lease/heartbeat.rs", "beat", "fsio::write_in_place", 1, Lease),
    ("lease/heartbeat.rs", "beat", "reserved::no_links", 1, Lease),
    ("lease/record.rs", "injected", "fsio::read_uncached_once", 2, Lease),
    ("lease/record.rs", "read", "fsio::read_uncached_once", 1, Lease),
    ("lease/record.rs", "read_settled", "fsio::read_uncached_once", 1, Lease),
    ("lease/registry.rs", "spelling", "fs::canonicalize", 1, Lease),
    ("lease/release.rs", "release", "fsio::read_uncached_once", 1, Lease),
    ("lease/release.rs", "release", "fsio::write_in_place", 1, Lease),
    ("lease/release.rs", "release", "reserved::no_links", 1, Lease),
    ("lease/server_lock.rs", "try_lock", "OpenOptions::new", 1, ServerData),
    ("locality.rs", "resolve_existing", "fs::canonicalize", 1, LocalImpl),
    ("migrations/mod.rs", "check", ".exists", 1, ServerData),
    ("migrations/mod.rs", "open_inspect", ".exists", 1, ServerData),
    ("open.rs", "backfill_genesis", "project_file::write", 1, Folder),
    ("open.rs", "open_with", ".is_file", 1, ServerData),
    ("open.rs", "open_with", "project_file::read_project_file", 1, Folder),
    ("open.rs", "start", "fs::create_dir_all", 1, Folder),
    ("orphans.rs", "look", ".is_dir", 1, Folder),
    ("orphans.rs", "look", "fs::symlink_metadata", 3, Folder),
    ("orphans.rs", "look", "project_file::read_project_file_once", 1, Folder),
    ("orphans.rs", "mark", "fsio::write_once", 1, ServerData),
    ("orphans.rs", "remove_locked", ".file_type", 1, ServerData),
    ("orphans.rs", "remove_locked", ".is_dir", 1, ServerData),
    ("orphans.rs", "remove_locked", "fs::read_dir", 1, ServerData),
    ("orphans.rs", "remove_locked", "fs::remove_dir_all", 2, ServerData),
    ("orphans.rs", "remove_locked", "fs::remove_file", 1, ServerData),
    ("orphans.rs", "sweep", "fs::read_dir", 1, ServerData),
    ("orphans.rs", "sweep_once", "fs::canonicalize", 1, ServerData),
    ("orphans.rs", "sweep_one", ".is_file", 1, ServerData),
    ("orphans.rs", "sweep_one", "fs::read_to_string", 1, ServerData),
    ("orphans.rs", "sweep_one", "fs::symlink_metadata", 1, ServerData),
    ("orphans.rs", "unmark", "fs::remove_file", 1, ServerData),
    ("paths.rs", "write_atomic", "File::create", 1, ServerData),
    ("paths.rs", "write_atomic", "fs::remove_file", 1, ServerData),
    ("paths.rs", "write_atomic", "fs::rename", 1, ServerData),
    ("paths.rs", "write_atomic", "fsio::sync_dir", 1, ServerData),
    ("paths.rs", "write_atomic", "fsio::sync_file", 1, ServerData),
    ("project_file.rs", "network_retry", ".is_dir", 1, Folder),
    ("project_file.rs", "read", ".is_dir", 1, Folder),
    ("project_file.rs", "read", "fs::read", 1, Folder),
    ("project_file.rs", "read", "fsio::hydrating", 1, Folder),
    ("project_file.rs", "refresh_listings", ".is_dir", 1, Folder),
    ("project_file.rs", "refresh_listings", "scan::refresh_listing", 2, Folder),
    ("project_file.rs", "sweep", "fs::remove_file", 1, Folder),
    ("project_file.rs", "write", "paths::write_atomic", 1, Folder),
    ("rebuild/check.rs", "damaged", "File::open", 1, ServerData),
    ("rebuild/files.rs", "copies", "fs::read_dir", 1, ServerData),
    ("rebuild/files.rs", "kept_name", ".exists", 2, ServerData),
    ("rebuild/files.rs", "remove_with_sides", "fs::remove_file", 1, ServerData),
    ("rebuild/files.rs", "rename_if_present", "fsio::rename_noreplace", 1, ServerData),
    ("rebuild/files.rs", "stale_builds", "fs::read_dir", 1, ServerData),
    ("rebuild/files.rs", "swap", ".exists", 1, ServerData),
    ("rebuild/files.rs", "swap", "fs::remove_file", 1, ServerData),
    ("rebuild/files.rs", "swap", "fsio::rename_noreplace", 5, ServerData),
    ("rebuild/files.rs", "swap", "fsio::sync_dir", 1, ServerData),
    ("rebuild/mod.rs", "foreign_genesis", "scan::scan", 1, Folder),
    ("rebuild/mod.rs", "rebuild", ".exists", 2, ServerData),
    ("rebuild/mod.rs", "rebuild", "fs::create_dir_all", 1, ServerData),
    ("rebuild/seeds.rs", "read", ".is_file", 1, Folder),
    ("rebuild/seeds.rs", "read", "fs::read", 1, Folder),
    ("rebuild/seeds.rs", "read", "fs::read_dir", 1, Folder),
    ("rebuild/seeds.rs", "read", "fs::symlink_metadata", 1, Folder),
    ("rebuild/seeds.rs", "read", "fsio::hydrating", 1, Folder),
    ("rebuild/seeds.rs", "read", "reserved::no_links", 1, Folder),
    ("rebuild/seeds.rs", "read", "reserved::subdirs", 1, Folder),
    ("rebuild/store.rs", "rebuild", ".exists", 1, ServerData),
    ("rebuild/store.rs", "rebuild", "fsio::rename_noreplace", 1, ServerData),
    ("rebuild/store.rs", "rebuild", "project_file::read_project_file", 1, Folder),
    ("rebuild/store.rs", "rebuild_project", ".is_file", 1, ServerData),
    ("rebuild/store.rs", "rebuild_project", "project_file::read_project_file", 1, Folder),
    ("recover/import_dir.rs", "files", ".file_type", 1, Folder),
    ("recover/import_dir.rs", "files", ".is_dir", 1, Folder),
    ("recover/import_dir.rs", "files", ".is_file", 1, Folder),
    ("recover/import_dir.rs", "files", "fs::read_dir", 1, Folder),
    ("recover/import_dir.rs", "read_capped", ".metadata", 1, Folder),
    ("recover/import_dir.rs", "read_capped", "File::open", 1, Folder),
    ("recover/naming.rs", "new", "scan::scan", 1, Folder),
    ("recover/naming.rs", "of", "fs::read", 1, Folder),
    ("reserved.rs", "dot_is_dir", ".is_dir", 1, Folder),
    ("reserved.rs", "dot_is_dir", "fs::symlink_metadata", 1, Folder),
    ("reserved.rs", "no_links", ".file_type", 1, Folder),
    ("reserved.rs", "no_links", ".is_symlink", 1, Folder),
    ("reserved.rs", "no_links", "fs::symlink_metadata", 1, Folder),
    ("reserved.rs", "subdirs", ".file_type", 1, Folder),
    ("reserved.rs", "subdirs", ".is_dir", 1, Folder),
    ("reserved.rs", "subdirs", "fs::read_dir", 1, Folder),
    ("scan/file.rs", "canonical", "fs::Metadata", 1, Folder),
    ("scan/file.rs", "conflicted_dir", ".is_dir", 1, Folder),
    ("scan/file.rs", "conflicted_dir", "reserved::no_links", 1, Folder),
    ("scan/file.rs", "entry", ".is_file", 1, Folder),
    ("scan/file.rs", "entry", "fs::Metadata", 1, Folder),
    ("scan/file.rs", "entry", "fsio::is_placeholder", 1, Folder),
    ("scan/file.rs", "file_identity", "fs::Metadata", 1, Folder),
    ("scan/file.rs", "foreign_file", "fs::Metadata", 1, Folder),
    ("scan/file.rs", "hit", "fs::Metadata", 1, Folder),
    ("scan/file.rs", "read", "fsio::read_uncached", 1, Folder),
    ("scan/mod.rs", "list", ".metadata", 1, Folder),
    ("scan/mod.rs", "list", "fs::Metadata", 1, Folder),
    ("scan/mod.rs", "list", "fs::read_dir", 1, Folder),
    ("scan/mod.rs", "list", "reserved::no_links", 2, Folder),
    ("scan/mod.rs", "refresh_listing", "OpenOptions::new", 1, Folder),
    ("scan/mod.rs", "refresh_listing", "fs::remove_file", 1, Folder),
    ("scan/mod.rs", "stat_now", "fs::Metadata", 1, Folder),
    ("scan/mod.rs", "stat_now", "fs::metadata", 1, Folder),
    ("scan/mod.rs", "walk", ".is_dir", 4, Folder),
    ("scan/mod.rs", "walk", "reserved::no_links", 3, Folder),
    ("server_id.rs", "create", "OpenOptions::new", 1, ServerData),
    ("server_id.rs", "create", "fs::remove_file", 1, ServerData),
    ("server_id.rs", "create", "fsio::rename_noreplace", 1, ServerData),
    ("server_id.rs", "create", "fsio::sync_dir", 1, ServerData),
    ("server_id.rs", "create", "fsio::sync_file", 1, ServerData),
    ("server_id.rs", "lock", "OpenOptions::new", 1, ServerData),
    ("server_id.rs", "lock", "fs::create_dir_all", 1, ServerData),
    ("server_id.rs", "mark_shared", ".exists", 1, ServerData),
    ("server_id.rs", "mark_shared", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "mark_shared", "paths::write_atomic", 1, ServerData),
    ("server_id.rs", "marked_shared", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "read", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "read_or_create", "fs::create_dir_all", 2, ServerData),
    ("server_id.rs", "server_identity", "fs::read", 1, ServerData),
    ("server_id.rs", "server_identity", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "server_identity", "paths::write_atomic", 2, ServerData),
    ("status/mod.rs", "project_file_copies", "fs::read_dir", 1, Folder),
    ("storage_kind/probe.rs", "canon", "fs::canonicalize", 1, LocalImpl),
    ("storage_kind/probe.rs", "markers", ".is_dir", 1, LocalImpl),
    ("storage_kind/probe.rs", "markers", "fs::read_dir", 1, LocalImpl),
    ("storage_kind/probe.rs", "markers", "fs::symlink_metadata", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", ".file_type", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", ".is_symlink", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", "fs::read_dir", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", "fs::read_to_string", 2, LocalImpl),
    ("storage_kind/probe.rs", "real_path", "fs::canonicalize", 1, LocalImpl),
    ("storage_kind/probe.rs", "unix_path_provider", "fs::read_to_string", 1, LocalImpl),
    ("tick.rs", "folder_has_other_writes", ".scan_for", 1, Folder),
    ("tick.rs", "reread_project_file", "project_file::read_project_file_once", 1, Folder),
    ("tick.rs", "takeover", "reserved::dot_is_dir", 1, Folder),
    ("tick.rs", "try_acquire", "reserved::dot_is_dir", 1, Folder),
    ("verify/folder.rs", "genesis_disagree", "scan::scan", 1, Folder),
    ("verify/folder.rs", "read", "scan::scan", 1, Folder),
    ("verify/folder.rs", "read", "scan::stat_now", 1, Folder),
    ("verify/mod.rs", "genesis", "project_file::read_project_file_once", 1, Folder),
];

/// Pure helpers under `fsio::` that touch no file.
const PURE_FSIO: &[&str] = &["is_transient"];

/// The crate's wrappers around folder I/O: `(module, fn)`, counted outside the module's own
/// files ([`home`]).
const WRAPPERS: &[(&str, &str)] = &[
    ("reserved", "no_links"),
    ("reserved", "dot_is_dir"),
    ("reserved", "subdirs"),
    ("project_file", "read_project_file"),
    ("project_file", "read_project_file_once"),
    ("project_file", "write"),
    ("paths", "write_atomic"),
    ("scan", "scan"),
    ("scan", "stat_now"),
    ("scan", "refresh_listing"),
];

/// The modules whose items are counted: `std::fs`, `crate::fsio` and the wrappers' modules.
const MODULES: &[&str] = &["fs", "fsio", "reserved", "project_file", "paths", "scan"];

/// The files (path prefix under `src/`) that define `module`.
fn home(module: &str) -> &'static str {
    match module {
        "reserved" => "reserved.rs",
        "project_file" => "project_file.rs",
        "paths" => "paths.rs",
        "scan" => "scan/",
        _ => "",
    }
}

/// The methods that touch a filesystem (on `Path`, `Metadata`, `DirEntry`, `File`), and the
/// scanner's `scan_for` outside `scan/`.
const METHODS: &[&str] = &[
    ".exists()",
    ".try_exists()",
    ".is_file()",
    ".is_dir()",
    ".is_symlink()",
    ".metadata()",
    ".file_type()",
    ".canonicalize()",
    ".read_dir(",
    ".symlink_metadata(",
    ".read_link(",
];

/// The `std::fs` types whose constructors are counted, imported under another name or not.
const FS_TYPES: &[&str] = &["File", "OpenOptions", "DirBuilder", "DirEntry"];

/// Path methods as values (`.filter(Path::is_dir)`).
const PATH_FNS: &[&str] = &[
    "exists",
    "try_exists",
    "is_file",
    "is_dir",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "read_dir",
    "read_link",
    "canonicalize",
];

/// `File`'s, `OpenOptions`' and `DirBuilder`'s constructors, and `DirEntry`'s and the path
/// methods named by type (called or passed as values).
fn type_fn(ty: &str, f: &str) -> bool {
    match ty {
        "File" => matches!(f, "open" | "create" | "create_new" | "options"),
        "OpenOptions" | "DirBuilder" => f == "new",
        "DirEntry" => matches!(f, "metadata" | "file_type"),
        "Path" | "PathBuf" => PATH_FNS.contains(&f),
        _ => false,
    }
}

/// Wrappers re-exported by `pub use`: the re-exporting module's name (`crate` for `lib.rs`)
/// → the name it exports → the wrapper's label.
type Reexports = BTreeMap<String, BTreeMap<String, String>>;

/// The name other modules reach `file` by: `crate` for `lib.rs`, else its module name.
fn module_name(file: &str) -> String {
    if file == "lib.rs" {
        return "crate".to_owned();
    }
    let p = file.trim_end_matches(".rs").trim_end_matches("/mod");
    p.rsplit('/').next().unwrap_or(p).to_owned()
}

/// The wrappers `im` (of `file`) re-exports.
fn reexports_of(im: &Imports, file: &str) -> Reexports {
    let mut out = Reexports::new();
    for (alias, label) in &im.reexported {
        out.entry(module_name(file))
            .or_default()
            .insert(alias.clone(), label.clone());
    }
    out
}

/// What a file's `use` items bring in, by the name they are used under.
#[derive(Default, Debug)]
struct Imports {
    /// A module (`fs`, `fsio`, `reserved`, ...) under another name.
    modules: BTreeMap<String, String>,
    /// A function, as its label (`fs::symlink_metadata`, `reserved::no_links`).
    items: BTreeMap<String, String>,
    /// `File`, `OpenOptions`, `DirBuilder`, `DirEntry` under another name.
    types: BTreeMap<String, String>,
    /// `std::fs::Metadata` imported (under this name), counted where it is used.
    metadata: Option<String>,
    /// Wrappers this file's `pub use` items re-export: `(name, label)`.
    reexported: Vec<(String, String)>,
}

/// The counted module a `use` path names, if any: `std::fs`, or `fsio` and the wrappers'
/// modules reached from `crate`, `super` or `self` (or directly, in `lib.rs`). (Inside
/// `fsio/`, `super::x` is `fsio`'s own item: those files are the local implementation and are
/// not resolved.)
fn module_of(path: &[String], file: &str) -> Option<String> {
    let last = path.last()?.as_str();
    let first = path.first()?.as_str();
    let ok = match last {
        "fs" => first == "std",
        m if MODULES.contains(&m) => {
            matches!(first, "crate" | "super" | "self") || (file == "lib.rs" && path.len() == 1)
        }
        _ => false,
    };
    ok.then(|| last.to_owned())
}

/// The `use` trees of `body` (the text after `use`, up to the `;`) as `(path, alias)`.
fn use_tree(body: &str) -> Vec<(Vec<String>, String)> {
    let mut tokens = Vec::new();
    let c: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if ident_char(c[i]) {
            let id = ident_at(&c, i).unwrap_or_else(|| c[i].to_string());
            i += id.chars().count();
            tokens.push(id);
        } else if starts(&c, i, "::") {
            tokens.push("::".to_owned());
            i += 2;
        } else {
            if !c[i].is_whitespace() {
                tokens.push(c[i].to_string());
            }
            i += 1;
        }
    }
    fn tree(
        t: &[String],
        pos: &mut usize,
        mut path: Vec<String>,
        out: &mut Vec<(Vec<String>, String)>,
    ) {
        while *pos < t.len() {
            let tok = t[*pos].as_str();
            *pos += 1;
            match tok {
                "::" => {}
                "{" => {
                    while *pos < t.len() && t[*pos] != "}" {
                        tree(t, pos, path.clone(), out);
                        if t.get(*pos).is_some_and(|x| x == ",") {
                            *pos += 1;
                        }
                    }
                    *pos += 1;
                    return;
                }
                "*" => {
                    path.push("*".to_owned());
                    out.push((path, "*".to_owned()));
                    return;
                }
                id => {
                    path.push(id.to_owned());
                    if t.get(*pos).is_some_and(|x| x == "::") {
                        continue;
                    }
                    let mut alias = id.to_owned();
                    if t.get(*pos).is_some_and(|x| x == "as") {
                        alias = t.get(*pos + 1).cloned().unwrap_or_default();
                        *pos += 2;
                    }
                    if id == "self" {
                        path.pop();
                        if alias == "self" {
                            alias = path.last().cloned().unwrap_or_default();
                        }
                    }
                    out.push((path, alias));
                    return;
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut pos = 0;
    tree(&tokens, &mut pos, Vec::new(), &mut out);
    out
}

/// `code` with its `use` items blanked, and what they import (for `file`).
fn take_uses(code: &str, file: &str, re: &Reexports) -> (String, Imports) {
    let mut c: Vec<char> = code.chars().collect();
    let mut im = Imports::default();
    let mut i = 0;
    while i < c.len() {
        let before = if i == 0 { '\0' } else { c[i - 1] };
        if ident_char(before)
            || !starts(&c, i, "use")
            || !c.get(i + 3).is_some_and(|ch| ch.is_whitespace())
        {
            i += 1;
            continue;
        }
        let Some(end) = (i..c.len()).find(|&k| c[k] == ';') else {
            break;
        };
        let body: String = c[i + 3..end].iter().collect();
        let public = {
            let head: String = c[i.saturating_sub(16)..i].iter().collect();
            let head = head.trim_end();
            head.ends_with("pub") || head.ends_with(')') && head.contains("pub(")
        };
        for (path, alias) in use_tree(&body) {
            if let Some(m) = module_of(&path, file) {
                im.modules.insert(alias, m);
                continue;
            }
            let prefix = &path[..path.len().saturating_sub(1)];
            let item = path.last().map_or("", String::as_str);
            let Some(m) = module_of(prefix, file) else {
                // A wrapper re-exported elsewhere (`use crate::read_project_file`).
                let via = prefix.last().map_or("", String::as_str);
                if let Some(label) = re.get(via).and_then(|r| r.get(item))
                    && !file.starts_with(home(label.split("::").next().unwrap_or("")))
                {
                    im.items.insert(alias, label.clone());
                }
                continue;
            };
            assert!(
                item != "*",
                "{file}: a glob import from {m}: name what is used"
            );
            let label = format!("{m}::{item}");
            match m.as_str() {
                "fs" if item == "Metadata" => im.metadata = Some(alias),
                "fs" if FS_TYPES.contains(&item) => {
                    im.types.insert(alias, item.to_owned());
                }
                "fs" if item.starts_with(|ch: char| ch.is_lowercase()) => {
                    im.items.insert(alias, label);
                }
                "fsio"
                    if !PURE_FSIO.contains(&item)
                        && item.starts_with(|ch: char| ch.is_lowercase()) =>
                {
                    im.items.insert(alias, label);
                }
                _ if WRAPPERS.contains(&(m.as_str(), item)) => {
                    if public {
                        im.reexported.push((alias.clone(), label.clone()));
                    }
                    if !file.starts_with(home(&m)) {
                        im.items.insert(alias, label);
                    }
                }
                _ => {}
            }
        }
        for ch in &mut c[i..=end] {
            if *ch != '\n' {
                *ch = ' ';
            }
        }
        i = end + 1;
    }
    (c.into_iter().collect(), im)
}

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every non-test `.rs` file under `dir`, as `/`-separated paths relative to `src/`.
fn sources(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if path.is_dir() {
            if name != "tests" {
                sources(&path, &rel, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            out.push((rel, path));
        }
    }
}

/// `src` with comments and the contents of string and char literals blanked (newlines kept),
/// so neither a brace nor a pattern inside them counts.
fn strip(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let blank = |ch: char| if ch == '\n' { '\n' } else { ' ' };
    let mut i = 0;
    while i < c.len() {
        let at = |k: usize| c.get(k).copied().unwrap_or('\0');
        if c[i] == '/' && at(i + 1) == '/' {
            while i < c.len() && c[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c[i] == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if c[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(c[i]));
                    i += 1;
                }
            }
        } else if (c[i] == 'r' || (c[i] == 'b' && at(i + 1) == 'r'))
            && !ident_char(if i == 0 { '\0' } else { c[i - 1] })
            && {
                let s = if c[i] == 'b' { i + 2 } else { i + 1 };
                let mut k = s;
                while at(k) == '#' {
                    k += 1;
                }
                at(k) == '"'
            }
        {
            let s = if c[i] == 'b' { i + 2 } else { i + 1 };
            let mut k = s;
            while at(k) == '#' {
                k += 1;
            }
            let hashes = k - s;
            for _ in i..=k {
                out.push(' ');
            }
            i = k + 1;
            while i < c.len() {
                if c[i] == '"' && (1..=hashes).all(|h| at(i + h) == '#') {
                    for _ in 0..=hashes {
                        out.push(' ');
                    }
                    i += hashes + 1;
                    break;
                }
                out.push(blank(c[i]));
                i += 1;
            }
        } else if c[i] == '"' {
            out.push(' ');
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    out.push(' ');
                    i += 1;
                }
                if i < c.len() {
                    out.push(blank(c[i]));
                    i += 1;
                }
            }
            out.push(' ');
            i += 1;
        } else if c[i] == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'') {
            // A char literal (a lifetime has no closing quote after one char).
            out.push(' ');
            i += 1;
            while i < c.len() && c[i] != '\'' {
                if c[i] == '\\' {
                    out.push(' ');
                    i += 1;
                }
                out.push(' ');
                i += 1;
            }
            out.push(' ');
            i += 1;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

fn ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// `code` (stripped) with each `#[cfg(test)]` or `#[cfg(all(test, ...))]` module blanked.
fn drop_test_modules(code: &str) -> String {
    let mut c: Vec<char> = code.chars().collect();
    let text: String = c.iter().collect();
    let mut starts = Vec::new();
    for pat in ["#[cfg(test)]", "#[cfg(all(test,"] {
        let mut from = 0;
        while let Some(p) = text[from..].find(pat) {
            starts.push(text[..from + p].chars().count());
            from += p + pat.len();
        }
    }
    for start in starts {
        // Past this attribute and any others, to the item.
        let mut i = start;
        loop {
            while i < c.len() && c[i].is_whitespace() {
                i += 1;
            }
            if c.get(i) == Some(&'#') {
                let mut depth = 0;
                while i < c.len() {
                    match c[i] {
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                continue;
            }
            break;
        }
        let rest: String = c[i..c.len().min(i + 64)].iter().collect();
        let rest = rest
            .trim_start_matches("pub(crate) ")
            .trim_start_matches("pub(super) ")
            .trim_start_matches("pub ");
        if !rest.starts_with("mod ") {
            continue;
        }
        let Some(open) = (i..c.len()).find(|&k| c[k] == '{' || c[k] == ';') else {
            continue;
        };
        if c[open] == ';' {
            continue;
        }
        let mut depth = 0;
        let mut k = open;
        while k < c.len() {
            match c[k] {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            k += 1;
        }
        let end = k.min(c.len() - 1);
        for ch in &mut c[start..=end] {
            if *ch != '\n' {
                *ch = ' ';
            }
        }
    }
    c.into_iter().collect()
}

/// The ident starting at `i`, if any.
fn ident_at(c: &[char], i: usize) -> Option<String> {
    let s: String = c[i..].iter().take_while(|ch| ident_char(**ch)).collect();
    (!s.is_empty() && !s.starts_with(|ch: char| ch.is_ascii_digit())).then_some(s)
}

fn starts(c: &[char], i: usize, pat: &str) -> bool {
    (i..).zip(pat.chars()).all(|(k, p)| c.get(k) == Some(&p))
}

/// The call matched at `i` of `c` (stripped code of `file`, importing `im`), if any.
fn call_at(c: &[char], i: usize, file: &str, im: &Imports, re: &Reexports) -> Option<String> {
    let before = if i == 0 { '\0' } else { c[i - 1] };
    for m in METHODS {
        if starts(c, i, m) {
            return Some(m.trim_end_matches("()").trim_end_matches('(').to_owned());
        }
    }
    if starts(c, i, ".scan_for(") && !file.starts_with("scan/") {
        return Some(".scan_for".to_owned());
    }
    // `Scanner::scan(dir)`: one argument (an iterator's `.scan(init, f)` has two, a plan's
    // `.scan()` none).
    if starts(c, i, ".scan(") && !file.starts_with("scan/") && one_argument(c, i + 6) {
        return Some(".scan".to_owned());
    }
    // Paths and bare names start at a token; a method of a wrapper's name
    // (`SegmentStore::refresh_listing`) is not the wrapper.
    if ident_char(before) || before == '.' {
        return None;
    }
    let id = ident_at(c, i)?;
    let n = id.chars().count();
    let path_next = starts(c, i + n, "::");
    if path_next {
        let next = ident_at(c, i + n + 2);
        let ty = im.types.get(&id).map_or(id.as_str(), String::as_str);
        if let Some(f) = &next
            && type_fn(ty, f)
        {
            return Some(format!("{ty}::{f}"));
        }
        let f = next?;
        if let Some(label) = re.get(&id).and_then(|r| r.get(&f))
            && !file.starts_with(home(label.split("::").next().unwrap_or("")))
        {
            return Some(label.clone());
        }
        let module = match im.modules.get(&id) {
            Some(m) => m.as_str(),
            None if MODULES.contains(&id.as_str()) => id.as_str(),
            None => return None,
        };
        let counted = match module {
            "fs" if f == "Metadata" => true,
            "fs" => f.starts_with(|ch: char| ch.is_lowercase()),
            "fsio" => {
                f.starts_with(|ch: char| ch.is_lowercase()) && !PURE_FSIO.contains(&f.as_str())
            }
            m => WRAPPERS.contains(&(m, f.as_str())) && !file.starts_with(home(m)),
        };
        return counted.then(|| format!("{module}::{f}"));
    }
    // A bare name: not the path's later segment, not its own definition.
    if before == ':' || (i >= 3 && starts(c, i - 3, "fn ")) {
        return None;
    }
    if im.metadata.as_deref() == Some(id.as_str()) {
        return Some("fs::Metadata".to_owned());
    }
    im.items.get(&id).cloned()
}

/// Whether the parentheses opened right before `i` hold exactly one argument.
fn one_argument(c: &[char], i: usize) -> bool {
    let mut depth = 0usize;
    let mut any = false;
    for &ch in &c[i.min(c.len())..] {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return any,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return false,
            ch if !ch.is_whitespace() => any = true,
            _ => {}
        }
    }
    false
}

/// [`calls_with`] with no re-exports known.
fn calls(code: &str, file: &str) -> BTreeMap<(String, String), usize> {
    calls_with(code, file, &Reexports::new())
}

/// `(enclosing fn, call)` → count for the stripped, test-free `code` of `file`, given the
/// crate's re-exported wrappers.
fn calls_with(code: &str, file: &str, re: &Reexports) -> BTreeMap<(String, String), usize> {
    let (code, im) = take_uses(code, file, re);
    let c: Vec<char> = code.chars().collect();
    let mut out = BTreeMap::new();
    let mut depth = 0usize;
    let mut parens = 0usize;
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut pending: Option<(String, usize)> = None;
    let mut i = 0;
    while i < c.len() {
        let before = if i == 0 { '\0' } else { c[i - 1] };
        if !ident_char(before)
            && starts(&c, i, "fn")
            && c.get(i + 2).is_some_and(|ch| ch.is_whitespace())
        {
            let mut k = i + 2;
            while c.get(k).is_some_and(|ch| ch.is_whitespace()) {
                k += 1;
            }
            if let Some(id) = ident_at(&c, k) {
                pending = Some((id, parens));
                i = k;
                continue;
            }
        }
        match c[i] {
            '(' | '[' => parens += 1,
            ')' | ']' => parens = parens.saturating_sub(1),
            '{' => {
                depth += 1;
                if let Some((name, _)) = pending.take() {
                    stack.push((name, depth));
                }
            }
            '}' => {
                if stack.last().is_some_and(|(_, d)| *d == depth) {
                    stack.pop();
                }
                depth = depth.saturating_sub(1);
            }
            ';' if pending.as_ref().is_some_and(|(_, p)| *p == parens) => pending = None,
            _ => {}
        }
        if let Some(call) = call_at(&c, i, file, &im, re) {
            // A signature's parameter types belong to its fn.
            let f = pending
                .as_ref()
                .or(stack.last())
                .map_or("<module>", |(n, _)| n.as_str())
                .to_owned();
            *out.entry((f, call)).or_insert(0) += 1;
        }
        i += 1;
    }
    out
}

/// Every counted call site: `(file, fn, call)` → count.
fn found() -> BTreeMap<(String, String, String), usize> {
    let mut files = Vec::new();
    sources(&src_dir(), "", &mut files);
    let codes: Vec<(String, String)> = files
        .into_iter()
        .map(|(rel, path)| {
            let code = drop_test_modules(&strip(&std::fs::read_to_string(&path).unwrap()));
            (rel, code)
        })
        .collect();
    // First the wrappers each file re-exports, then the calls.
    let mut re = Reexports::new();
    for (rel, code) in &codes {
        for (m, names) in reexports_of(&take_uses(code, rel, &Reexports::new()).1, rel) {
            re.entry(m).or_default().extend(names);
        }
    }
    let mut out = BTreeMap::new();
    for (rel, code) in codes {
        for ((f, call), n) in calls_with(&code, &rel, &re) {
            out.insert((rel.clone(), f, call), n);
        }
    }
    out
}

fn allowed() -> BTreeMap<(String, String, String), usize> {
    let mut out = BTreeMap::new();
    let mut seen = Vec::new();
    for &(file, f, call, n, class) in ALLOWED {
        assert!(
            !seen.contains(&(file, f, call, class)),
            "{file} {f} {call} {class:?} listed twice"
        );
        seen.push((file, f, call, class));
        *out.entry((file.to_owned(), f.to_owned(), call.to_owned()))
            .or_insert(0) += n;
    }
    out
}

#[test]
fn no_new_direct_folder_io() {
    let found = found();
    let allowed = allowed();
    let mut rose = Vec::new();
    let mut fell = Vec::new();
    for ((file, f, call), n) in &found {
        let key = (file.clone(), f.clone(), call.clone());
        let row = format!("(\"{file}\", \"{f}\", \"{call}\", {n}, ?),");
        match allowed.get(&key) {
            Some(m) if m == n => {}
            Some(m) if m > n => fell.push(format!("{row} // allowed {m}")),
            Some(m) => rose.push(format!("{row} // allowed {m}")),
            None => rose.push(row),
        }
    }
    for ((file, f, call), m) in &allowed {
        if !found.contains_key(&(file.clone(), f.clone(), call.clone())) {
            fell.push(format!(
                "(\"{file}\", \"{f}\", \"{call}\", 0, ?), // allowed {m}"
            ));
        }
    }
    assert!(
        rose.is_empty(),
        "folder I/O goes through `SegmentStore` (#326): new or more direct calls\n{}",
        rose.join("\n")
    );
    assert!(
        fell.is_empty(),
        "fewer direct calls than allowed: lower the allowance in ALLOWED\n{}",
        fell.join("\n")
    );
}

/// Arch D55's end state: outside the local implementations (`folder/local.rs`, `lease/**`,
/// `fsio*`) and table C's modules, no direct folder I/O is left.
#[test]
#[ignore = "#326: enabled by Task 7"]
fn folder_and_lease_classes_are_empty_after_d55() {
    let left: Vec<String> = ALLOWED
        .iter()
        .filter(|(file, _, _, _, class)| match class {
            Folder => true,
            Lease => !file.starts_with("lease/"),
            ServerData | LocalImpl => false,
        })
        .map(|(file, f, call, n, class)| format!("{file} {f} {call} {n} {class:?}"))
        .collect();
    assert!(
        left.is_empty(),
        "direct folder or lease I/O left:\n{}",
        left.join("\n")
    );
}

#[test]
fn the_scanner_sees_through_comments_strings_and_test_modules() {
    let code = r##"
// fs::read(x)
fn a() { let s = "fs::read(x) {"; std::fs::read(p); let c = '{'; }
/* fs::write( */
impl X { fn b(&self) -> Result<(), E> { if p.is_dir() { fsio::write_once(d, n, b)?; } fsio::is_transient(&e); Ok(()) } }
fn c(x: [u8; 4]) { let r = r#"File::open("#; File::open(p); }
#[cfg(test)]
mod tests { fn d() { fs::read(p); } }
use crate::reserved::no_links;
fn e() { no_links(d); crate::reserved::no_links(d); s.refresh_listing(d); }
"##;
    let code = drop_test_modules(&strip(code));
    let got: Vec<_> = calls(&code, "x.rs")
        .into_iter()
        .map(|((f, call), n)| format!("{f} {call} {n}"))
        .collect();
    assert_eq!(
        got,
        [
            "a fs::read 1",
            "b .is_dir 1",
            "b fsio::write_once 1",
            "c File::open 1",
            "e reserved::no_links 2",
        ]
    );
    assert!(
        calls(
            &drop_test_modules(&strip(code_in_reserved())),
            "reserved.rs"
        )
        .is_empty()
    );
}

fn code_in_reserved() -> &'static str {
    "fn f() { no_links(d); }"
}

/// Names brought in by `use` (aliased or not) are counted where they are used, as are the
/// spellings that do not call (`fs::read` passed as a value).
#[test]
fn the_scanner_resolves_imports_and_bare_calls() {
    let code = r#"
use std::fs::{self as stdfs, File as F, Metadata, symlink_metadata as lstat};
use crate::fsio::{sync_dir, is_transient};
use crate::reserved::{no_links, subdirs};
use crate::paths;
fn a(m: &Metadata) { lstat(p); sync_dir(d); is_transient(&e); stdfs::read(p); F::open(p); F::options(); }
fn b() { subdirs(d); crate::reserved::dot_is_dir(p); paths::write_atomic(p, b); s.scan_for(d, k); v.map(stdfs::read); no_links(d); }
fn c() { p.try_exists(); p.is_symlink(); p.canonicalize(); File::create_new(p); let x = std::fs::read; }
"#;
    let code = drop_test_modules(&strip(code));
    let got: Vec<_> = calls(&code, "x.rs")
        .into_iter()
        .map(|((f, call), n)| format!("{f} {call} {n}"))
        .collect();
    assert_eq!(
        got,
        [
            "a File::open 1",
            "a File::options 1",
            "a fs::Metadata 1",
            "a fs::read 1",
            "a fs::symlink_metadata 1",
            "a fsio::sync_dir 1",
            "b .scan_for 1",
            "b fs::read 1",
            "b paths::write_atomic 1",
            "b reserved::dot_is_dir 1",
            "b reserved::no_links 1",
            "b reserved::subdirs 1",
            "c .canonicalize 1",
            "c .is_symlink 1",
            "c .try_exists 1",
            "c File::create_new 1",
            "c fs::read 1",
        ]
    );
}

/// Path methods, method paths passed as values, `DirBuilder`, a wrapper re-exported by
/// `pub use` (counted where it is used), and the scanner's `.scan(` told apart from an
/// iterator's `.scan(init, f)` and a plan's `.scan()`.
#[test]
fn the_scanner_counts_method_values_builders_and_reexports() {
    let lib = "pub use project_file::{Genesis, ProjectFile, read_project_file};";
    let (_, im) = take_uses(&strip(lib), "lib.rs", &Reexports::new());
    let re = reexports_of(&im, "lib.rs");
    let code = r#"
use crate::read_project_file as rp;
use std::fs::DirEntry;
fn d() { p.symlink_metadata(); p.read_link(); v.filter(Path::is_dir); v.filter(|p| PathBuf::exists(p)); e.map(DirEntry::metadata); fs::DirBuilder::new(); crate::read_project_file(d); rp(d); s.scan(&dir); it.scan(0, |a, b| x); vplan.scan(); }
"#;
    let got: Vec<_> = calls_with(&drop_test_modules(&strip(code)), "x.rs", &re)
        .into_iter()
        .map(|((f, call), n)| format!("{f} {call} {n}"))
        .collect();
    assert_eq!(
        got,
        [
            "d .read_link 1",
            "d .scan 1",
            "d .symlink_metadata 1",
            "d DirBuilder::new 1",
            "d DirEntry::metadata 1",
            "d Path::is_dir 1",
            "d PathBuf::exists 1",
            "d project_file::read_project_file 2",
        ]
    );
}
