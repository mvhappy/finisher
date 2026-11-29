//! "Agents may call this plugin unasked" (8J Task 2, Decision 4; plugins-first-class §14.0
//! answer 10): the plan offers the question when the new version holds `net` or `secrets`, and
//! says when an update resets a person's "unasked" to ask because it widens what agents could
//! reach without being asked: `net` or `secrets` added, a `net` origin added, a `secrets` name
//! added, `secrets` `brokered` → `raw`. `finisherd` writes the record from the plan; the bundled path runs the same plan.

use std::collections::BTreeSet;

use fin_plugin_api::{Permission, SecretMode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The plan's agent-access question, present only when it is offered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentAccess {
    /// The new version holds `net` or `secrets`: the person may tick "agents may call this
    /// plugin unasked" (`accept.agentsUnasked`).
    pub offered: bool,
    /// The installed version's record: `true` unasked, `false` ask; absent for a first install
    /// or when the installed version held neither permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<bool>,
    /// The update widens what agents could reach unasked, so the record becomes ask unless the
    /// person ticks again. Set whatever `current` is: the record may change before the approval.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset: bool,
}

/// The record of the installed row a plan replaces (`finisherd` passes it for an update, a
/// bundled replacement or rebuild and a refill), and the grants it was given for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentsBase {
    #[serde(default)]
    pub unasked: Option<bool>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
}

/// What agents could reach unasked through `perms`: whether it holds `net` and `secrets`, whether
/// its secrets are `raw`, and every origin and secret name.
struct Reach {
    net: bool,
    secrets: bool,
    /// `secrets` in `raw` mode: the plugin holds the values, not only the broker's use of them.
    raw_secrets: bool,
    origins: BTreeSet<String>,
    names: BTreeSet<String>,
}

fn reach(perms: &[Permission]) -> Reach {
    let mut r = Reach {
        net: false,
        secrets: false,
        raw_secrets: false,
        origins: BTreeSet::new(),
        names: BTreeSet::new(),
    };
    for p in perms {
        match p {
            Permission::Net { origins } => {
                r.net = true;
                r.origins.extend(origins.iter().map(|o| o.0.clone()));
            }
            Permission::Secrets { names, mode } => {
                r.secrets = true;
                r.raw_secrets |= *mode == SecretMode::Raw;
                r.names.extend(names.iter().cloned());
            }
            _ => {}
        }
    }
    r
}

/// Whether `perms` hold `net` or `secrets`, the permissions that can send data out.
pub fn holds_egress(perms: &[Permission]) -> bool {
    let r = reach(perms);
    r.net || r.secrets
}

/// Whether `new` lets agents reach anything unasked that `old` did not. `brokered` → `raw` counts
/// (8J Task 2 review): a raw secret's value is in the plugin, so an agent's call can send it out
/// where a brokered one could only be used; `Permission::widens` counts it the same way.
pub fn widens(old: &[Permission], new: &[Permission]) -> bool {
    let (o, n) = (reach(old), reach(new));
    (n.net && !o.net)
        || (n.secrets && !o.secrets)
        || (n.raw_secrets && !o.raw_secrets)
        || !n.origins.is_subset(&o.origins)
        || !n.names.is_subset(&o.names)
}

/// The plan's `agentAccess` for the new version's `perms` against `base`.
pub fn agent_access(perms: &[Permission], base: Option<&AgentsBase>) -> Option<AgentAccess> {
    if !holds_egress(perms) {
        return None;
    }
    let current = base.and_then(|b| b.unasked);
    let reset = base.is_some_and(|b| widens(&b.permissions, perms));
    Some(AgentAccess {
        offered: true,
        current,
        reset,
    })
}
