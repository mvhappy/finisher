//! The customisation feature's error codes (plan 2026-11-28 sub-project 8I, Task 4; first-class
//! spec fc §9): the name resolver's refusals (fc §4.4, §4.5), `customise.set`'s (§4.3, §4.8), an
//! unknown profile (§4.7), and two status warnings (`PROFILE_CHANGED`, `CUSTOMISE_EDITED`) that
//! `server.status`, `fin status` and a session's start carry, never the error a command exits
//! with. `PLUGIN_NOT_ENABLED_FOR_PROJECT` is a plugins code (`plugins/lifecycle.rs`);
//! `WORKFLOW_CHANGED` is 8L's.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "customise";

pub const CODES: &[Entry] = &[
    // A short name nothing defines (or a command given no name and no default), a capability
    // with several providers and no default (fc §4.4, §4.5): name one, qualified.
    Entry::typed::<NameUnqualified>(F, Validation),
    Entry::typed::<ProviderAmbiguous>(F, Conflict),
    // `customise.set` (fc §4.3, §4.8): a key the kernel table does not hold, one `managed` fixes,
    // one a project may not set; a profile id nothing defines (§4.7).
    Entry::typed::<CustomiseKeyUnknown>(F, Validation),
    Entry::typed::<CustomiseLocked>(F, Denied),
    Entry::typed::<CustomiseNotProjectSettable>(F, Validation),
    // A personal key's value over its cap (sub-project 9 Task 46, plan decision P6).
    Entry::typed::<CustomiseValueTooLarge>(F, Validation),
    Entry::typed::<ProfileUnknown>(F, Validation),
    // Status warnings (fc §4.7, §4.2), the class of the other status warnings: an active profile
    // whose content left its pin, guarded values edited outside `customise.set`.
    Entry::typed::<ProfileChanged>(F, Unavailable),
    Entry::typed::<CustomiseEdited>(F, Unavailable),
];

/// A customisation layer (owner answer 3): the value order `kernel < bundled < plugin < server <
/// user < folder < project < local`, with `managed` as the ceiling; `folder` is reserved (in the
/// order, never read). The spec body's `workspace` is `server`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CustomiseLayer {
    Kernel,
    Bundled,
    Plugin,
    Server,
    User,
    Folder,
    Project,
    Local,
    Managed,
}

/// Why `NAME_UNQUALIFIED` has no `name`: a command that needs a definition was given none and
/// no default resolves (fc §2.5).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NameUnqualifiedReason {
    NoDefault,
}

/// `NAME_UNQUALIFIED` (fc §4.4, §9): the short `name` of alias kind `kind` has no alias and no
/// `@local`, trusted-project, kernel or bundled definition; `candidates` are installed plugins'
/// qualified ids (the `fix` spells them). Without a `name`, `reason: noDefault`: nothing was
/// named and no default resolves, for instance `fin render` with `@finisher/formats` disabled.
/// The fields are flat optionals, as the plan types them: the resolver (Task 6) sends one of the
/// two shapes, and the catalogue does not refuse a mix of them.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NameUnqualified {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<NameUnqualifiedReason>,
}

impl Details for NameUnqualified {
    const CODE: &'static str = "NAME_UNQUALIFIED";
}

/// `PROVIDER_AMBIGUOUS` (fc §4.5): several plugins provide `capability`, no layer sets
/// `defaults.provider.<capability>` and no bundled one decides; `candidates` are their ids.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderAmbiguous {
    pub capability: String,
    pub candidates: Vec<String>,
}

impl Details for ProviderAmbiguous {
    const CODE: &'static str = "PROVIDER_AMBIGUOUS";
}

/// `CUSTOMISE_KEY_UNKNOWN` (fc §4.3): `customise.set` named a `key` the kernel key table does not
/// hold (on read, a newer server's key is listed `ignored` instead).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomiseKeyUnknown {
    pub key: String,
}

impl Details for CustomiseKeyUnknown {
    const CODE: &'static str = "CUSTOMISE_KEY_UNKNOWN";
}

/// Who holds a locked key: only the `managed` ceiling does.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CustomiseLockedBy {
    Managed,
}

/// `CUSTOMISE_LOCKED` (fc §4.3): `managed` fixes `key`, so no layer below it may set it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomiseLocked {
    pub key: String,
    pub by: CustomiseLockedBy,
}

impl Details for CustomiseLocked {
    const CODE: &'static str = "CUSTOMISE_LOCKED";
}

/// `CUSTOMISE_NOT_PROJECT_SETTABLE` (fc §4.3): `key` is not `projectSettable`, so neither the
/// `project` nor the `local` layer may set it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomiseNotProjectSettable {
    pub key: String,
}

impl Details for CustomiseNotProjectSettable {
    const CODE: &'static str = "CUSTOMISE_NOT_PROJECT_SETTABLE";
}

/// `CUSTOMISE_VALUE_TOO_LARGE` (sub-project 9 Task 46): the value sent for the personal `key` is
/// `size` bytes as JSON indented by two spaces, more than the `max` its key holds; nothing was
/// written.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomiseValueTooLarge {
    pub key: String,
    pub max: u64,
    pub size: u64,
}

impl Details for CustomiseValueTooLarge {
    const CODE: &'static str = "CUSTOMISE_VALUE_TOO_LARGE";
}

/// `PROFILE_UNKNOWN` (fc §4.7): no installed pack or `@local` pack defines the profile `id`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProfileUnknown {
    pub id: String,
}

impl Details for ProfileUnknown {
    const CODE: &'static str = "PROFILE_UNKNOWN";
}

/// `PROFILE_CHANGED` (a status warning, fc §4.7): the active profile `id` that `layer` switched on
/// no longer matches its pin, so it stopped applying until the person switches it on again.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProfileChanged {
    pub id: String,
    pub layer: CustomiseLayer,
}

impl Details for ProfileChanged {
    const CODE: &'static str = "PROFILE_CHANGED";
}

/// `CUSTOMISE_EDITED` (a status warning, fc §4.2): guarded `keys` of `layer` (or its `@local`
/// agent-facing definitions) changed other than through `customise.set`; it clears when a person
/// acknowledges it (`customise.ack`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomiseEdited {
    pub layer: CustomiseLayer,
    pub keys: Vec<String>,
}

impl Details for CustomiseEdited {
    const CODE: &'static str = "CUSTOMISE_EDITED";
}
