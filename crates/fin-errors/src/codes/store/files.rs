//! The details of the store's project, database and rebuild codes (#323 Task 4a). Each takes the
//! job relays' `job`, `asset` and `fix` (`tests/job_codes.rs`: fin-store's sources run a job's
//! host side), and a record's the import relay's `seq` and `segment` where it can be one. A map
//! keyed by data (a branch → seq table) is any JSON: a closed type cannot declare its keys.

use fin_core::details_type;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

details_type! {
    /// `PROJECT_NOT_FOUND`: no project in a folder (`dir`, `path`, or `fin`'s `cwd` it searched
    /// up from), no project of this id (`projectId`), or a folder that now holds another project
    /// (`reason: changed`).
    "PROJECT_NOT_FOUND" ProjectNotFound {} ? {
        dir: String,
        path: String,
        cwd: String,
        project_id: String,
        reason: String,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `PROJECT_EXISTS`: a project at `path` already, or every folder for `name` in `root` taken.
    "PROJECT_EXISTS" ProjectExists {} ? {
        path: String,
        root: String,
        name: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `PROJECT_INVALID`: the project file at `path` does not read.
    "PROJECT_INVALID" ProjectInvalid {
        path: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `PROJECT_DB_MISSING`: project `projectId`'s database at `path` is gone.
    "PROJECT_DB_MISSING" ProjectDbMissing {
        project_id: String,
        path: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `PROJECT_DB_MISMATCH`: the database at `path` is project `dbProjectId`'s, not `projectId`'s.
    "PROJECT_DB_MISMATCH" ProjectDbMismatch {
        project_id: String,
        db_project_id: String,
        path: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `PROJECT_DIR_UNWRITABLE`: a write into the project folder at `path` failed (`reason`, the
    /// I/O error; `branch` for an export), or the server's project folder `root` (null: none is
    /// set) cannot be used (`error`).
    "PROJECT_DIR_UNWRITABLE" ProjectDirUnwritable {} ? {
        path: String,
        reason: String,
        branch: String,
        root: String,
        error: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `DB_TOO_NEW`: the database at `path` is at `dbVersion`, read from `minReaderVersion` on;
    /// this code reads `supported`.
    "DB_TOO_NEW" DbTooNew {
        path: String,
        db_version: u64,
        min_reader_version: u64,
        supported: u64,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `NOT_A_PROJECT_DB`: the file at `path` is no Finisher project database (SQLite's `reason`,
    /// its `applicationId` and `userVersion`, or a `minReaderVersion` that does not read).
    "NOT_A_PROJECT_DB" NotAProjectDb {
        path: String,
    } ? {
        reason: String,
        application_id: i64,
        user_version: i64,
        min_reader_version: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `VERIFY_FAILED` (`fin project verify`): the checks that `failed` (by name) and the whole
    /// `report` (any JSON: `project.verify`'s answer).
    "VERIFY_FAILED" VerifyFailed {
        report: Value,
        failed: Vec<String>,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `DB_CORRUPT`: the database at `path` is damaged (`problem`) and nothing rebuilds it.
    "DB_CORRUPT" DbCorrupt {
        path: String,
        problem: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `REBUILD_WOULD_LOSE`: a rebuild from the folder would drop `missing` records this database
    /// exported (through `exportedThrough`; the folder rebuilds through `rebuiltThrough`).
    "REBUILD_WOULD_LOSE" RebuildWouldLose {
        missing: u64,
        exported_through: u64,
        rebuilt_through: u64,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `GENESIS_MISMATCH`: segments written under another genesis than `expected`: the `files`
    /// the import leaves out, or the genesis hashes a rebuild `found`, with the `genesis` it
    /// would start from and where that came `from` (`database`, `projectFile`).
    "GENESIS_MISMATCH" GenesisMismatch {
        expected: String,
    } ? {
        files: Vec<String>,
        found: Vec<String>,
        genesis: GenesisShown,
        from: String,
        job: String, asset: String, fix: String,
    }
}

/// The genesis a rebuild would start from (`GENESIS_MISMATCH.genesis`): its name and rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenesisShown {
    pub name: String,
    pub rate: String,
}

details_type! {
    /// `RECORD_TOO_LARGE` (export): record `txId` at `seq` on `branch` is `bytes` long, past a
    /// segment's `limit`.
    "RECORD_TOO_LARGE" RecordTooLarge {
        branch: String,
        tx_id: String,
        seq: u64,
        bytes: u64,
        limit: u64,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `SEGMENT_COLLISION` (export): the segment at `path` of `branch` is another one (`reason`).
    "SEGMENT_COLLISION" SegmentCollision {
        path: String,
        branch: String,
        reason: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `PROJECT_COPY`: the folder at `path` is a copy of project `projectId`, whose `original`
    /// this server uses.
    "PROJECT_COPY" ProjectCopy {
        project_id: String,
        path: String,
        original: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `PROJECT_ORIGINAL_UNREACHABLE`: the `original` of project `projectId` cannot be reached to
    /// tell whether `path` is a copy: whether its parent is reachable, and the unmounted mount it
    /// is under (`originalMount`, `originalMountNetwork`; null when none).
    "PROJECT_ORIGINAL_UNREACHABLE" ProjectOriginalUnreachable {
        project_id: String,
        path: String,
        original: String,
        original_parent_reachable: bool,
    } ? {
        original_mount: String,
        original_mount_network: bool,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `DB_IN_USE`: another process holds the database's `lock` file.
    "DB_IN_USE" DbInUse {
        lock: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `REBUILD_DEFERRED`: a damaged database (`projectId`'s at `path`, `problem`) or a seed that
    /// differs waits for the project folder to read in full; `importError` the import's error
    /// (any JSON: an error of its own).
    "REBUILD_DEFERRED" RebuildDeferred {
        import_error: Value,
    } ? {
        project_id: String,
        path: String,
        problem: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `DB_ERROR`: the database or what it stores is not as written: an SQLite or decode error
    /// (`{}`), a chain of links that loops or runs past `max` (`reason`, `txId`, `at`), a branch
    /// index that loops (`loop`) or has a gap (`seq` expected, `found` or null), a branch with no
    /// snapshot (`reason`, `seq`), a lost connection (`reason: DISCONNECTED`), a custom `folder`
    /// with no lease authority.
    "DB_ERROR" DbError {} ? {
        reason: String,
        tx_id: String,
        at: String,
        max: u64,
        branch: String,
        #[serde(rename = "loop")]
        cycle: String,
        found: u64,
        folder: String,
        seq: u64, segment: String, line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `SEED_DIFFERS`, a status warning: the folder snapshots this database was rebuilt from
    /// differ from the log's replay at `seqs` (branch → seq: any JSON); `readOnly` the branches
    /// that wait; the rebuild is `rebuild` (`waiting`, `due`, with how many seeds it `discarded`)
    /// or `rebuildFailed` (its code).
    "SEED_DIFFERS" SeedDiffers {
        seqs: Value,
        compaction_waits: bool,
        read_only: Vec<String>,
    } ? {
        rebuild_failed: String,
        rebuild: String,
        discarded: u64,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `SEED_UNCOMPARED`, a status warning: the replay comparing the seeds at `seqs` (branch →
    /// seq: any JSON) is pending, its last step on `branch` failed (`replayFailed`, its code).
    "SEED_UNCOMPARED" SeedUncompared {
        seqs: Value,
        branch: String,
        replay_failed: String,
        compaction_waits: bool,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `SEED_PARTIAL`, a status warning: seeds at `seqs` (branch → seq: any JSON) this Finisher
    /// reads only in part; their supersede waits.
    "SEED_PARTIAL" SeedPartial {
        seqs: Value,
        supersede_waits: bool,
    } ? { job: String, asset: String, fix: String }
}
