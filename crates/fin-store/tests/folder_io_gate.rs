//! A ratchet on direct project-folder I/O (#326, arch D55; plan
//! `docs/superpowers/plans/2026-11-23-arch-store-seam.md` Task 1).
//!
//! Every non-test source file of `fin-store` is scanned for the calls that touch a filesystem
//! (`fs::<fn>(`, `File::open|create`, `OpenOptions::new`, `.read_dir(`, `symlink_metadata`,
//! `.exists()`, `.is_file()`, `.is_dir()`, `.metadata()`, `.file_type()`, `fs::Metadata`,
//! `fsio::<fn>(`) and for the crate's wrappers around them called from outside their own
//! module (`reserved::no_links`, `project_file::{read_project_file, read_project_file_once,
//! write}`, `scan::{scan, stat_now, refresh_listing}`). Each call site is counted per file
//! and enclosing `fn` and compared with [`ALLOWED`], where it is classed by what it touches:
//! the project folder ([`Class::Folder`], moving behind `SegmentStore`), the lease's own files
//! ([`Class::Lease`], moving behind `LeaseAuthority`), server data ([`Class::ServerData`]) or
//! the local implementation's own primitives ([`Class::LocalImpl`]).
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
    ("backup.rs", "backup_to", "fs::remove_file", 1, ServerData),
    ("backup.rs", "backup_to", "fsio::rename_noreplace", 1, ServerData),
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
    ("collect.rs", "set_collect", "read_project_file", 1, Folder),
    ("compact/claim_sets.rs", "run", "fs::read", 2, Folder),
    ("compact/claim_sets.rs", "run", "fsio::sync_dir", 1, Folder),
    ("compact/claim_sets.rs", "run", "fsio::write_once", 1, Folder),
    ("compact/cleanup.rs", "orphans", "fsio::sync_dir", 1, Folder),
    ("compact/cleanup.rs", "remove_abandoned", "fsio::sync_dir", 1, Folder),
    ("compact/finish.rs", "delete_now", "fs::remove_file", 1, Folder),
    ("compact/finish.rs", "delete_now", "no_links", 1, Folder),
    ("compact/finish.rs", "run", "fsio::sync_dir", 2, Folder),
    ("compact/manifest.rs", "list", "fs::read_dir", 1, Folder),
    ("compact/manifest.rs", "list", "no_links", 1, Folder),
    ("compact/manifest.rs", "read", "fsio::read_uncached", 1, Folder),
    ("compact/mod.rs", "fsio_write", "fs::create_dir_all", 1, Folder),
    ("compact/mod.rs", "fsio_write", "fsio::read_uncached", 1, Folder),
    ("compact/mod.rs", "fsio_write", "fsio::write_once", 1, Folder),
    ("compact/mod.rs", "fsio_write", "no_links", 3, Folder),
    ("compact/pack.rs", "read_snapshot", "fsio::read_uncached", 1, Folder),
    ("compact/pack.rs", "read_snapshot", "no_links", 1, Folder),
    ("compact/state.rs", "present_files", ".is_file", 1, Folder),
    ("compact/state.rs", "present_files", ".metadata", 1, Folder),
    ("compact/state.rs", "present_files", "fs::read_dir", 1, Folder),
    ("compact/state.rs", "present_files", "fsio::is_placeholder", 1, Folder),
    ("compact/state.rs", "present_files", "no_links", 1, Folder),
    ("copies.rs", "canonical", "fs::canonicalize", 1, LocalImpl),
    ("copies.rs", "check", "read_project_file_once", 1, Folder),
    ("copies.rs", "holds_newest_segments", ".is_file", 1, Folder),
    ("copies.rs", "holds_newest_segments", "fs::symlink_metadata", 1, Folder),
    ("copies.rs", "holds_newest_segments", "no_links", 1, Folder),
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
    ("create.rs", "create_with", "read_project_file_once", 1, Folder),
    ("create.rs", "existing", "read_project_file_once", 1, Folder),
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
    ("export/mod.rs", "temp_dirs", "no_links", 2, Folder),
    ("export/policy.rs", "sweep", ".metadata", 1, Folder),
    ("export/policy.rs", "sweep", "fs::read_dir", 1, Folder),
    ("export/policy.rs", "sweep", "fs::remove_file", 1, Folder),
    ("export/policy.rs", "sweep", "no_links", 1, Folder),
    ("export/prepare.rs", "adoptable", "fs::read_dir", 1, Folder),
    ("export/prepare.rs", "adoptable", "fsio::read_uncached", 1, Folder),
    ("export/restore.rs", "write", ".is_dir", 1, Folder),
    ("export/restore.rs", "write", "fs::create_dir_all", 1, Folder),
    ("export/restore.rs", "write", "fsio::read_uncached", 1, Folder),
    ("export/restore.rs", "write", "fsio::write_once", 1, Folder),
    ("export/restore.rs", "write", "no_links", 2, Folder),
    ("export/step.rs", "read_back", "fsio::read_uncached", 1, Folder),
    ("export/step.rs", "run", "fs::create_dir_all", 1, Folder),
    ("export/step.rs", "run", "no_links", 2, Folder),
    ("export/step.rs", "write", "fs::write", 1, Folder),
    ("export/step.rs", "write", "fsio::write_once", 1, Folder),
    ("export/step.rs", "write", "no_links", 2, Folder),
    ("folder/local.rs", "<module>", "fs::Metadata", 1, LocalImpl),
    ("folder/local.rs", "guard", "no_links", 1, LocalImpl),
    ("folder/local.rs", "list", ".metadata", 1, LocalImpl),
    ("folder/local.rs", "list", "fs::read_dir", 1, LocalImpl),
    ("folder/local.rs", "listed", ".file_type", 1, LocalImpl),
    ("folder/local.rs", "listed", ".is_dir", 1, LocalImpl),
    ("folder/local.rs", "listed", ".is_file", 1, LocalImpl),
    ("folder/local.rs", "listed", "fsio::is_placeholder", 1, LocalImpl),
    ("folder/local.rs", "make_dir", "fs::create_dir_all", 1, LocalImpl),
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
    ("folder/local.rs", "refresh_listing", "refresh_listing", 1, LocalImpl),
    ("folder/local.rs", "remove", "fs::remove_file", 1, LocalImpl),
    ("folder/local.rs", "remove_empty_root", "fs::remove_dir", 1, LocalImpl),
    ("folder/local.rs", "stat", "fs::symlink_metadata", 1, LocalImpl),
    ("folder/local.rs", "sync_dir", "fsio::sync_dir", 1, LocalImpl),
    ("folder/local.rs", "validate", "no_links", 1, LocalImpl),
    ("fsio.rs", "in_place", "OpenOptions::new", 1, LocalImpl),
    ("fsio.rs", "modified_on_server", ".metadata", 1, LocalImpl),
    ("fsio.rs", "read_aligned", ".metadata", 1, LocalImpl),
    ("fsio.rs", "read_dropping_cache", "File::open", 1, LocalImpl),
    ("fsio.rs", "read_uncached_os", "File::open", 1, LocalImpl),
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
    ("fsio/placeholder.rs", "<module>", "fs::Metadata", 1, LocalImpl),
    ("fsio/placeholder.rs", "hydrating_with", "fs::symlink_metadata", 1, LocalImpl),
    ("identity.rs", "dir_born", "fs::metadata", 1, ServerData),
    ("identity.rs", "dir_identity", "OpenOptions::new", 1, ServerData),
    ("identity.rs", "dir_identity", "fs::metadata", 1, ServerData),
    ("identity.rs", "file_identity", "OpenOptions::new", 1, LocalImpl),
    ("identity.rs", "os_machine_id", "fs::read_to_string", 1, ServerData),
    ("identity.rs", "read", "fs::read_to_string", 2, ServerData),
    ("import/hydrate.rs", "read_through", "File::open", 1, Folder),
    ("import/hydrate.rs", "read_through", "no_links", 1, Folder),
    ("import/hydrate.rs", "run", "fs::symlink_metadata", 1, Folder),
    ("import/read.rs", "folder", ".is_dir", 1, Folder),
    ("import/read.rs", "folder", "stat_now", 1, Folder),
    ("import/read.rs", "read", "read_project_file_once", 1, Folder),
    ("lease/acquire/publish.rs", "create_in_place", "OpenOptions::new", 1, Lease),
    ("lease/acquire/publish.rs", "create_in_place", "fs::remove_file", 1, Lease),
    ("lease/acquire/publish.rs", "create_in_place", "fsio::sync_file", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "OpenOptions::new", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "fs::remove_file", 2, Lease),
    ("lease/acquire/publish.rs", "create_record", "fsio::read_uncached_once", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "fsio::sync_dir", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "fsio::sync_file", 1, Lease),
    ("lease/acquire/publish.rs", "create_record", "no_links", 1, Lease),
    ("lease/acquire/publish.rs", "publish", "fs::hard_link", 1, Lease),
    ("lease/acquire/publish.rs", "publish", "fsio::links_unsupported", 1, Lease),
    ("lease/acquire/publish.rs", "publish", "fsio::rename_noreplace", 1, Lease),
    ("lease/acquire/publish.rs", "remove_temps", "fs::read_dir", 1, Lease),
    ("lease/acquire/publish.rs", "remove_temps", "fs::remove_file", 1, Lease),
    ("lease/acquire/publish.rs", "remove_temps", "no_links", 1, Lease),
    ("lease/acquire/take.rs", "restore", "fsio::write_in_place", 2, Lease),
    ("lease/acquire/take.rs", "restore", "no_links", 1, Lease),
    ("lease/acquire/take.rs", "take", "fsio::write_in_place", 3, Lease),
    ("lease/acquire/take.rs", "take", "no_links", 2, Lease),
    ("lease/claim.rs", "create", "OpenOptions::new", 1, Lease),
    ("lease/claim.rs", "create", "fs::remove_file", 1, Lease),
    ("lease/claim.rs", "create", "fsio::sync_file", 1, Lease),
    ("lease/claim.rs", "create", "no_links", 1, Lease),
    ("lease/claim.rs", "highest_segment_epoch", "fs::read_dir", 1, Folder),
    ("lease/claim.rs", "list_once", ".metadata", 1, Lease),
    ("lease/claim.rs", "list_once", "File::open", 1, Lease),
    ("lease/claim.rs", "list_once", "fs::read_dir", 1, Lease),
    ("lease/claim.rs", "list_once", "fsio::modified_on_server", 1, Lease),
    ("lease/claim.rs", "owner", "fsio::read_uncached_once", 1, Lease),
    ("lease/claim.rs", "remove", "fs::remove_file", 1, Lease),
    ("lease/claim.rs", "remove", "no_links", 1, Lease),
    ("lease/claim.rs", "remove_below", "fs::remove_file", 1, Lease),
    ("lease/claim.rs", "remove_below", "no_links", 1, Lease),
    ("lease/clock.rs", "fresh_mtime", "OpenOptions::new", 1, Lease),
    ("lease/clock.rs", "fresh_mtime", "fsio::modified_on_server", 1, Lease),
    ("lease/clock.rs", "probe", "fsio::write_in_place_or_create", 1, Lease),
    ("lease/heartbeat.rs", "beat", "fsio::write_in_place", 1, Lease),
    ("lease/heartbeat.rs", "beat", "no_links", 1, Lease),
    ("lease/record.rs", "injected", "fsio::read_uncached_once", 2, Lease),
    ("lease/record.rs", "read", "fsio::read_uncached_once", 1, Lease),
    ("lease/registry.rs", "key", "fs::canonicalize", 1, Lease),
    ("lease/release.rs", "release", "fsio::write_in_place", 3, Lease),
    ("lease/release.rs", "release", "no_links", 1, Lease),
    ("lease/server_lock.rs", "try_lock", "OpenOptions::new", 1, ServerData),
    ("locality.rs", "resolve_existing", "fs::canonicalize", 1, LocalImpl),
    ("migrations/mod.rs", "check", ".exists", 1, ServerData),
    ("migrations/mod.rs", "open_inspect", ".exists", 1, ServerData),
    ("open.rs", "open_with", ".is_file", 1, ServerData),
    ("open.rs", "open_with", "read_project_file", 1, Folder),
    ("open.rs", "start", "fs::create_dir_all", 1, Folder),
    ("orphans.rs", "look", ".is_dir", 1, Folder),
    ("orphans.rs", "look", "fs::symlink_metadata", 3, Folder),
    ("orphans.rs", "look", "read_project_file_once", 1, Folder),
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
    ("project_file.rs", "refresh_listings", "refresh_listing", 2, Folder),
    ("project_file.rs", "sweep", "fs::remove_file", 1, Folder),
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
    ("rebuild/seeds.rs", "read", "no_links", 1, Folder),
    ("rebuild/store.rs", "rebuild", ".exists", 1, ServerData),
    ("rebuild/store.rs", "rebuild", "fsio::rename_noreplace", 1, ServerData),
    ("rebuild/store.rs", "rebuild", "read_project_file", 1, Folder),
    ("rebuild/store.rs", "rebuild_project", ".is_file", 1, ServerData),
    ("rebuild/store.rs", "rebuild_project", "read_project_file", 1, Folder),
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
    ("reserved.rs", "no_links", "fs::symlink_metadata", 1, Folder),
    ("reserved.rs", "subdirs", ".file_type", 1, Folder),
    ("reserved.rs", "subdirs", ".is_dir", 1, Folder),
    ("reserved.rs", "subdirs", "fs::read_dir", 1, Folder),
    ("scan/file.rs", "<module>", "fs::Metadata", 5, Folder),
    ("scan/file.rs", "conflicted_dir", ".is_dir", 1, Folder),
    ("scan/file.rs", "conflicted_dir", "no_links", 1, Folder),
    ("scan/file.rs", "entry", ".is_file", 1, Folder),
    ("scan/file.rs", "entry", "fsio::is_placeholder", 1, Folder),
    ("scan/file.rs", "read", "fsio::read_uncached", 1, Folder),
    ("scan/mod.rs", "<module>", "fs::Metadata", 1, Folder),
    ("scan/mod.rs", "list", ".metadata", 1, Folder),
    ("scan/mod.rs", "list", "fs::read_dir", 1, Folder),
    ("scan/mod.rs", "list", "no_links", 2, Folder),
    ("scan/mod.rs", "refresh_listing", "OpenOptions::new", 1, Folder),
    ("scan/mod.rs", "refresh_listing", "fs::remove_file", 1, Folder),
    ("scan/mod.rs", "stat_now", "fs::Metadata", 1, Folder),
    ("scan/mod.rs", "stat_now", "fs::metadata", 1, Folder),
    ("scan/mod.rs", "walk", ".is_dir", 4, Folder),
    ("scan/mod.rs", "walk", "no_links", 3, Folder),
    ("server_id.rs", "create", "OpenOptions::new", 1, ServerData),
    ("server_id.rs", "create", "fs::remove_file", 1, ServerData),
    ("server_id.rs", "create", "fsio::rename_noreplace", 1, ServerData),
    ("server_id.rs", "create", "fsio::sync_dir", 1, ServerData),
    ("server_id.rs", "create", "fsio::sync_file", 1, ServerData),
    ("server_id.rs", "lock", "OpenOptions::new", 1, ServerData),
    ("server_id.rs", "lock", "fs::create_dir_all", 1, ServerData),
    ("server_id.rs", "mark_shared", ".exists", 1, ServerData),
    ("server_id.rs", "mark_shared", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "marked_shared", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "read", "fs::read_to_string", 1, ServerData),
    ("server_id.rs", "read_or_create", "fs::create_dir_all", 2, ServerData),
    ("server_id.rs", "server_identity", "fs::read", 1, ServerData),
    ("server_id.rs", "server_identity", "fs::read_to_string", 1, ServerData),
    ("status/mod.rs", "project_file_copies", "fs::read_dir", 1, Folder),
    ("storage_kind/probe.rs", "canon", "fs::canonicalize", 1, LocalImpl),
    ("storage_kind/probe.rs", "markers", ".is_dir", 1, LocalImpl),
    ("storage_kind/probe.rs", "markers", "fs::read_dir", 1, LocalImpl),
    ("storage_kind/probe.rs", "markers", "fs::symlink_metadata", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", ".file_type", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", "fs::read_dir", 1, LocalImpl),
    ("storage_kind/probe.rs", "probe", "fs::read_to_string", 2, LocalImpl),
    ("storage_kind/probe.rs", "real_path", "fs::canonicalize", 1, LocalImpl),
    ("storage_kind/probe.rs", "unix_path_provider", "fs::read_to_string", 1, LocalImpl),
    ("tick.rs", "reread_project_file", "read_project_file_once", 1, Folder),
    ("verify/folder.rs", "genesis_disagree", "scan::scan", 1, Folder),
    ("verify/folder.rs", "read", "scan::scan", 1, Folder),
    ("verify/folder.rs", "read", "stat_now", 1, Folder),
    ("verify/mod.rs", "genesis", "read_project_file_once", 1, Folder),
];

/// Pure helpers under `fsio::` that touch no file.
const PURE_FSIO: &[&str] = &["is_transient"];

/// The crate's wrappers around folder I/O, counted outside the module (path prefix under
/// `src/`) that defines them.
const WRAPPERS: &[(&str, &str)] = &[
    ("no_links", "reserved.rs"),
    ("read_project_file", "project_file.rs"),
    ("read_project_file_once", "project_file.rs"),
    ("project_file::write", "project_file.rs"),
    ("scan::scan", "scan/"),
    ("stat_now", "scan/"),
    ("refresh_listing", "scan/"),
];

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

/// The call matched at `i` of `c` (stripped code of `file`), if any.
fn call_at(c: &[char], i: usize, file: &str) -> Option<String> {
    let before = if i == 0 { '\0' } else { c[i - 1] };
    for m in [
        ".exists()",
        ".is_file()",
        ".is_dir()",
        ".metadata()",
        ".file_type()",
        ".read_dir(",
    ] {
        if starts(c, i, m) {
            return Some(m.trim_end_matches("()").trim_end_matches('(').to_owned());
        }
    }
    if ident_char(before) {
        return None;
    }
    for m in ["File::open(", "File::create(", "OpenOptions::new("] {
        if starts(c, i, m) {
            return Some(m.trim_end_matches('(').to_owned());
        }
    }
    for prefix in ["fs::", "fsio::"] {
        if starts(c, i, prefix) {
            let id = ident_at(c, i + prefix.len())?;
            let after = c.get(i + prefix.len() + id.chars().count()).copied();
            if prefix == "fs::" && id == "Metadata" {
                return Some("fs::Metadata".into());
            }
            let is_fn = id.starts_with(|ch: char| ch.is_lowercase()) && after == Some('(');
            if is_fn && !(prefix == "fsio::" && PURE_FSIO.contains(&id.as_str())) {
                return Some(format!("{prefix}{id}"));
            }
            return None;
        }
    }
    if starts(c, i, "symlink_metadata") && !(i >= 4 && starts(c, i - 4, "fs::")) {
        return Some("symlink_metadata".into());
    }
    // A method of the same name (`SegmentStore::refresh_listing`) is not the wrapper.
    if before == '.' {
        return None;
    }
    for (name, home) in WRAPPERS {
        if file.starts_with(home) {
            continue;
        }
        // `scan::scan` and `project_file::write` only with their path; the bare names are
        // too common.
        let n = name.chars().count();
        if starts(c, i, name) && c.get(i + n) == Some(&'(') && !(i >= 3 && starts(c, i - 3, "fn "))
        {
            return Some((*name).to_owned());
        }
    }
    None
}

/// `(enclosing fn, call)` → count for the stripped, test-free `code` of `file`.
fn calls(code: &str, file: &str) -> BTreeMap<(String, String), usize> {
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
        if let Some(call) = call_at(&c, i, file) {
            let f = stack
                .last()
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
    let mut out = BTreeMap::new();
    for (rel, path) in files {
        let code = drop_test_modules(&strip(&std::fs::read_to_string(&path).unwrap()));
        for ((f, call), n) in calls(&code, &rel) {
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
            "e no_links 2",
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
