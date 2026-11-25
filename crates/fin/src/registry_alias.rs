//! Command aliases (arch D54, #325): a renamed command's old names. A **live** alias runs the
//! command and the answer says so (`deprecated: {command, use}`); a **retired** one is refused
//! with the new words (`COMMAND_RETIRED`, exit 2) and stays a row for ever, so its name is never
//! given to another command and old `deny`/`ask` rules keep matching it. Whether an alias is live
//! is the row's state, never the clock: at a **major** release cut every alias live in the latest
//! release tag before the cut flips to `Retired` by a code change (#541 checks it); a minor or
//! patch cut changes no alias state. Before the first public release a
//! rename is a plain rename and no alias exists (`ALIAS_BEFORE_FIRST_RELEASE`).
//!
//! One resolver serves the command line (argv is rewritten **before clap**, since a rename may
//! cross groups), `batch` and `apply` lines and `fin schema`: everything after it sees the
//! current name.

use std::ffi::OsString;

use clap::CommandFactory;
use fin_core::CoreError;
use serde_json::{Value, json};

use crate::registry::{Command, commands};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AliasState {
    Live,
    Retired,
}

impl AliasState {
    pub fn as_str(self) -> &'static str {
        match self {
            AliasState::Live => "live",
            AliasState::Retired => "retired",
        }
    }
}

/// One old name of a command (dotted, as the name it replaced).
#[derive(Debug, Clone, Copy)]
pub struct Alias {
    pub name: &'static str,
    pub state: AliasState,
}

/// What a spelling names.
pub enum Resolved<'a> {
    Current(&'a Command),
    Alias(&'a Command, &'a Alias),
    Retired(&'a Command, &'a Alias),
    Unknown,
}

pub fn resolve_in<'a>(rows: impl IntoIterator<Item = &'a Command>, name: &str) -> Resolved<'a> {
    for c in rows {
        if c.name == name {
            return Resolved::Current(c);
        }
        if let Some(a) = c.aliases.iter().find(|a| a.name == name) {
            return match a.state {
                AliasState::Live => Resolved::Alias(c, a),
                AliasState::Retired => Resolved::Retired(c, a),
            };
        }
    }
    Resolved::Unknown
}

/// [`resolve_in`] over the registry.
pub fn resolve(name: &str) -> Resolved<'static> {
    resolve_in(commands(), name)
}

/// The `deprecated` notice of a live alias's answer.
pub fn notice(c: &Command, a: &Alias) -> Value {
    json!({ "command": a.name, "use": c.name })
}

/// `COMMAND_RETIRED {command, use}` (exit 2), with the current words as the fix.
pub fn retired(c: &Command, a: &Alias) -> CoreError {
    CoreError::new(
        "COMMAND_RETIRED",
        format!(
            "{} was renamed to {} and the old name is retired",
            a.name, c.name
        ),
    )
    .with_details(json!({ "command": a.name, "use": c.name }))
    .with_fix(format!("run `fin {} …` instead", c.name.replace('.', " ")))
}

/// The root's long flags that take a value (`--branch <b>`): their next word is a value.
fn valued_globals(cli: &clap::Command) -> Vec<String> {
    cli.get_arguments()
        .filter(|a| a.get_action().takes_values())
        .filter_map(|a| a.get_long().map(|l| format!("--{l}")))
        .collect()
}

fn is_global(cli: &clap::Command, flag: &str) -> bool {
    let long = flag.split('=').next().unwrap_or(flag);
    cli.get_arguments()
        .any(|a| a.get_long().is_some_and(|l| long == format!("--{l}")))
}

/// The positions of the command words: up to two words before `--`, skipping the global flags
/// (and the value of one that takes it) before and between them.
fn word_positions(cli: &clap::Command, args: &[OsString]) -> Vec<usize> {
    let valued = valued_globals(cli);
    let mut words = Vec::new();
    let mut i = 1;
    while i < args.len() && words.len() < 2 {
        let Some(a) = args[i].to_str() else { break };
        if a == "--" {
            break;
        }
        if a.starts_with('-') {
            // After the first word only a global flag may come before the second.
            if !words.is_empty() && !is_global(cli, a) {
                break;
            }
            if valued.iter().any(|v| v == a) {
                i += 1;
            }
        } else {
            words.push(i);
        }
        i += 1;
    }
    words
}

/// The command line with an alias's words replaced by the current command's, and the
/// alias's notice; a retired alias is [`retired`]. `cli` is `fin`'s clap command.
pub fn rewrite_in<'a>(
    rows: impl IntoIterator<Item = &'a Command>,
    cli: &clap::Command,
    args: &[OsString],
) -> Result<(Vec<OsString>, Option<Value>), CoreError> {
    let rows: Vec<&Command> = rows.into_iter().collect();
    let words = word_positions(cli, args);
    let spelled: Vec<&str> = words.iter().filter_map(|&i| args[i].to_str()).collect();
    for n in (1..=spelled.len()).rev() {
        match resolve_in(rows.iter().copied(), &spelled[..n].join(".")) {
            Resolved::Unknown => continue,
            Resolved::Current(_) => break,
            Resolved::Retired(c, a) => return Err(retired(c, a)),
            Resolved::Alias(c, a) => {
                let mut out: Vec<OsString> = Vec::with_capacity(args.len() + 1);
                for (i, arg) in args.iter().enumerate() {
                    if i == words[0] {
                        out.extend(c.name.split('.').map(OsString::from));
                    } else if !words[1..n].contains(&i) {
                        out.push(arg.clone());
                    }
                }
                return Ok((out, Some(notice(c, a))));
            }
        }
    }
    Ok((args.to_vec(), None))
}

/// [`rewrite_in`] over the registry; a live alias's notice goes on the answer
/// ([`crate::output::deprecated`]). Nothing to do while no command has an alias.
pub fn rewrite(args: Vec<OsString>) -> Result<Vec<OsString>, CoreError> {
    if commands().all(|c| c.aliases.is_empty()) {
        return Ok(args);
    }
    let cli = crate::configure(crate::Cli::command());
    let (args, notice) = rewrite_in(commands(), &cli, &args)?;
    if let Some(n) = notice {
        crate::output::deprecated(n);
    }
    Ok(args)
}

/// The `test-hooks` fixture: with `FIN_TEST_ALIASES` set, `track.add` has the live alias
/// `lane.add` and the retired `track.create` (`tests/cli_alias.rs`), and the read `track.ls` the
/// live alias `lane.ls` (`tests/cli_seen.rs`: a read's marks follow the row, not the spelling).
/// The variable is read only through `backend::test_hook`, which reads nothing in a release
/// build; without it the registry (and its export) is unchanged.
pub mod fixture {
    use std::sync::OnceLock;

    use super::{Alias, AliasState};
    use crate::registry::Command;

    const FIXTURE: &[(&str, &[Alias])] = &[
        (
            "track.add",
            &[
                Alias {
                    name: "lane.add",
                    state: AliasState::Live,
                },
                Alias {
                    name: "track.create",
                    state: AliasState::Retired,
                },
            ],
        ),
        (
            "track.ls",
            &[Alias {
                name: "lane.ls",
                state: AliasState::Live,
            }],
        ),
    ];

    /// The fixture's aliases of `name` (switched on or not).
    #[cfg(test)]
    pub fn aliases_of(name: &str) -> &'static [Alias] {
        FIXTURE
            .iter()
            .find(|(t, _)| *t == name)
            .map_or(&[], |(_, a)| a)
    }

    fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| crate::backend::test_hook("FIN_TEST_ALIASES").is_some())
    }

    /// `c`, or the fixture's copy of it with aliases.
    pub fn with_aliases(c: &'static Command) -> &'static Command {
        static ROWS: [OnceLock<Command>; FIXTURE.len()] =
            [const { OnceLock::new() }; FIXTURE.len()];
        let Some(i) = FIXTURE.iter().position(|(t, _)| *t == c.name) else {
            return c;
        };
        if !on() {
            return c;
        }
        ROWS[i].get_or_init(|| Command {
            aliases: FIXTURE[i].1,
            ..*c
        })
    }
}

#[cfg(test)]
#[path = "registry_alias_tests.rs"]
mod tests;
