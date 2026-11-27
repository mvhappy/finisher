//! The cli feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in errors plan Task 4a.

use fin_core::details_type;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "cli";

pub const CODES: &[Entry] = &[
    Entry::typed::<ConsoleNeedsTty>(F, Denied),
    Entry::typed::<ConfirmationRequired>(F, Denied),
    // Open (#323 Task 4a): `alternatives` is a list of names at most sites but clap's suggestion,
    // one string, at `fin`'s `clap_usage`, whose `context` is a map keyed by clap's context kinds.
    Entry::open(F, "USAGE", Usage),
    Entry::typed::<WaitTimeout>(F, Unavailable),
    Entry::typed::<GuideTopicUnknown>(F, Validation),
    Entry::typed::<CommandRetired>(F, Usage),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::typed::<ProtocolError>(F, Internal),
];

/// `COMMAND_RETIRED` (arch D54, #325): a retired command alias, on the command line, in a
/// `batch` line or in an `apply` edit (there inside `APPLY_INVALID`), or a retired alias of a
/// plugin command in `plugin.command.run` (#727; `command` and `use` its full
/// `plugin:<id>/<command>` names).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandRetired {
    /// The retired alias as written.
    pub command: String,
    /// The command's current name.
    #[serde(rename = "use")]
    pub use_name: String,
    /// The `batch` line that named it (1-based). In `apply` the error sits inside
    /// `APPLY_INVALID` as `{command, use}`, the edit at `APPLY_INVALID.details.index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl Details for CommandRetired {
    const CODE: &'static str = "COMMAND_RETIRED";
}

details_type! {
    /// `CONSOLE_NEEDS_TTY` (the server's console): `command` needs an interactive terminal, or
    /// this terminal cannot hide a typed secret (`reason: noSecretPrompt`).
    "CONSOLE_NEEDS_TTY" ConsoleNeedsTty {} ? { command: String, reason: String }
}

details_type! {
    /// `CONFIRMATION_REQUIRED`: a change only a person may confirm, at the console or in the app
    /// (`where`), refused for `reason` (`missing`, `wrong`, `expired`; the console's own
    /// `cancelled`, `mismatch`, `uacDeclined`, `devManifestChanging`); `tag` the RPC or flag.
    "CONFIRMATION_REQUIRED" ConfirmationRequired {
        reason: String,
    } ? {
        tag: String,
        #[serde(rename = "where")]
        place: String,
    }
}

details_type! {
    /// `WAIT_TIMEOUT`: what was waited for did not end in `timeoutMs`: the `jobs` (`fin wait`,
    /// `jobs.wait`), a media request's `job` (its waiter adds it) or a probe's file `path`, an agent's
    /// children (`ids`, with each one's state as `children`).
    "WAIT_TIMEOUT" WaitTimeout {} ? {
        jobs: Vec<String>,
        timeout_ms: u64,
        job: String,
        path: String,
        ids: Vec<String>,
        children: Vec<WaitChild>,
        asset: String,
        fix: String,
    }
}

/// One child of an agent's wait (`WAIT_TIMEOUT.children`): its session id, status, and whether it
/// is still queued.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitChild {
    pub child: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<bool>,
}

details_type! {
    /// `GUIDE_TOPIC_UNKNOWN` (`agent.guide`): no guide `topic` of that name; `topics` the slugs.
    "GUIDE_TOPIC_UNKNOWN" GuideTopicUnknown {
        topic: String,
        topics: Vec<String>,
    }
}

details_type! {
    /// `PROTOCOL_ERROR` (`fin`'s client): a frame `fin` cannot read (`frame`, any JSON), or a line
    /// past `max` bytes from the `endpoint`; a commit sent then names its `txId` (it may or may
    /// not have landed).
    "PROTOCOL_ERROR" ProtocolError {} ? {
        frame: Value,
        endpoint: String,
        max: u64,
        tx_id: String,
    }
}
