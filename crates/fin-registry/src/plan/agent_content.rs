//! What a package's roles, saved prompts and skills let an agent do, and what an update changes
//! in them (8J Task 14; plugins-first-class §3.2: "a pack role's `tools.allow`, `models`,
//! `budget` and `spawn` are printed with the plan"). The plan lists each definition with the
//! fields a person decides on, says whether a role declares the critic (the declaration, never
//! the name), and, for an update or a downgrade, carries a text diff of every agent-facing file
//! against the installed version's. The whole of it is part of the plan's digest.

use std::path::Path;

use fin_plugin_api::definitions::{
    PromptBudget, RoleBudget, RoleModels, RoleSpawn, SessionMode, parse_role, parse_saved_prompt,
    parse_skill,
};
use fin_plugin_api::validate::MAX_AGENT_CONTENT_BYTES;
use fin_plugin_api::{MANIFEST_FILE, Manifest, PackageFiles};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::DirFiles;
use super::textdiff::file_diff;

/// The plan's `agentContent`: present when the package contributes a role, saved prompt or
/// skill, or an update takes agent-facing files away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentContent {
    pub roles: Vec<PlanRole>,
    pub prompts: Vec<PlanPrompt>,
    pub skills: Vec<PlanSkill>,
    /// An update's or downgrade's unified text diff of every agent-facing file that changed
    /// (roles, saved prompts and skills, added and removed ones too); absent on a first
    /// install and when none changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    /// The diff is more than [`MAX_DIFF_BYTES`], so `diff` is a summary of the changed files and
    /// their sizes instead of their text. The update needs a person's approval all the same.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub diff_too_large: bool,
    /// With `diff_too_large`: the true size of the full text diff, which `diff` (a summary) is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_bytes: Option<u64>,
    /// Set by `finisherd`, never here: the plan as a caller who is not a person present is shown
    /// it, with `diff` left out and its size said (fc §6.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_withheld: Option<DiffWithheld>,
}

/// Why and how much of a plan's diff a caller was not shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiffWithheld {
    pub reason: DiffWithheldReason,
    /// The size of the withheld diff.
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DiffWithheldReason {
    /// No person is present for the call (an agent, an MCP client, a call outside the chain).
    NotPresent,
}

/// The most bytes of text diff a plan carries (the plan is kept on disk, sent over RPC and
/// hashed): a bigger one is replaced by [`too_large`]'s summary.
pub const MAX_DIFF_BYTES: usize = 1024 * 1024;

/// A role: what a session of it may do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanRole {
    /// `<plugin id>:<name>`, the id the role has once installed.
    pub id: String,
    pub title: String,
    /// The role declares itself the critic (`critic: true`, 8J Task 5), so what it approves
    /// counts as a review. The declaration, not the name.
    pub critic: bool,
    /// `tools.allow`.
    pub tools: Vec<String>,
    pub models: RoleModels,
    pub budget: RoleBudget,
    /// The roles it may start, absent when it may start none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawn: Option<RoleSpawn>,
    pub mode_ceiling: SessionMode,
}

/// A saved prompt: the role it starts and in which mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanPrompt {
    /// `<plugin id>:<name>`.
    pub id: String,
    /// The role as the prompt names it (a local name or a qualified id).
    pub role: String,
    pub mode: SessionMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<PromptBudget>,
}

/// A skill (a `fin guide` topic an agent can read).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanSkill {
    /// `<plugin id>:<slug>`.
    pub id: String,
    pub title: String,
}

/// The installed version whose agent-facing files the diff is taken against: its package folder.
pub(super) struct Installed<'a> {
    pub root: &'a Path,
    pub version: &'a str,
}

fn text(files: &dyn PackageFiles, path: &str) -> Option<String> {
    let bytes = files.read(path)?;
    let cut = &bytes[..bytes.len().min(MAX_AGENT_CONTENT_BYTES)];
    Some(String::from_utf8_lossy(cut).into_owned())
}

/// The package paths of one kind in the installed manifest, read leniently: an older manifest
/// is still compared by what it listed.
fn old_paths(manifest: &Value, key: &str) -> Vec<String> {
    manifest["contributes"][key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str().map(str::to_owned))
        .collect()
}

/// The plan's `agentContent` for `m`, whose package files are `files` (already validated), and,
/// for an update or a downgrade, the diff against `installed`.
pub(super) fn build(
    m: &Manifest,
    files: &dyn PackageFiles,
    installed: Option<Installed<'_>>,
) -> Option<AgentContent> {
    let c = &m.contributes;
    let (roles, prompts, skills) = (
        c.roles.as_deref().unwrap_or_default(),
        c.prompts.as_deref().unwrap_or_default(),
        c.skills.as_deref().unwrap_or_default(),
    );
    let id = |name: &str| format!("{}:{name}", m.id);
    let mut out = AgentContent {
        roles: Vec::new(),
        prompts: Vec::new(),
        skills: Vec::new(),
        diff: None,
        diff_too_large: false,
        diff_bytes: None,
        diff_withheld: None,
    };
    for p in roles {
        let Some(d) = text(files, p).and_then(|t| parse_role(&t).ok()) else {
            continue;
        };
        let d = d.definition;
        out.roles.push(PlanRole {
            id: id(&d.name),
            title: d.title,
            critic: d.critic == Some(true),
            tools: d.tools.allow,
            models: d.models,
            budget: d.budget,
            spawn: d.spawn,
            mode_ceiling: d.mode_ceiling.into(),
        });
    }
    for p in prompts {
        let Some(d) = text(files, p).and_then(|t| parse_saved_prompt(&t).ok()) else {
            continue;
        };
        let d = d.definition;
        out.prompts.push(PlanPrompt {
            id: id(&d.name),
            role: d.role,
            mode: d.mode.into(),
            budget: d.budget,
        });
    }
    for p in skills {
        let Some(d) = text(files, p).and_then(|t| parse_skill(&t).ok()) else {
            continue;
        };
        let d = d.definition;
        out.skills.push(PlanSkill {
            id: id(&d.slug),
            title: d.title,
        });
    }
    if let Some(old) = installed {
        let (text, total) = diff(m, files, &old, MAX_DIFF_BYTES);
        out.diff = text;
        out.diff_too_large = total.is_some();
        out.diff_bytes = total.map(|n| n as u64);
    }
    let listed = !roles.is_empty() || !prompts.is_empty() || !skills.is_empty();
    (listed || out.diff.is_some()).then_some(out)
}

/// The text diff of every agent-facing file of `new` against `old`'s, in the order roles,
/// prompts, skills (manifest order), then the files only the installed version listed.
fn diff(
    new: &Manifest,
    files: &dyn PackageFiles,
    old: &Installed<'_>,
    max: usize,
) -> (Option<String>, Option<usize>) {
    let manifest = std::fs::read(old.root.join(MANIFEST_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let Some(manifest) = manifest else {
        // Nothing to compare with: every file shows as added, which is the whole of what the
        // person approves (said in the server's log, as `names.rs` does).
        eprintln!(
            "finisherd: plugin plan: {} {}: the installed {}'s manifest cannot be read, so its agent-facing files are shown as added",
            new.id, new.version, old.version
        );
        return diff_paths(files, &DirFiles(old.root), &new_paths(new), &[], max);
    };
    let old_listed: Vec<String> = ["roles", "prompts", "skills"]
        .into_iter()
        .flat_map(|k| old_paths(&manifest, k))
        .collect();
    diff_paths(
        files,
        &DirFiles(old.root),
        &new_paths(new),
        &old_listed,
        max,
    )
}

fn new_paths(m: &Manifest) -> Vec<String> {
    let c = &m.contributes;
    [&c.roles, &c.prompts, &c.skills]
        .into_iter()
        .flat_map(|l| l.iter().flatten().cloned())
        .collect()
}

fn diff_paths(
    new: &dyn PackageFiles,
    old: &dyn PackageFiles,
    new_listed: &[String],
    old_listed: &[String],
    max: usize,
) -> (Option<String>, Option<usize>) {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = String::new();
    // Every changed file with its old and new size, for the summary of a diff that is too big.
    let mut changed: Vec<(&str, Option<usize>, Option<usize>)> = Vec::new();
    let mut total = 0usize;
    for path in new_listed.iter().chain(old_listed) {
        if !seen.insert(path.as_str()) {
            continue;
        }
        let was = old_listed.contains(path).then(|| text(old, path)).flatten();
        let now = new_listed.contains(path).then(|| text(new, path)).flatten();
        let d = file_diff(path, was.as_deref(), now.as_deref());
        if d.is_empty() {
            continue;
        }
        changed.push((
            path,
            was.as_ref().map(String::len),
            now.as_ref().map(String::len),
        ));
        total += d.len();
        // Past the limit nothing more is kept: the summary needs only the sizes.
        if total <= max {
            out.push_str(&d);
        }
    }
    if total > max {
        return (Some(too_large(total, max, &changed)), Some(total));
    }
    ((!out.is_empty()).then_some(out), None)
}

/// What stands for a diff of `total` bytes, more than `max`: the changed files and their sizes.
/// Bounded whatever the diff: at most the manifest's 256 KiB limit of listed paths, one short line
/// each.
fn too_large(total: usize, max: usize, changed: &[(&str, Option<usize>, Option<usize>)]) -> String {
    let size = |n: Option<usize>| n.map_or_else(|| "none".to_string(), |n| format!("{n} bytes"));
    let mut out = format!(
        "The text diff is {total} bytes, more than the {max} a plan carries, so it is not shown. {} agent-facing file(s) changed (installed -> new):\n",
        changed.len()
    );
    for (path, was, now) in changed {
        out.push_str(&format!("{path}: {} -> {}\n", size(*was), size(*now)));
    }
    out
}
