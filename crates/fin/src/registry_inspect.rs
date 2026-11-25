//! The scoped reads' and `fin log`'s registry entries (review batch L), listed after the
//! settings commands in [`crate::registry::commands`]; their rows are here too.

use crate::registry::Command;
use crate::registry_rpcs::Row;

pub const INSPECT_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

/// The rows: the reads take a snapshot (`snapshot.get`, a helper, as for `view`); `log` sends
/// `history.log` (`tx.get` for one record, a helper).
pub const INSPECT_ROWS: &[Row] = &[
    // One row per line until the rows move (arch D54 Task 6).
];
