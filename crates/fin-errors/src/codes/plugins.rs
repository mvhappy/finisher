//! The plugins feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "plugins";

pub const CODES: &[Entry] = &[
    // Plugins (8A Tasks 9b, 10, 12c): a version a signed advisory revoked; a bundled plugin
    // whose files are not what the app was built with; a plan approved without accepting its
    // copyleft terms or its third-party code.
    Entry::open(F, "PLUGIN_REVOKED", Denied),
    Entry::open(F, "PLUGIN_BUNDLED_MISMATCH", Denied),
    Entry::open(F, "COPYLEFT_NOT_ACCEPTED", Denied),
    Entry::open(F, "THIRD_PARTY_CODE_NOT_ACCEPTED", Denied),
    // A plugin call or commit whose permission the job's rights (invoker ∩ grants) lack
    // (8B Task 6; `details.perm`).
    Entry::open(F, "PLUGIN_PERMISSION_DENIED", Denied),
    // Plugin egress (8B Task 8, spec §9.3): an origin the plugin was not approved for
    // (`details.origin`), a scheme other than HTTPS, a name or literal that is (or resolves to)
    // a private, loopback, link-local, CGNAT, multicast or unspecified address, a request naming
    // a secret grant (no injection before 8G; `details.name`).
    Entry::open(F, "EGRESS_DENIED", Denied),
    Entry::open(F, "EGRESS_NOT_HTTPS", Denied),
    Entry::open(F, "EGRESS_PRIVATE_ADDRESS", Denied),
    Entry::open(F, "SECRET_MISSING", Denied),
    // A plugin's request body over 768,000 bytes, a response over 64 MiB, or a job holding too
    // many bodies (8B Task 8; `details.what`, `limit`).
    Entry::open(F, "EGRESS_TOO_LARGE", Validation),
    Entry::open(F, "PLUGIN_NOT_FOUND", Validation),
    // Plugin commands (sp8b Task 9): arguments outside the command's schema; a transaction the
    // plugin returned that fin-core refuses (or from a command that does not write).
    Entry::open(F, "PLUGIN_COMMAND_ARGS", Validation),
    Entry::open(F, "PLUGIN_TX_INVALID", Validation),
    // Packages and manifests (8A Tasks 2–3): a manifest or package that breaks the rules
    // (`details.path`, `details.reason`), a contribution this host does not consume, an unsafe
    // or oversized package, a host API, platform or Node version it does not fit.
    Entry::open(F, "PLUGIN_MANIFEST_INVALID", Validation),
    Entry::open(F, "PLUGIN_CONTRIBUTION_UNSUPPORTED", Validation),
    Entry::open(F, "PACKAGE_UNSAFE", Validation),
    Entry::open(F, "PACKAGE_TOO_LARGE", Validation),
    Entry::open(F, "PLUGIN_HOST_API", Validation),
    Entry::open(F, "PLUGIN_PLATFORM", Validation),
    Entry::open(F, "PLUGIN_NODE_VERSION", Validation),
    Entry::typed::<PluginHostTooOld>(F, Validation),
    Entry::typed::<PluginCommandRepointed>(F, Validation),
    Entry::typed::<PluginCommandRenamed>(F, Validation),
    // The lifecycle (8A Task 9b): a plan gone or expired, or no longer what is installed;
    // nothing installed under that id; that version already installed; an older version
    // without `--allow-downgrade`; a bundled plugin (it updates with the app).
    Entry::open(F, "PLAN_EXPIRED", Validation),
    Entry::open(F, "PLAN_MISMATCH", Validation),
    Entry::open(F, "PLUGIN_NOT_INSTALLED", Validation),
    Entry::open(F, "PLUGIN_ALREADY_INSTALLED", Validation),
    Entry::open(F, "PLUGIN_DOWNGRADE_REFUSED", Validation),
    Entry::open(F, "PLUGIN_BUNDLED", Validation),
    // A plugin job's process crashed, hung or broke the envelope (sp8 §13; sp8b Task 4).
    Entry::open(F, "PLUGIN_CRASHED", Conflict),
    Entry::open(F, "PLUGIN_TIMEOUT", Conflict),
    Entry::open(F, "PLUGIN_PROTOCOL", Conflict),
    // A plugin job's output file failed its checks (`{reason}`; sp8 §13, sp8b Tasks 12-15).
    Entry::open(F, "PLUGIN_OUTPUT_INVALID", Conflict),
    // A plugin's command failed for a non-protocol reason (`{reason?}`), or with a code of the
    // plugin's own (kept out of every record).
    Entry::open(F, "PLUGIN_COMMAND_FAILED", Conflict),
    // Plugins (8A): a manifest over 256 KiB; several registries list the plugin (or its
    // registry's root changed, `details.reason: rootChanged`): name one with `--registry`.
    Entry::open(F, "MANIFEST_TOO_LARGE", Usage),
    Entry::open(F, "PLUGIN_DISABLED", Unavailable),
    Entry::open(F, "PLUGIN_RUNTIME_UNAVAILABLE", Unavailable),
    // A code plugin stopped after three crashes in ten minutes (sp8b Tasks 4, 5).
    Entry::open(F, "PLUGIN_CRASH_LOOP", Unavailable),
    // A plugin call from a process whose authority key was retired by a policy generation
    // change (sp8b Task 7, spec §3.3): run the command again, it starts under the new key.
    Entry::open(F, "PLUGIN_AUTHORITY_RETIRED", Unavailable),
    // Plugin egress (8B Task 8): the 120 s cap, the plugin's 10 requests a second
    // (`details.retryAfterMs`), a name that does not resolve or an origin that does not answer.
    Entry::open(F, "EGRESS_TIMEOUT", Unavailable),
    Entry::open(F, "EGRESS_RATE_LIMITED", Unavailable),
    Entry::open(F, "EGRESS_UNREACHABLE", Unavailable),
    Entry::open(F, "TOO_MANY_PLANS", Unavailable),
    Entry::open(F, "TOO_MANY_SUGGESTIONS", Unavailable),
    // Found by the wider scan (#100 review): a plugin's model licensed outside the model licence
    // list (fin-plugin-api `validate`, relayed by the manifest check). `internal`, as raised.
    Entry::open(F, "MODEL_LICENCE_REFUSED", Internal),
];

/// `PLUGIN_HOST_TOO_OLD` (sp8 §6.1, #652): a registry version whose signed metadata this host
/// cannot use, refused before the download; the fix is to update Finisher.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginHostTooOld {
    /// The plugin's id.
    pub id: String,
    /// The version refused.
    pub version: String,
    /// The signed keys this host does not understand (`kind` or `platforms` for a value it does
    /// not know).
    pub keys: Vec<String>,
}

impl Details for PluginHostTooOld {
    const CODE: &'static str = "PLUGIN_HOST_TOO_OLD";
}

/// `PLUGIN_COMMAND_REPOINTED` (#727, owner decision (b) on #550): a version offers a command
/// spelling that names another command of the plugin (a name set split or joined), refused by
/// the registry's publish gate against every published version and by the host's install plan
/// and commit against its record of names. Sets never merge.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginCommandRepointed {
    /// The plugin's id.
    pub id: String,
    /// The version refused; absent when the host's commit refuses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub names: Vec<RepointedName>,
}

/// One spelling offered for another command's set.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepointedName {
    /// The spelling, bare (`tidy`).
    pub name: String,
    /// The command the version offers it for.
    pub command: String,
    /// The command its set names.
    pub was: String,
}

impl Details for PluginCommandRepointed {
    const CODE: &'static str = "PLUGIN_COMMAND_REPOINTED";
}

/// `PLUGIN_COMMAND_RENAMED` (#727, owner decision (a) on #550): a version breaks the alias
/// window against the version before it, refused by the publish gate and by an update's plan.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginCommandRenamed {
    /// The plugin's id.
    pub id: String,
    /// The version refused.
    pub version: String,
    /// The version it was compared with.
    pub from: String,
    pub changes: Vec<NameChange>,
}

/// One change the window refuses.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NameChange {
    pub reason: NameChangeReason,
    /// The spelling (for `noAlias` and `removedEarly`, the removed command's name; for
    /// `notRemoved`, the declared name).
    pub name: String,
    /// The command of the version that names it (for `noAlias`, the new command; for
    /// `removedEarly`, the removed one; for `notRemoved`, the one still naming it, else the
    /// declared name).
    pub command: String,
}

/// `dropped`: a spelling of a command that lives on is gone; `retiredEarly`: a name or live
/// alias turned retired without a higher major version (0.x: minor); `revived`: a retired
/// alias runs again; `noAlias`: a command went with all its names while a new one came, and
/// its removal was not declared; `removedEarly`: a command went with all its names without a
/// higher major version (0.x: minor; #747); `notRemoved`: a command declared removed
/// (`--removes`) did not go.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum NameChangeReason {
    Dropped,
    RetiredEarly,
    Revived,
    NoAlias,
    RemovedEarly,
    NotRemoved,
}

impl Details for PluginCommandRenamed {
    const CODE: &'static str = "PLUGIN_COMMAND_RENAMED";
}
