//! `fin` alone: a one-screen map of every command name by group, the global flags and the
//! conventions an agent needs (kept under 1.5k tokens; asserted in tests). Usage lines are in
//! `fin help <group>`.

use serde_json::{Value, json};

use crate::registry::{commands, groups};

/// `"<group>: <invocation>, <invocation>…"` per group: each command as typed after `fin`
/// (`clip: clip insert, clip trim`; `read: status, look`), so a command outside its group's
/// words is never read as `fin <group> <name>` (CLI-5).
fn names_by_group() -> Vec<String> {
    groups()
        .into_iter()
        .map(|g| {
            let names: Vec<String> = commands()
                .filter(|c| c.group == g)
                .map(|c| c.name.replace('.', " "))
                .collect();
            format!("{g}: {}", names.join(", "))
        })
        .collect()
}

pub fn map() -> Value {
    json!({
        "kind": "map",
        "fin": "agent-only Finisher CLI; stdout is one JSON document, stderr is logs",
        "groups": groups(),
        "commands": names_by_group(),
        "synopsis": "fin <command> ... (each listed as typed after fin); fin help <group> gives each command's usage, flags and input schema",
        "globals": [
            "--project <dir>  # default: nearest ancestor with finisher.project.json",
            "--branch <b>  # branch to read/write (default: `fin try` switch, else main)",
            "--timeline <tl>  # timeline for track add, marker add, eval (default: the first)",
            "--dry-run  # validate and show the result without committing (any write; render plans); refused where a command acts at once",
            "--idem-key <k>  # retry-safe writes; becomes txId; refused by commands that are not writes",
        ],
        "time": "12.4s | 00:12.4 | 01:00:12.4 | f300 (frames) | 62/5; deltas are signed: +0.5s, -1s",
        "modes": "ripple (default for clips) | overwrite (default for other kinds; lift for deletes) | roll (trims); echoed as resolved.mode",
        "writeHelp": "{rev, txId, bindings, diff, resolved}; --dry-run: {dryRun:true, txId, bindings, diff, resolved}; batch, apply: steps (each {cmd, resolved}) in place of resolved",
        "errorHelp": "{error:{code, message, details, fix}}",
        "exit": "0 ok, 2 USAGE, 3 validation, 4 CONFLICT, 5 SERVER_UNAVAILABLE, 6 internal, 7 denied (needs a person; do not retry), 8 APPROVAL_PENDING (a person was asked: wait, then repeat)",
        "pluginsHelp": "fin @<pub>/<name> <command> --<arg> <v>; fin help @<pub>/<name> lists its commands",
        "moreHelp": "fin help <group>; fin schema <cmd>",
    })
}

#[cfg(test)]
mod tests {
    use super::{map, names_by_group};

    /// CLI-5: every listed invocation is a registry command as typed (`status`, not `read status`).
    #[test]
    fn the_map_lists_full_invocations() {
        let lines = names_by_group();
        let mut listed: Vec<String> = lines
            .iter()
            .flat_map(|l| {
                l.split_once(": ")
                    .unwrap()
                    .1
                    .split(", ")
                    .map(str::to_string)
            })
            .collect();
        let mut names: Vec<String> = crate::registry::commands()
            .map(|c| c.name.replace('.', " "))
            .collect();
        listed.sort();
        names.sort();
        assert_eq!(listed, names);
        let read = lines.iter().find(|l| l.starts_with("read: ")).unwrap();
        assert!(
            read.contains("status") && !read.contains("read status"),
            "{read}"
        );
    }
    use crate::output::exit_code;

    /// The map feeds the agent's system prompt: it must name every exit class an agent can see,
    /// exit 8 (pending: wait, then repeat) included, and each named class must be the exit the
    /// binary really uses.
    #[test]
    fn exit_line_names_every_class_including_pending() {
        let m = map();
        let line = m["exit"].as_str().expect("exit is text");
        assert!(
            line.contains("8 APPROVAL_PENDING (a person was asked: wait, then repeat)"),
            "{line}"
        );
        assert!(
            line.contains("7 denied (needs a person; do not retry)"),
            "{line}"
        );
        for (code, name) in [
            (2, "USAGE"),
            (5, "SERVER_UNAVAILABLE"),
            (7, "APPROVAL_DENIED"),
            (8, "APPROVAL_PENDING"),
        ] {
            assert_eq!(exit_code(name, None), code, "{name}");
            assert!(
                line.contains(&format!("{code} ")),
                "exit {code} is not in the map: {line}"
            );
        }
    }
}
