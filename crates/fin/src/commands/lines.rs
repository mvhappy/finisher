//! One parser for `batch` and `apply` lines (plan 7G Decision 3): a line `{cmd, args}` becomes
//! the command's argv and is parsed by **the same clap definition** as the command line, so a
//! line and a shell call cannot mean different things.
//!
//! The argv layout comes from clap, not from the JSON Schema (schemars knows no positional
//! order or flag spelling): the command's own arguments, positionals in index order, each
//! joined to its serde property name (the name in `fin schema <cmd>`) through its clap id or
//! long flag. Values: a string or number is one argument; for a switch `true` is the bare flag
//! and `false` leaves it out; an array repeats the flag (or gives a multi-value argument all
//! its values, as many as it takes); an object only for an argument that takes JSON
//! (serialised). Options go as `--flag=value` and positionals after `--`; the one form that
//! writes values as separate words (a flag taking several, `--between a b`) refuses a value
//! with a leading `-` unless the argument takes such values, so no value is ever read as a
//! flag. An omitted key (or `null`) is left to clap's default. `timeline` selects the line's
//! timeline, as `fin --timeline <tl> <cmd>` does.

use std::cell::RefCell;
use std::path::Path;

use clap::{Arg, Command, CommandFactory, FromArgMatches};
use fin_core::CoreError;
use serde_json::{Value, json};

use super::Write;
use super::builder::with_detail;
use crate::output::{internal, usage};
use crate::registry;
use crate::registry_alias::{self, Resolved};

/// The outer call's flags (`--project`, `--branch`, `--idem-key`, `--dry-run`, `--seen-rev`):
/// they belong to the whole transaction, so a line refuses them.
pub const GLOBAL_KEYS: &[&str] = &["project", "branch", "idemKey", "dryRun", "seenRev"];

/// The one global a line may give: the timeline it acts on (unless the command has its own
/// argument of that name, `timeline remove <tl>`).
const TIMELINE: &str = "timeline";

thread_local! {
    /// The command line, built once per thread (lines are parsed one after another).
    static CLI: RefCell<Command> = RefCell::new(command_line());
}

/// `fin`'s clap command, configured as `main` parses with, and built (globals propagated).
pub fn command_line() -> Command {
    let mut cli = crate::configure(crate::Cli::command());
    cli.build();
    cli
}

/// The clap command of a registry name (`caption.set-text` → `caption` › `set-text`).
pub(super) fn leaf<'c>(cli: &'c Command, name: &str) -> Option<&'c Command> {
    name.split('.')
        .try_fold(cli, |c, word| c.find_subcommand(word))
}

/// The serde property names of a command's input (its registry schema).
pub(super) fn properties(name: &str) -> Vec<String> {
    let schema = registry::find(name)
        .map(|c| (c.schema)())
        .unwrap_or(Value::Null);
    schema["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

/// A command's own arguments: not the outer call's global flags.
pub(super) fn own_args(cmd: &Command) -> impl Iterator<Item = &Arg> {
    cmd.get_arguments().filter(|a| !a.is_global_set())
}

/// `snake_case` or `kebab-case` → `camelCase`.
fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        match c {
            '_' | '-' => up = true,
            c if up => {
                out.extend(c.to_uppercase());
                up = false;
            }
            c => out.push(c),
        }
    }
    out
}

/// The serde property of a clap argument: the one of `props` its id (the Rust field name) or
/// long flag spells, as is or camel-cased (serde's `rename_all`, or a `rename` to the flag).
pub(super) fn serde_name(a: &Arg, props: &[String]) -> Option<String> {
    let id = a.get_id().as_str();
    let mut spellings = vec![id.to_string(), camel(id)];
    if let Some(long) = a.get_long() {
        spellings.extend([long.to_string(), camel(long)]);
    }
    let found: Vec<&String> = props.iter().filter(|p| spellings.contains(p)).collect();
    match found.as_slice() {
        [one] => Some((*one).clone()),
        _ => None,
    }
}

#[path = "lines_argv.rs"]
mod layout;
pub use layout::argv;
#[cfg(test)]
pub(super) use layout::values;

/// The composable commands, for an error's `alternatives`.
fn composable() -> Vec<&'static str> {
    registry::commands()
        .filter(|c| c.composable)
        .map(|c| c.name)
        .collect()
}

fn not_composable(line: usize, cmd: &str) -> CoreError {
    usage(
        format!("line {line}: {cmd} cannot be a line: it does not plan into one transaction"),
        json!({ "line": line, "cmd": cmd, "reason": "notComposable", "alternatives": composable() }),
        format!("run fin {} on its own", cmd.replace('.', " ")),
    )
}

/// A parsed line: its write, the timeline it names (`timeline`, as `fin --timeline <tl>`), the
/// current name of its command and, when the line named it by a live alias, the notice (D54).
#[derive(Debug, Clone)]
pub struct Line {
    pub step: Write,
    pub timeline: Option<String>,
    pub cmd: &'static str,
    pub deprecated: Option<Value>,
}

/// A planned line's result: `{<key>: n, cmd, resolved}`, `cmd` the current name, with the
/// line's `deprecated` notice when it named an alias.
pub fn result(key: &str, n: usize, line: &Line, resolved: Value) -> Value {
    let mut v = json!({ key: n, "cmd": line.cmd, "resolved": resolved });
    if let Some(d) = &line.deprecated {
        v["deprecated"] = d.clone();
    }
    v
}

/// Plans a parsed line into `b` (`n`: its number, for placeholders): with the line's timeline
/// for this step, else the outer call's.
pub fn plan(b: &mut super::Builder<'_>, line: &Line, n: Option<usize>) -> Result<Value, CoreError> {
    let outer = match &line.timeline {
        Some(tl) => b.timeline.replace(tl.clone()),
        None => return super::plan(b, &line.step, n),
    };
    let planned = super::plan(b, &line.step, n);
    b.timeline = outer;
    planned
}

/// Line `line`'s write: its `{cmd, args}` parsed as `fin <cmd words> <argv>` would be, with
/// an agent session's file arguments confined to `project` as on the command line (14c).
pub fn parse(
    line: usize,
    cmd: &str,
    args: &Value,
    project: Option<&Path>,
) -> Result<Line, CoreError> {
    let (entry, deprecated) = match registry_alias::resolve(cmd) {
        Resolved::Current(c) => (c, None),
        Resolved::Alias(c, a) => (c, Some(registry_alias::notice(c, a))),
        Resolved::Retired(c, a) => {
            return Err(with_detail(
                registry_alias::retired(c, a),
                "line",
                json!(line),
            ));
        }
        Resolved::Unknown => {
            return Err(usage(
                format!("line {line}: no command {cmd:?}"),
                json!({ "line": line, "cmd": cmd, "alternatives": composable() }),
                "name a command of `fin schema batch`, e.g. clip.insert",
            ));
        }
    };
    let cmd = entry.name;
    if !entry.composable {
        return Err(not_composable(line, cmd));
    }
    let Some(map) = args.as_object() else {
        return Err(usage(
            format!("line {line}: \"args\" is not an object"),
            json!({ "line": line, "field": "args", "cmd": cmd }),
            format!("see `fin schema {cmd}`"),
        ));
    };
    let at_line = |e: CoreError| with_detail(e, "line", json!(line));
    let cli = CLI
        .with(|cli| -> Result<crate::Cli, CoreError> {
            let mut cli = cli.borrow_mut();
            let words = argv(&cli, cmd, map, line)?;
            let matches = cli
                .try_get_matches_from_mut(&words)
                .map_err(|e| crate::clap_usage(&e))?;
            crate::agent_paths::check_matches(&matches, Some(cmd), project)?;
            crate::Cli::from_arg_matches(&matches).map_err(|e| crate::clap_usage(&e))
        })
        .map_err(at_line)?;
    // Never set: no global but `--timeline` is ever written.
    let g = &cli.globals;
    let seen = cli.seen.seen_rev.is_some();
    if g.project.is_some() || g.idem_key.is_some() || g.dry_run || g.branch.is_some() || seen {
        return Err(internal(
            "a line set a global flag",
            json!({ "line": line, "cmd": cmd }),
        ));
    }
    match cli.command.map(Write::from_cmd) {
        Some(Ok(step)) => Ok(Line {
            step,
            timeline: cli.globals.timeline,
            cmd,
            deprecated,
        }),
        _ => Err(not_composable(line, cmd)),
    }
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
