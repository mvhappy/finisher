//! The `workspace` group's answers (arch D54 outputs; plan 7G Task 11): `workspace.list` and
//! `workspace.gc` as `@finisher/contracts` (`workspace.ts`) sends them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::item::out::resolved;

resolved! {
    /// `fin workspace ls`: the files, and `truncated` past 4,096.
    LsOutput {
        pub files: Vec<WorkspaceFile>,
        pub truncated: bool,
    }

    /// A file under `workspace/`: its path from the project folder, the session whose folder
    /// holds it (none under `shared/`), size, modification time (ms), whether its content is
    /// placed and used by the edit, and `unknown` when its folder is no session's of the project
    /// on this server, live, ended or removed (#731: gc never collects it).
    WorkspaceFile {
        pub path: String,
        #[serde(default)]
        pub session: Option<String>,
        pub size: u64,
        pub mtime: f64,
        pub registered: bool,
        #[serde(default)]
        pub unknown: Option<bool>,
    }

    /// `fin workspace gc`: the list (its hash, count, bytes and first 50 paths), what was
    /// deleted (with `dryRun`: what would be), what was skipped and why, the bytes freed, the
    /// folders it emptied and removed, and `more` when candidates are left for another run.
    GcOutput {
        pub list: GcList,
        pub deleted: Vec<String>,
        pub skipped: Vec<Skipped>,
        pub bytes: u64,
        /// The folders the deletion emptied and removed (#668; a dry run: 0).
        #[serde(default)]
        pub folders: Option<u64>,
        #[serde(default)]
        pub dry_run: Option<bool>,
        #[serde(default)]
        pub more: Option<bool>,
        /// `fin`'s own: a person's listing names the command that deletes it.
        #[serde(default)]
        pub fix: Option<String>,
    }

    /// A gc list as its card shows it.
    GcList {
        pub hash: String,
        #[serde(default)]
        pub count: Option<u64>,
        #[serde(default)]
        pub bytes: Option<u64>,
        #[serde(default)]
        pub paths: Option<Vec<String>>,
    }

    /// A listed file left alone: `changed`, `resumed`, `committed` or `busy`.
    Skipped {
        pub path: String,
        pub reason: SkipReason,
    }
}

/// Why a listed file was not deleted.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SkipReason {
    Changed,
    Resumed,
    Committed,
    Busy,
    Failed,
}
