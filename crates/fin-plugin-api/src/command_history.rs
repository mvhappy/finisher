//! A plugin's command names across its versions (#727, the owner's decisions (a) and (b) on
//! #550): the one comparison behind the registry's publish gate (against every published
//! version) and the install plan's host check (against the host's record of names).
//!
//! - **Name sets** ([`NameSet`]): a command's name and aliases across versions form one set.
//!   A version may not offer a spelling of one set for a command of another, nor split a set
//!   between two commands, nor join two sets in one command ([`repointed`],
//!   `PLUGIN_COMMAND_REPOINTED`): sets never merge, so a remembered allow of an old name never
//!   lifts another command.
//! - **The window** ([`window`], `PLUGIN_COMMAND_RENAMED`): against the version before it, a
//!   spelling of a command that lives on is never dropped (a rename keeps the old name as an
//!   alias; a retired alias stays for ever), a running spelling (a name or a live alias) turns
//!   `retired` only in a higher major version (in 0.x a higher minor, [`may_retire`]), and a
//!   retired one is never revived. A command removed with all its names is a removal, not a
//!   rename, except where a new command appears in the same version (`noAlias`: the publish
//!   gate, which sees every version, reads that as a rename without an alias).
//! - **Removals** (#747, the publish gate only, [`Gate`]): a removal stops running names, so it
//!   is held to the retire window too (`removedEarly` in a lower version step). The publisher may
//!   declare the commands a version removes (`fin-plugin registry publish --removes <name>`):
//!   a declared removal is not read as a rename (no `noAlias`), but it is allowed only where a
//!   retire is, and a declared name that did not disappear is refused (`notRemoved`). The host
//!   plan's check takes no gate: what a registry already published is never refused for this.
//!
//! No I/O: callers bring the versions or the record.

use std::collections::{BTreeMap, BTreeSet};

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::manifest::{CommandAliasState, CommandContribution, FileCommandContribution};

/// The spellings that name one command across versions, never merged with another set.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NameSet {
    /// The command's name when a version last named it (what refusals call it).
    pub command: String,
    /// Every spelling, bare (`tidy`), sorted.
    pub spellings: BTreeSet<String>,
}

fn spellings(c: &CommandContribution) -> impl Iterator<Item = &str> {
    std::iter::once(c.name.as_str()).chain(c.aliases.iter().map(|a| a.name.as_str()))
}

/// The sets of `versions`' commands, oldest version first: a command's spellings join the sets
/// they touch (a merge an earlier, ungated version made is history too), its name the set's
/// `command`.
pub fn sets_of<'a>(versions: impl IntoIterator<Item = &'a [CommandContribution]>) -> Vec<NameSet> {
    let mut sets: Vec<NameSet> = Vec::new();
    for commands in versions {
        for c in commands {
            let mut joined = NameSet {
                command: c.name.clone(),
                spellings: spellings(c).map(String::from).collect(),
            };
            sets.retain(|s| {
                let touches = !s.spellings.is_disjoint(&joined.spellings);
                if touches {
                    joined.spellings.extend(s.spellings.iter().cloned());
                }
                !touches
            });
            sets.push(joined);
        }
    }
    sets
}

/// A spelling offered for a command whose set is another's (`PLUGIN_COMMAND_REPOINTED`'s `names`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repointed {
    /// The spelling.
    pub name: String,
    /// The command this version offers it for.
    pub command: String,
    /// The command its set names.
    pub was: String,
}

/// Each spelling of `next` that is in another command's set: one of a second set a command
/// touches (the set of its own name, else of its first recorded spelling, is its own), or of a
/// set another command of `next` holds (the command named as the set's `command` holds it,
/// else the first one in manifest order). Empty when no set is merged or split.
pub fn repointed(sets: &[NameSet], next: &[CommandContribution]) -> Vec<Repointed> {
    let set_of = |n: &str| sets.iter().position(|s| s.spellings.contains(n));
    let own: Vec<Option<usize>> = next
        .iter()
        .map(|c| set_of(&c.name).or_else(|| spellings(c).find_map(set_of)))
        .collect();
    let mut holder: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, s) in own.iter().enumerate() {
        let Some(s) = *s else { continue };
        let named = next[i].name == sets[s].command;
        holder
            .entry(s)
            .and_modify(|h| {
                if named && next[*h].name != sets[s].command {
                    *h = i;
                }
            })
            .or_insert(i);
    }
    let mut out = Vec::new();
    for (i, c) in next.iter().enumerate() {
        for n in spellings(c) {
            let Some(s) = set_of(n) else { continue };
            if Some(s) != own[i] || holder.get(&s) != Some(&i) {
                out.push(Repointed {
                    name: n.into(),
                    command: c.name.clone(),
                    was: sets[s].command.clone(),
                });
            }
        }
    }
    out
}

/// Whether a version `next` may retire a spelling `prev` ran: a higher major, in 0.x a higher
/// minor (owner decision (a) on #550).
pub fn may_retire(prev: &Version, next: &Version) -> bool {
    if prev.major == 0 {
        next.major > 0 || next.minor > prev.minor
    } else {
        next.major > prev.major
    }
}

/// One set of the version before: what it ran (its name and live aliases) and what it listed
/// as retired.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrevSet {
    pub command: String,
    pub running: BTreeSet<String>,
    pub retired: BTreeSet<String>,
}

/// A manifest's commands as [`PrevSet`]s.
pub fn prev_sets(commands: &[CommandContribution]) -> Vec<PrevSet> {
    commands
        .iter()
        .map(|c| PrevSet {
            command: c.name.clone(),
            running: spellings(c)
                .filter(|n| {
                    *n == c.name
                        || c.aliases
                            .iter()
                            .any(|a| a.name == *n && a.state == CommandAliasState::Live)
                })
                .map(String::from)
                .collect(),
            retired: c
                .aliases
                .iter()
                .filter(|a| a.state == CommandAliasState::Retired)
                .map(|a| a.name.clone())
                .collect(),
        })
        .collect()
}

/// Why a version's names break the window (`PLUGIN_COMMAND_RENAMED`'s `changes[].reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeReason {
    /// A spelling of a command that lives on is gone (a rename without an alias, a deleted alias).
    Dropped,
    /// A running spelling turned `retired` without a higher major (0.x: minor) version.
    RetiredEarly,
    /// A retired spelling runs again.
    Revived,
    /// A command went with all its names while a new one came: a rename without an alias.
    NoAlias,
    /// A command went with all its names without a higher major (0.x: minor) version (#747).
    RemovedEarly,
    /// A command declared removed (`--removes`) is still there, or the version before lacks it.
    NotRemoved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NameChange {
    pub reason: ChangeReason,
    /// The spelling (for `noAlias` and `removedEarly`, the removed command's name; for
    /// `notRemoved`, the declared name).
    pub name: String,
    /// The command of this version that names it (for `noAlias`, the new command; for
    /// `removedEarly`, the removed one; for `notRemoved`, the one still naming it, else the
    /// declared name).
    pub command: String,
}

/// What the publish gate adds to the window: every earlier version's sets (for `noAlias`) and
/// the commands the publisher declared this version removes (#747). Without it (the host's
/// plan, a backport's check of the version after it) removals are not held at all.
#[derive(Debug, Clone, Copy)]
pub struct Gate<'a> {
    pub history: &'a [NameSet],
    pub removes: &'a BTreeSet<String>,
}

/// The window's changes of `next` (version `next_v`) against the version before it (`prev`,
/// version `prev_v`), in `prev`'s order. With a [`Gate`] (the publish gate), a set of `prev`
/// that is gone, unless declared removed, is `noAlias` against each command none of whose
/// spellings any earlier version had; gone without [`may_retire`], declared or not, it is
/// `removedEarly`; a declared name no gone set has is `notRemoved`.
pub fn window(
    prev_v: &Version,
    prev: &[PrevSet],
    next_v: &Version,
    next: &[CommandContribution],
    gate: Option<Gate<'_>>,
) -> Vec<NameChange> {
    let mut state: BTreeMap<&str, (&str, Option<CommandAliasState>)> = BTreeMap::new();
    for c in next {
        state.insert(&c.name, (&c.name, None));
        for a in &c.aliases {
            state.insert(&a.name, (&c.name, Some(a.state)));
        }
    }
    let change = |reason, name: &str, command: &str| NameChange {
        reason,
        name: name.into(),
        command: command.into(),
    };
    let mut out = Vec::new();
    let mut gone = Vec::new();
    for p in prev {
        let all = p.running.iter().chain(&p.retired);
        let Some(holder) = all.clone().find_map(|n| state.get(n.as_str()).map(|s| s.0)) else {
            gone.push(p);
            continue;
        };
        for n in all {
            match state.get(n.as_str()) {
                None => out.push(change(ChangeReason::Dropped, n, holder)),
                Some((c, Some(CommandAliasState::Retired)))
                    if p.running.contains(n) && !may_retire(prev_v, next_v) =>
                {
                    out.push(change(ChangeReason::RetiredEarly, n, c))
                }
                Some((c, s)) if p.retired.contains(n) && *s != Some(CommandAliasState::Retired) => {
                    out.push(change(ChangeReason::Revived, n, c))
                }
                Some(_) => {}
            }
        }
    }
    if let Some(g) = gate {
        let new: Vec<&str> = next
            .iter()
            .filter(|c| spellings(c).all(|n| !g.history.iter().any(|s| s.spellings.contains(n))))
            .map(|c| c.name.as_str())
            .collect();
        let retire = may_retire(prev_v, next_v);
        for p in &gone {
            if !g.removes.contains(&p.command) {
                for c in &new {
                    out.push(change(ChangeReason::NoAlias, &p.command, c));
                }
            }
            if !retire {
                out.push(change(ChangeReason::RemovedEarly, &p.command, &p.command));
            }
        }
        for r in g.removes {
            if !gone.iter().any(|p| p.command == *r) {
                let holder = state.get(r.as_str()).map_or(r.as_str(), |s| s.0);
                out.push(change(ChangeReason::NotRemoved, r, holder));
            }
        }
    }
    out
}

/// Each spelling of `next` that runs (a name or a live alias) though one of `earlier` (any
/// earlier versions, the publish gate's full history) listed it as retired: "never revived"
/// across versions, not only against the version before (`revived`, the command naming it).
pub fn revived_since<'a>(
    earlier: impl IntoIterator<Item = &'a [CommandContribution]>,
    next: &[CommandContribution],
) -> Vec<NameChange> {
    let retired: std::collections::BTreeSet<&str> = earlier
        .into_iter()
        .flat_map(|cs| cs.iter().flat_map(|c| c.aliases.iter()))
        .filter(|a| a.state == CommandAliasState::Retired)
        .map(|a| a.name.as_str())
        .collect();
    next.iter()
        .flat_map(|c| {
            prev_sets(std::slice::from_ref(c))
                .into_iter()
                .flat_map(|p| p.running)
                .filter(|n| retired.contains(n.as_str()))
                .map(|n| NameChange {
                    reason: ChangeReason::Revived,
                    name: n,
                    command: c.name.clone(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The version and commands of a manifest's bytes, read leniently (only those two fields: an
/// earlier version was validated by the host or registry that took it), when they parse. A file
/// command (8L Decision 1) shares the namespace of the commands, so it is one of them here: its
/// name joins the history, without aliases.
pub fn commands_of_manifest(bytes: &[u8]) -> Option<(Version, Vec<CommandContribution>)> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let version = Version::parse(v.get("version")?.as_str()?).ok()?;
    let mut commands: Vec<CommandContribution> = match v.pointer("/contributes/commands") {
        None => Vec::new(),
        Some(c) => serde_json::from_value(c.clone()).ok()?,
    };
    if let Some(files) = v.pointer("/contributes/fileCommands") {
        let files: Vec<FileCommandContribution> = serde_json::from_value(files.clone()).ok()?;
        commands.extend(files.into_iter().map(|f| CommandContribution {
            name: f.name,
            title: f.title,
            args: f.args,
            writes: false,
            timeout_s: None,
            aliases: Vec::new(),
            audience: None,
            category: None,
            icon: None,
            input: None,
            outputs: None,
        }));
    }
    Some((version, commands))
}

/// A refusal of either rule, as both the publish gate and the plan say it.
#[derive(Debug, Clone, PartialEq)]
pub struct NameRefusal {
    pub code: &'static str,
    pub message: String,
    pub details: Value,
    pub fix: &'static str,
}

/// `PLUGIN_COMMAND_REPOINTED {id, version, names: [{name, command, was}]}`.
pub fn repointed_refusal(id: &str, version: &str, names: &[Repointed]) -> NameRefusal {
    let first = &names[0];
    NameRefusal {
        code: "PLUGIN_COMMAND_REPOINTED",
        message: format!(
            "{id} {version} offers {} for {}, but it names {}: a command's names never move to another command",
            first.name, first.command, first.was
        ),
        details: json!({ "id": id, "version": version, "names": names }),
        fix: "give the new command a name no version of the plugin has used",
    }
}

/// `PLUGIN_COMMAND_RENAMED {id, version, from, changes: [{reason, name, command}]}`.
pub fn renamed_refusal(id: &str, version: &str, from: &str, changes: &[NameChange]) -> NameRefusal {
    let first = &changes[0];
    let (name, command) = (&first.name, &first.command);
    let what = match first.reason {
        ChangeReason::Dropped => format!("drops {name} (of {command})"),
        ChangeReason::RetiredEarly => {
            format!("retires {name} (of {command}) before a higher major version")
        }
        ChangeReason::Revived => format!("revives the retired {name} (of {command})"),
        ChangeReason::NoAlias => format!("renames {name} to {command} without an alias"),
        ChangeReason::RemovedEarly => format!("removes {name} before a higher major version"),
        ChangeReason::NotRemoved => format!("declares {name} removed, but it is not"),
    };
    NameRefusal {
        code: "PLUGIN_COMMAND_RENAMED",
        message: format!("{id} {version} {what} against {from}"),
        details: json!({ "id": id, "version": version, "from": from, "changes": changes }),
        fix: match first.reason {
            ChangeReason::NoAlias => {
                "keep the earlier name as an alias of the command that replaces it, or declare the removal (`--removes <name>`) in a higher major version (0.x: minor)"
            }
            ChangeReason::RemovedEarly => {
                "keep the command until a higher major version (0.x: minor), then declare its removal (`--removes <name>`)"
            }
            // A full spelling (`plugin:@acme/tool/tidy`) is never a command's name here.
            ChangeReason::NotRemoved if first.name.contains('/') || first.name.contains(':') => {
                "pass --removes the bare command name (`tidy`, not `plugin:@acme/tool/tidy`), declaring exactly the commands of the version before that this version removes"
            }
            ChangeReason::NotRemoved => {
                "declare exactly the commands of the version before that this version removes"
            }
            _ => {
                "keep every earlier name as an alias (live until a higher major version, then retired, never removed)"
            }
        },
    }
}
