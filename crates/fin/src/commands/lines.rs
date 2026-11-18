//! One parser for `batch` and `apply` lines (plan 7G Decision 3): a line `{cmd, args}` becomes
//! the command's argv and is parsed by **the same clap definition** as the command line, so a
//! line and a shell call cannot mean different things.
//!
//! The argv layout comes from clap, not from the JSON Schema (schemars knows no positional
//! order or flag spelling): the command's own arguments, positionals in index order, each
//! joined to its serde property name (the name in `fin schema <cmd>`) through its clap id or
//! long flag. Values: a string or number is one argument; for a switch `true` is the bare flag
//! and `false` leaves it out; an array repeats the flag (or gives a multi-value argument all
//! its values); an object only for an argument that takes JSON (serialised). Options go as
//! `--flag=value` and positionals after `--`, so no value is ever read as a flag. An omitted
//! key (or `null`) is left to clap's default.

// `fin batch` reads its lines through here from Task 3 on, `fin apply` from Task 4.
#![cfg_attr(not(test), allow(dead_code))]

use std::cell::RefCell;
use std::path::Path;

use clap::{Arg, ArgAction, Command, CommandFactory, FromArgMatches};
use fin_core::CoreError;
use serde_json::{Map, Value, json};

use super::Write;
use super::builder::with_detail;
use crate::output::{internal, usage};
use crate::registry;

/// The outer call's flags (`--project`, `--branch`, `--idem-key`, `--dry-run`, `--timeline`):
/// refused inside a line, unless the command has an argument of that name itself.
pub const GLOBAL_KEYS: &[&str] = &["project", "branch", "idemKey", "dryRun", "timeline"];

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

fn field_error(line: usize, field: &str, message: String, extra: Value, cmd: &str) -> CoreError {
    let mut details = json!({ "line": line, "field": field });
    if let (Some(d), Some(x)) = (details.as_object_mut(), extra.as_object()) {
        d.extend(x.clone());
    }
    usage(
        format!("line {line}: {message}"),
        details,
        format!("see `fin schema {cmd}`"),
    )
}

/// Whether an argument takes a JSON document (`--expect <json>`).
fn takes_json(a: &Arg) -> bool {
    a.get_value_names()
        .is_some_and(|names| names.iter().any(|n| n.as_str() == "json"))
}

/// Whether an argument takes several values: a repeated flag or a multi-value argument.
fn takes_many(a: &Arg) -> bool {
    matches!(a.get_action(), ArgAction::Append)
        || a.get_num_args().is_some_and(|n| n.max_values() > 1)
}

/// The words of one value-taking argument's JSON value (`field` names it in errors).
pub(super) fn values(
    a: &Arg,
    field: &str,
    v: &Value,
    line: usize,
) -> Result<Vec<String>, CoreError> {
    let structured = || {
        field_error(
            line,
            field,
            format!("{field} takes text, a number or a boolean, not an object or array"),
            json!({ "reason": "structured" }),
            "<cmd>",
        )
    };
    let scalar = |v: &Value| match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        _ => Err(structured()),
    };
    match v {
        _ if takes_json(a) && (v.is_object() || v.is_array()) => Ok(vec![v.to_string()]),
        Value::Array(items) if takes_many(a) => items.iter().map(scalar).collect(),
        Value::Array(_) => Err(field_error(
            line,
            field,
            format!("{field} takes one value, not an array"),
            json!({ "reason": "oneValue" }),
            "<cmd>",
        )),
        v => Ok(vec![scalar(v)?]),
    }
}

/// The command line words of line `line`'s `{cmd, args}`, `cli` from [`command_line`].
pub fn argv(
    cli: &Command,
    cmd: &str,
    args: &Map<String, Value>,
    line: usize,
) -> Result<Vec<String>, CoreError> {
    let leaf = leaf(cli, cmd).ok_or_else(|| internal("no clap command", json!({ "cmd": cmd })))?;
    let props = properties(cmd);
    let fix_cmd = |e: CoreError| CoreError {
        fix: Some(format!("see `fin schema {cmd}`")),
        ..e
    };
    let mut words: Vec<String> = std::iter::once("fin".to_string())
        .chain(cmd.split('.').map(str::to_string))
        .collect();
    let mut positional: Vec<(&Arg, Vec<String>)> = Vec::new();
    for (key, value) in args {
        let Some(arg) = own_args(leaf).find(|a| serde_name(a, &props).as_deref() == Some(key))
        else {
            if GLOBAL_KEYS.contains(&key.as_str()) {
                return Err(usage(
                    format!("line {line}: {key} is a flag of the whole call, not of one line"),
                    json!({ "line": line, "cmd": cmd, "field": key, "reason": "globalFlag" }),
                    "give it once on the command line, e.g. fin batch --dry-run < lines.jsonl",
                ));
            }
            return Err(fix_cmd(field_error(
                line,
                key,
                format!("{cmd} has no argument {key:?}"),
                json!({ "cmd": cmd, "allowed": props }),
                cmd,
            )));
        };
        if value.is_null() {
            continue;
        }
        if arg.is_positional() {
            positional.push((arg, values(arg, key, value, line).map_err(fix_cmd)?));
            continue;
        }
        let long = arg.get_long().unwrap_or(arg.get_id().as_str());
        if !arg.get_action().takes_values() {
            match value {
                Value::Bool(true) => words.push(format!("--{long}")),
                Value::Bool(false) => {}
                _ => {
                    return Err(fix_cmd(field_error(
                        line,
                        key,
                        format!("{key} is a switch: true or false"),
                        json!({ "cmd": cmd, "reason": "boolean" }),
                        cmd,
                    )));
                }
            }
            continue;
        }
        let vals = values(arg, key, value, line).map_err(fix_cmd)?;
        if arg.get_num_args().is_some_and(|n| n.max_values() > 1) {
            // One occurrence with all its values (`--between a b`).
            words.push(format!("--{long}"));
            words.extend(vals);
        } else {
            words.extend(vals.into_iter().map(|v| format!("--{long}={v}")));
        }
    }
    // Positionals in clap's index order; one left out before a given one would shift it.
    let mut tail = Vec::new();
    let mut missing: Option<String> = None;
    for p in leaf.get_positionals() {
        match positional
            .iter()
            .position(|(a, _)| a.get_id() == p.get_id())
        {
            Some(i) => {
                if let Some(m) = &missing {
                    return Err(fix_cmd(field_error(
                        line,
                        m,
                        format!("{cmd} needs {m} before the arguments after it"),
                        json!({ "cmd": cmd, "reason": "missing" }),
                        cmd,
                    )));
                }
                tail.append(&mut positional.swap_remove(i).1);
            }
            None => {
                let name = serde_name(p, &props).unwrap_or_else(|| p.get_id().to_string());
                missing.get_or_insert(name);
            }
        }
    }
    if !tail.is_empty() {
        words.push("--".to_string());
        words.extend(tail);
    }
    Ok(words)
}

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

/// Line `line`'s write: its `{cmd, args}` parsed as `fin <cmd words> <argv>` would be, with
/// an agent session's file arguments confined to `project` as on the command line (14c).
pub fn parse(
    line: usize,
    cmd: &str,
    args: &Value,
    project: Option<&Path>,
) -> Result<Write, CoreError> {
    let Some(entry) = registry::find(cmd) else {
        return Err(usage(
            format!("line {line}: no command {cmd:?}"),
            json!({ "line": line, "cmd": cmd, "alternatives": composable() }),
            "name a command of `fin schema batch`, e.g. clip.insert",
        ));
    };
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
    // Never set: no global is ever written (`--timeline` is left out: `timeline remove <tl>`'s
    // own argument shares its clap id, so clap fills both).
    let g = &cli.globals;
    if g.project.is_some() || g.idem_key.is_some() || g.dry_run || g.branch.is_some() {
        return Err(internal(
            "a line set a global flag",
            json!({ "line": line, "cmd": cmd }),
        ));
    }
    match cli.command.map(Write::from_cmd) {
        Some(Ok(step)) => Ok(step),
        _ => Err(not_composable(line, cmd)),
    }
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
