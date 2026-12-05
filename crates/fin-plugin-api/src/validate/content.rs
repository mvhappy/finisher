//! Contributions: a kind this host does not consume is `PLUGIN_CONTRIBUTION_UNSUPPORTED
//! {kind, hostApi, feature}` (8A Decision 4; `feature` its `kind:` id, arch D39); font catalogs and caption styles are checked through the
//! injected [`ContentChecks`]; commands' names, timeouts and argument schemas here (8B
//! Task 2) with their aliases (#550); hooks' handler names, timeouts, duplicates and `hooks:observe` (7F Task 9); format
//! templates' size cap, the injected check and unique names (6E Task 2b); file commands in
//! `file_commands` (plan 8L Task 1); roles, prompts and skills in `agent_content` (8J Task 8).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    ContentChecks, Host, Invalid, MAX_FORMAT_TEMPLATE_BYTES, PackageFiles, ValidateCtx,
};
use crate::contribution::ContributionKind;
use crate::icons::is_host_icon;
use crate::manifest::{
    CommandAliasState, CommandAudience, CommandInput, MAX_COMMAND_ALIASES, Manifest,
    is_command_category,
};
use crate::permission::Permission;
use crate::protocol::{MAX_COMMAND_TIMEOUT_S, MAX_HOOK_TIMEOUT_S};

/// Without a host ([`super::check_manifest`]) only a key no host built from this code knows.
fn unsupported(kind: &str, ctx: Option<&ValidateCtx>) -> Invalid {
    let feature = format!("kind:{kind}");
    match ctx {
        Some(ctx) => Invalid::new(
            "PLUGIN_CONTRIBUTION_UNSUPPORTED",
            format!(
                "host API {} does not consume `{kind}` contributions",
                ctx.host_api
            ),
            json!({ "kind": kind, "hostApi": ctx.host_api.to_string(), "feature": feature }),
        ),
        None => Invalid::new(
            "PLUGIN_CONTRIBUTION_UNSUPPORTED",
            format!("`{kind}` is not a contribution kind"),
            json!({ "kind": kind, "feature": feature }),
        ),
    }
}

/// `[a-z0-9][a-z0-9-]{0,63}`.
fn style_name_ok(s: &str) -> bool {
    crate::content_ref::is_content_name(s)
}

/// Without a host ([`super::check_manifest`]) the checks that read the package's files or use
/// the host's content checks are skipped; the others run for every kind contributed.
pub(super) fn check(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
    let ctx = host.map(|h| h.ctx);
    let eaten = super::eaten(host);
    for key in m.contributes.unsupported() {
        out.push(unsupported(key, ctx));
    }
    for kind in m.contributes.kinds() {
        if !eaten.contains(&kind) {
            out.push(unsupported(kind.key(), ctx));
        }
    }
    if let Some(Host { files, ctx }) = host {
        if eaten.contains(&ContributionKind::FontCatalogs) {
            for (i, c) in m.contributes.font_catalogs.iter().enumerate() {
                let path = format!("/contributes/fontCatalogs/{i}/file");
                content(
                    files,
                    &c.file,
                    &path,
                    "fontCatalog",
                    |b| ctx.content_checks.font_catalog(b),
                    out,
                );
            }
        }
        if eaten.contains(&ContributionKind::CaptionStyles) {
            captions(m, files, ctx.content_checks, out);
        }
    }
    if eaten.contains(&ContributionKind::Commands) {
        commands(m, out);
        if let Some(h) = host {
            super::command_text::check(m, h.files, out);
        }
    }
    if eaten.contains(&ContributionKind::Hooks) {
        hooks(m, out);
    }
    if let Some(h) = host
        && eaten.contains(&ContributionKind::FormatTemplates)
    {
        templates(m, h.files, h.ctx.content_checks, out);
    }
    if eaten.contains(&ContributionKind::FileCommands) {
        super::file_commands::check(m, out);
    }
    if eaten.contains(&ContributionKind::Workflows) {
        super::workflows::check(m, out);
    }
    if let Some(h) = host {
        super::agent_content::check(m, h.files, &eaten, out);
    }
}

/// Each format template file: at most [`MAX_FORMAT_TEMPLATE_BYTES`], through the injected
/// check (the host's `template::parse`), and its own `name` once in the pack (a file listed
/// twice is its name twice). A missing or unsafe file is reported by `files`.
fn templates(
    m: &Manifest,
    files: &dyn PackageFiles,
    checks: &dyn ContentChecks,
    out: &mut Vec<Invalid>,
) {
    let mut names = BTreeSet::new();
    for (i, file) in m.contributes.format_templates.iter().flatten().enumerate() {
        let path = format!("/contributes/formatTemplates/{i}");
        let Some(bytes) = files.read(file) else {
            continue;
        };
        if bytes.len() > MAX_FORMAT_TEMPLATE_BYTES {
            out.push(
                Invalid::manifest(
                    &path,
                    "formatTemplateSize",
                    format!(
                        "{file}: {} bytes; a format template is at most {MAX_FORMAT_TEMPLATE_BYTES}",
                        bytes.len()
                    ),
                )
                .with("file", file.clone())
                .with("bytes", bytes.len())
                .with("max", MAX_FORMAT_TEMPLATE_BYTES),
            );
            continue;
        }
        if let Err(why) = checks.format_template(&bytes) {
            out.push(
                Invalid::manifest(&path, "formatTemplate", format!("{file}: {why}"))
                    .with("file", file.clone()),
            );
            continue;
        }
        let name = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|v| v.get("name")?.as_str().map(str::to_string));
        if let Some(name) = name
            && !names.insert(name.clone())
        {
            out.push(
                Invalid::manifest(
                    &path,
                    "duplicateTemplate",
                    format!("{file}: template {name} is listed twice"),
                )
                .with("file", file.clone())
                .with("name", name),
            );
        }
    }
}

/// `[a-z][a-z0-9-]{0,63}`.
fn handler_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// Each hook: a handler name, a timeout of 1 to 60 s, its `(event, handler)` once, and its
/// event named by `hooks:observe` (a plugin receives only the events it observes).
fn hooks(m: &Manifest, out: &mut Vec<Invalid>) {
    let observed: BTreeSet<&str> = m
        .permissions
        .iter()
        .filter_map(|p| match p {
            Permission::HooksObserve { hooks } => Some(hooks),
            _ => None,
        })
        .flatten()
        .map(String::as_str)
        .collect();
    let mut seen = BTreeSet::new();
    for (i, h) in m.contributes.hooks.iter().flatten().enumerate() {
        let base = format!("/contributes/hooks/{i}");
        let event = h.event.name();
        if !handler_ok(&h.handler) {
            out.push(Invalid::manifest(
                &format!("{base}/handler"),
                "hookHandler",
                format!(
                    "{:?} is not a hook handler name [a-z][a-z0-9-]{{0,63}}",
                    h.handler
                ),
            ));
        }
        if !seen.insert((h.event, h.handler.as_str())) {
            out.push(Invalid::manifest(
                &format!("{base}/handler"),
                "duplicateHook",
                format!("handler {} is listed twice for {event}", h.handler),
            ));
        }
        if let Some(t) = h.timeout_s
            && !(1..=MAX_HOOK_TIMEOUT_S).contains(&t)
        {
            out.push(Invalid::manifest(
                &format!("{base}/timeoutS"),
                "hookTimeout",
                format!("a hook's timeout is 1 to {MAX_HOOK_TIMEOUT_S} s, not {t}"),
            ));
        }
        if !observed.contains(event) {
            out.push(
                Invalid::manifest(
                    &format!("{base}/event"),
                    "hookNotObserved",
                    format!("a {event} hook needs hooks:observe {event}"),
                )
                .with("event", event),
            );
        }
    }
}

/// A plan/validation warning for a `ui`-only command when the manifest exposes no
/// agent-readable data source (fc §5.15, plan 8K Decision 5).
///
/// Known blind spot: manifests do not yet declare command output schemas or link a `ui`-only
/// command to the specific artifact, slot, or agent-readable command exposing the same data.
/// Any unrelated analyzer, `slots` contribution, or agent-callable read command in the same
/// manifest therefore suppresses this warning (see [`ui_only_sole_warnings`]).
#[derive(Debug, Clone, PartialEq)]
pub struct UiOnlySoleWarning {
    /// `uiOnlySole`.
    pub code: &'static str,
    /// `{command}`.
    pub details: Value,
}

/// One `uiOnlySole {command}` warning per `ui`-only command when the manifest exposes no
/// agent-readable data source (fc §5.15, §5.10, plan 8K Decision 5).
///
/// Static manifest limitation: commands do not yet declare output schemas or link to the
/// specific artifact, slot, or agent command that exposes the same data. This heuristic warns
/// only when the manifest declares neither analyzers (artifacts), nor `slots`, nor any
/// agent-callable read command (`writes: false` with `agent` audience); an unrelated analyzer,
/// slot, or read command therefore suppresses the warning until output/source metadata exists.
pub fn ui_only_sole_warnings(m: &Manifest) -> Vec<UiOnlySoleWarning> {
    let has_slots = m.contributes.kinds().contains(&ContributionKind::Slots);
    let has_agent_read_command = m
        .contributes
        .commands
        .iter()
        .any(|c| c.has_audience(CommandAudience::Agent) && !c.writes);
    let exposes_data = !m.contributes.analyzers.is_empty() || has_slots || has_agent_read_command;
    if exposes_data {
        return Vec::new();
    }
    m.contributes
        .commands
        .iter()
        .filter(|c| c.is_ui_only())
        .map(|c| UiOnlySoleWarning {
            code: "uiOnlySole",
            details: json!({ "command": c.name }),
        })
        .collect()
}

/// Each command: a name, a timeout of 1 to 60 s, an argument schema in the subset, placement/audience
/// fields (fc §3.8, §5.15; plan 8K Task 5), and its aliases (#550, [`aliases`]).
fn commands(m: &Manifest, out: &mut Vec<Invalid>) {
    let mut names = BTreeSet::new();
    let has_net = m
        .permissions
        .iter()
        .any(|p| matches!(p, Permission::Net { .. }));
    aliases(m, out);
    for (i, c) in m.contributes.commands.iter().enumerate() {
        let base = format!("/contributes/commands/{i}");
        if !style_name_ok(&c.name) {
            out.push(Invalid::manifest(
                &format!("{base}/name"),
                "commandName",
                format!(
                    "{:?} is not a command name [a-z0-9][a-z0-9-]{{0,63}}",
                    c.name
                ),
            ));
        }
        if !names.insert(c.name.as_str()) {
            out.push(Invalid::manifest(
                &format!("{base}/name"),
                "duplicateCommand",
                format!("command {} is listed twice", c.name),
            ));
        }
        if let Some(t) = c.timeout_s
            && !(1..=MAX_COMMAND_TIMEOUT_S).contains(&t)
        {
            out.push(Invalid::manifest(
                &format!("{base}/timeoutS"),
                "commandTimeout",
                format!("a command's timeout is 1 to {MAX_COMMAND_TIMEOUT_S} s, not {t}"),
            ));
        }
        if let Err(e) = c.args.check() {
            out.push(
                Invalid::manifest(
                    &format!("{base}/args"),
                    "argsSchema",
                    format!(
                        "command {}: arguments schema at {:?}: {}",
                        c.name, e.at, e.message
                    ),
                )
                .with("at", e.at)
                .with("problem", e.problem),
            );
        }
        if let Some(aud) = &c.audience {
            let unique = aud.iter().collect::<BTreeSet<_>>().len() == aud.len();
            if aud.is_empty() || !unique {
                out.push(Invalid::manifest(
                    &format!("{base}/audience"),
                    "commandAudience",
                    "audience lists one or both of agent and ui, each at most once",
                ));
            } else if c.is_ui_only() && (c.writes || has_net) {
                out.push(
                    Invalid::manifest(
                        &format!("{base}/audience"),
                        "uiOnlyCommand",
                        format!(
                            "command {} cannot be ui-only: requires writes: false and no net permission",
                            c.name
                        ),
                    )
                    .with("command", c.name.as_str()),
                );
            }
        }
        if let Some(cat) = &c.category
            && !is_command_category(cat)
        {
            out.push(
                Invalid::manifest(
                    &format!("{base}/category"),
                    "commandCategory",
                    format!("{cat:?} is not a command category in the host's table"),
                )
                .with("category", cat.as_str()),
            );
        }
        if let Some(icon) = &c.icon
            && !is_host_icon(icon)
        {
            out.push(
                Invalid::manifest(
                    &format!("{base}/icon"),
                    "iconUnknown",
                    format!("{icon:?} is not an icon in the host's icon table"),
                )
                .with("icon", icon.as_str()),
            );
        }
        if c.input == Some(CommandInput::Selection) {
            const SELECTION_ARGS: &[&str] = &["item", "range", "timeline"];
            let has_selection_arg = c
                .args
                .as_value()
                .get("properties")
                .and_then(Value::as_object)
                .is_some_and(|props| SELECTION_ARGS.iter().any(|k| props.contains_key(*k)));
            if !has_selection_arg {
                out.push(
                    Invalid::manifest(
                        &format!("{base}/input"),
                        "commandInput",
                        format!(
                            "command {} has input: selection but declares none of item, range or timeline arguments",
                            c.name
                        ),
                    )
                    .with("command", c.name.as_str()),
                );
            }
        }
        super::workflows::check_command_outputs(c, &base, out);
    }
}

/// Each command's aliases (#550): at most [`MAX_COMMAND_ALIASES`] live ones (retired ones do not
/// count, #727: a retired alias stays for ever), each in the command grammar,
/// and every command name and alias owned once in the plugin (`aliasCollision {name, owner}`,
/// `owner` the pointer of the name it collides with: another command's name or alias, or its own
/// name). A duplicate command name is `duplicateCommand`, not this.
fn aliases(m: &Manifest, out: &mut Vec<Invalid>) {
    let mut owners: BTreeMap<&str, String> = BTreeMap::new();
    for (i, c) in m.contributes.commands.iter().enumerate() {
        owners
            .entry(c.name.as_str())
            .or_insert_with(|| format!("/contributes/commands/{i}/name"));
    }
    for (i, c) in m.contributes.commands.iter().enumerate() {
        let base = format!("/contributes/commands/{i}/aliases");
        let live = c
            .aliases
            .iter()
            .filter(|a| a.state == CommandAliasState::Live)
            .count();
        if live > MAX_COMMAND_ALIASES {
            out.push(
                Invalid::manifest(
                    &base,
                    "tooManyAliases",
                    format!(
                        "command {} has {} live aliases; at most {MAX_COMMAND_ALIASES}",
                        c.name, live
                    ),
                )
                .with("count", live)
                .with("max", MAX_COMMAND_ALIASES),
            );
        }
        for (j, a) in c.aliases.iter().enumerate() {
            let path = format!("{base}/{j}/name");
            if !style_name_ok(&a.name) {
                out.push(Invalid::manifest(
                    &path,
                    "commandName",
                    format!(
                        "{:?} is not a command name [a-z0-9][a-z0-9-]{{0,63}}",
                        a.name
                    ),
                ));
                continue;
            }
            match owners.get(a.name.as_str()) {
                Some(owner) => out.push(
                    Invalid::manifest(
                        &path,
                        "aliasCollision",
                        format!(
                            "alias {} of command {} is already a name at {owner}",
                            a.name, c.name
                        ),
                    )
                    .with("name", a.name.clone())
                    .with("owner", owner.clone()),
                ),
                None => {
                    owners.insert(a.name.as_str(), path);
                }
            }
        }
    }
}

fn captions(
    m: &Manifest,
    files: &dyn PackageFiles,
    checks: &dyn ContentChecks,
    out: &mut Vec<Invalid>,
) {
    let mut names = BTreeSet::new();
    for (i, s) in m.contributes.caption_styles.iter().enumerate() {
        let base = format!("/contributes/captionStyles/{i}");
        if !style_name_ok(&s.name) {
            out.push(Invalid::manifest(
                &format!("{base}/name"),
                "styleName",
                format!("{:?} is not a style name [a-z0-9][a-z0-9-]{{0,63}}", s.name),
            ));
        }
        if !names.insert(s.name.as_str()) {
            out.push(Invalid::manifest(
                &format!("{base}/name"),
                "duplicateStyle",
                format!("style {} is listed twice", s.name),
            ));
        }
        content(
            files,
            &s.file,
            &format!("{base}/file"),
            "captionStyle",
            |b| checks.caption_style(b),
            out,
        );
    }
}

/// Runs `check` on the file's bytes; a missing file is reported by `files`.
fn content(
    files: &dyn PackageFiles,
    file: &str,
    path: &str,
    reason: &str,
    check: impl Fn(&[u8]) -> Result<(), String>,
    out: &mut Vec<Invalid>,
) {
    let Some(bytes) = files.read(file) else {
        return;
    };
    if let Err(why) = check(&bytes) {
        out.push(
            Invalid::manifest(path, reason, format!("{file}: {why}"))
                .with("file", file.to_string()),
        );
    }
}
