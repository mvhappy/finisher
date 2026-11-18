//! The argv of a line (plan 7G Decision 3): its `{cmd, args}` laid out as the command's own
//! clap arguments, as [`super`] describes; every refusal is `USAGE {line, cmd, field, reason}`.

use clap::{Arg, ArgAction, Command};
use fin_core::CoreError;
use serde_json::{Map, Value, json};

use super::{GLOBAL_KEYS, TIMELINE, leaf, own_args, properties, serde_name};
use crate::output::internal;

/// `USAGE {line, field, reason}` about one key; [`argv`] adds `cmd` and the fix.
fn refuse(line: usize, field: &str, reason: &str, message: String) -> CoreError {
    CoreError::new("USAGE", format!("line {line}: {message}"))
        .with_details(json!({ "line": line, "field": field, "reason": reason }))
}

/// Whether an argument takes a JSON document (`--expect <json>`).
fn takes_json(a: &Arg) -> bool {
    a.get_value_names()
        .is_some_and(|names| names.iter().any(|n| n.as_str() == "json"))
}

/// How many values one array may give an argument: a multi-value one's `num_args`, else
/// (a repeated flag, one value per occurrence) any number; `None` for a one-value argument.
fn arity(a: &Arg) -> Option<(usize, usize)> {
    match a.get_num_args() {
        Some(r) if r.max_values() > 1 => Some((r.min_values(), r.max_values())),
        _ => matches!(a.get_action(), ArgAction::Append).then_some((0, usize::MAX)),
    }
}

/// The words of one value-taking argument's JSON value (`field` names it in errors).
pub(crate) fn values(
    a: &Arg,
    field: &str,
    v: &Value,
    line: usize,
) -> Result<Vec<String>, CoreError> {
    let scalar = |v: &Value| match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Null => Err(refuse(
            line,
            field,
            "null",
            format!("{field} holds a null: leave it out"),
        )),
        _ => Err(refuse(
            line,
            field,
            "structured",
            format!("{field} takes text, a number or a boolean"),
        )),
    };
    let count = match v {
        Value::Array(items) => items.len(),
        _ => 1,
    };
    match (v, arity(a)) {
        _ if takes_json(a) && (v.is_object() || v.is_array()) => Ok(vec![v.to_string()]),
        (Value::Array(_), None) => Err(refuse(
            line,
            field,
            "oneValue",
            format!("{field} takes one value"),
        )),
        (_, Some((min, max))) if count < min || count > max => {
            let takes = match (min, max) {
                (min, max) if min == max => format!("exactly {min}"),
                (min, usize::MAX) => format!("at least {min}"),
                (min, max) => format!("{min} to {max}"),
            };
            let mut e = refuse(
                line,
                field,
                "arity",
                format!("{field} takes {takes} values, not {count}"),
            );
            e.details["min"] = json!(min);
            e.details["max"] = json!((max != usize::MAX).then_some(max));
            Err(e)
        }
        (Value::Array(items), Some(_)) => items.iter().map(scalar).collect(),
        (v, _) => Ok(vec![scalar(v)?]),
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
    let mut words: Vec<String> = std::iter::once("fin".to_string())
        .chain(cmd.split('.').map(str::to_string))
        .collect();
    layout(leaf, &properties(cmd), args, line, &mut words).map_err(|mut e| {
        e.details["cmd"] = json!(cmd);
        if e.fix.is_none() {
            e.fix = Some(format!("see `fin schema {cmd}`"));
        }
        e
    })?;
    Ok(words)
}

/// Appends the words of `args` for the clap command `leaf` (input properties `props`).
fn layout(
    leaf: &Command,
    props: &[String],
    args: &Map<String, Value>,
    line: usize,
    words: &mut Vec<String>,
) -> Result<(), CoreError> {
    let mut positional: Vec<(&Arg, Vec<String>)> = Vec::new();
    for (key, value) in args {
        let own = own_args(leaf).find(|a| serde_name(a, props).as_deref() == Some(key));
        if own.is_none() && key == TIMELINE {
            // `null` is the key left out, as for every argument.
            if value.is_null() {
                continue;
            }
            let tl = value
                .as_str()
                .ok_or_else(|| refuse(line, key, "text", "timeline is a timeline id".into()))?;
            words.push(format!("--{TIMELINE}={tl}"));
            continue;
        }
        let Some(arg) = own else {
            if GLOBAL_KEYS.contains(&key.as_str()) {
                let e = refuse(
                    line,
                    key,
                    "globalFlag",
                    format!("{key} is a flag of the whole call, not of one line"),
                );
                return Err(e.with_fix(
                    "give it once on the command line, e.g. fin batch --dry-run < lines.jsonl",
                ));
            }
            let mut e = refuse(line, key, "unknown", format!("no argument {key:?}"));
            e.details["allowed"] = json!(props);
            return Err(e);
        };
        if value.is_null() {
            continue;
        }
        if arg.is_positional() {
            positional.push((arg, values(arg, key, value, line)?));
            continue;
        }
        let long = arg.get_long().unwrap_or(arg.get_id().as_str());
        if !arg.get_action().takes_values() {
            match value {
                Value::Bool(true) => words.push(format!("--{long}")),
                Value::Bool(false) => {}
                _ => {
                    return Err(refuse(
                        line,
                        key,
                        "boolean",
                        format!("{key} is a switch: true or false"),
                    ));
                }
            }
            continue;
        }
        let vals = values(arg, key, value, line)?;
        if arg.get_num_args().is_some_and(|n| n.max_values() > 1) {
            // One occurrence with all its values (`--between a b`): written as separate words,
            // so a value that clap would read as a flag is refused.
            if !arg.is_allow_hyphen_values_set()
                && let Some(v) = vals.iter().find(|v| v.starts_with('-'))
            {
                return Err(refuse(
                    line,
                    key,
                    "flagLike",
                    format!("{key} value {v:?} starts with '-'"),
                ));
            }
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
                    return Err(refuse(
                        line,
                        m,
                        "missing",
                        format!("{m} is needed before the arguments after it"),
                    ));
                }
                tail.append(&mut positional.swap_remove(i).1);
            }
            None => {
                missing.get_or_insert_with(|| {
                    serde_name(p, props).unwrap_or_else(|| p.get_id().to_string())
                });
            }
        }
    }
    if !tail.is_empty() {
        words.push("--".to_string());
        words.extend(tail);
    }
    Ok(())
}
