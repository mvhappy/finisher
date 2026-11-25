//! The one command registry: ids, names, command aliases, groups, usage lines, summaries, input
//! schemas and declared outputs. The map, `fin help` and `fin schema` are all generated from it.

use schemars::JsonSchema;
use serde_json::{Value, json};

use crate::registry_output::{Output, output_of};

#[derive(Clone, Copy)]
pub struct Command {
    /// The row's place in registry order (arch D54 Task 6, #230): [`commands`] lists rows by
    /// `(ord, name)`, never by where they are declared. Assigned once from the order of
    /// 2026-11-25 in steps of 10; a new command picks a free `ord` between its neighbours.
    pub ord: u32,
    /// Dotted name, e.g. "clip.insert" (also the `batch` cmd and op-style name).
    pub name: &'static str,
    pub group: &'static str,
    /// Arguments after `fin <words>`.
    pub args: &'static str,
    pub summary: &'static str,
    /// Changes the project through a transaction or history record, so supports `--dry-run`,
    /// and `--idem-key` unless its RPC takes no key (D3, [`Mark::NoIdemKey`]).
    pub write: bool,
    /// Changes anything at all: the project (every `write`), the server's state, its jobs, a
    /// session, settings or files (D4, readiness audit CLI-4). The agent runtime runs a
    /// mutating call alone and in order; a non-write that mutates refuses `--dry-run` unless it
    /// plans one itself ([`crate::flag_guard`]).
    pub mutates: bool,
    /// Plans primitive ops into an existing `Builder`, so a `batch` or `apply` line may hold it
    /// (plan 7G Decision 4): exactly the commands a [`crate::commands::Write`] holds.
    pub composable: bool,
    /// JSON Schema of the command's input (the `args` object in `batch`).
    pub schema: fn() -> Value,
    /// The stable id (arch D54): the command's first shipped name, frozen from the first
    /// public release; `None` while it equals `name`. Before that release a rename is a plain
    /// rename (name and id both change, no alias). The journal names a command by its id.
    pub id: Option<&'static str>,
    /// The command's old names, live or retired ([`crate::registry_alias`]); never in the map
    /// or `fin help`. None may exist before the first public release (#541).
    pub aliases: &'static [crate::registry_alias::Alias],
    /// What the command answers on success ([`crate::registry_output`]): checked against what
    /// it prints in every CLI test; `Untyped` only while listed in
    /// `tests/data/untyped-outputs.txt`.
    pub output: crate::registry_output::Output,
    /// What else the command is (arch D54 Task 6): its path arguments, its exceptions to the
    /// global flags and whether it reports what it shows, so a command is one row.
    pub marks: &'static [Mark],
}

/// A row's marks ([`Command::marks`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// The argument (its clap id) names a client-side file (`argKinds: path`,
    /// [`crate::agent_paths`]), resolved against `fin`'s working directory.
    Path(&'static str),
    /// A path argument sent as given, which the server resolves against the project folder
    /// ([`crate::agent_paths`]: checked from there).
    ProjectPath(&'static str),
    /// A path argument for which `-` is stdin, not a file.
    StdinPath(&'static str),
    /// A non-write that honours `--dry-run` itself ([`crate::flag_guard`]).
    PlansDryRun,
    /// A project write whose server RPC takes no idempotency key, so it refuses `--idem-key`
    /// ([`crate::flag_guard`]).
    NoIdemKey,
    /// A read that reports what it shows to `branch.seen` (arch D41, [`crate::seen`]); its
    /// declared output takes `since`.
    Sees,
}

impl Command {
    pub fn has(&self, mark: Mark) -> bool {
        self.marks.contains(&mark)
    }

    /// The arguments that name a client-side file, in declaration order.
    pub fn path_args(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.marks.iter().filter_map(|m| match m {
            Mark::Path(a) | Mark::ProjectPath(a) | Mark::StdinPath(a) => Some(*a),
            _ => None,
        })
    }

    pub fn id(&self) -> &'static str {
        self.id.unwrap_or(self.name)
    }

    /// The command's tool name for a model API or an MCP client (arch D54, agent spec §4.3):
    /// its id with `.` → `_`, so a rename never changes it (`registry_names_tests.rs`).
    pub fn tool_name(&self) -> String {
        self.id().replace('.', "_")
    }

    /// `fin clip insert --track <t> ...`
    pub fn usage(&self) -> String {
        let words = self.name.replace('.', " ");
        if self.args.is_empty() {
            format!("fin {words}")
        } else {
            format!("fin {words} {}", self.args)
        }
    }
}

pub(crate) fn schema_of<T: JsonSchema>(name: &str) -> Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({}));
    if let Some(map) = schema.as_object_mut() {
        map.insert("title".to_string(), json!(name));
    }
    schema
}

/// Adds "exactly one of `a` and `b`" to an object schema.
pub(crate) fn one_of(mut schema: Value, a: &str, b: &str) -> Value {
    schema["oneOf"] = json!([{ "required": [a] }, { "required": [b] }]);
    schema
}

/// A row that reads (no write, changes nothing, not composable), its output not yet declared.
pub(crate) const fn read(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> Value,
) -> Command {
    Command {
        ord,
        name,
        group,
        args,
        summary,
        write: false,
        mutates: false,
        composable: false,
        schema,
        id: None,
        aliases: &[],
        output: Output::Untyped,
        marks: &[],
    }
}

/// A command that is no project write but changes something (`mutates`, D4).
pub(crate) const fn act(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> Value,
) -> Command {
    Command {
        mutates: true,
        ..read(ord, name, group, args, summary, schema)
    }
}

/// A composable write answering [`crate::commands::edit::out::WriteOutput`] with `R` its
/// `resolved` part.
pub(crate) const fn edit<R: serde::de::DeserializeOwned + JsonSchema>(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> Value,
) -> Command {
    Command {
        write: true,
        mutates: true,
        composable: true,
        output: output_of::<crate::commands::edit::out::WriteOutput<R>>(),
        ..read(ord, name, group, args, summary, schema)
    }
}

pub(crate) fn none() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {},
        "additionalProperties": false,
    })
}

/// One `batch` line: `cmd` is any composable command (derived from the rows, plan 7G
/// Decision 4); also each `apply` edit.
pub(crate) fn batch_line() -> Value {
    let composable: Vec<&str> = commands()
        .filter(|c| c.composable)
        .map(|c| c.name)
        .collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "batch",
        "description": "One JSONL line on stdin; args follow `fin schema <cmd>`.",
        "type": "object",
        "required": ["cmd"],
        "properties": { "cmd": { "enum": composable }, "args": { "type": "object" } },
        "additionalProperties": false,
    })
}

pub const COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
    Command {
        ord: 1660,
        name: "batch",
        group: "batch",
        args: "< JSONL {\"cmd\":\"clip.insert\",\"args\":{...}}",
        summary: "composable writes as one tx; line n binds $clipN, $trackN, …",
        write: true,
        mutates: true,
        composable: false,
        schema: batch_line,
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::edit::out::BatchOutput>(),
    },
    Command {
        ord: 1670,
        name: "help",
        group: "meta",
        args: "<group>",
        summary: "commands of a group with usage and input schemas",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::schema::out::HelpOutput>(),
    },
    Command {
        ord: 1680,
        name: "whoami",
        group: "meta",
        args: "",
        summary: "the principal this fin proves as (anonymous without a credential)",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::schema::out::WhoamiOutput>(),
    },
    Command {
        ord: 1690,
        name: "schema",
        group: "meta",
        args: "<cmd>",
        summary: "input JSON Schema of a command, e.g. clip.insert",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: Output::Dynamic,
    },
    Command {
        ord: 1700,
        name: "schema.param",
        group: "meta",
        args: "[--scope <item|effect|track|timeline|marker|style|kind>] [--path <prefix>]",
        summary: "the settings registry: types, ranges, units, defaults",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: Output::Untyped,
    },
];

/// Every command in registry order: by `(ord, name)`, wherever a row is declared (arch D54
/// Task 6, #230). The order is observable: the server names the first matching command in it,
/// and the map and `fin help` print in it.
pub fn commands() -> impl Iterator<Item = &'static Command> {
    static ORDERED: std::sync::OnceLock<Vec<&'static Command>> = std::sync::OnceLock::new();
    ORDERED
        .get_or_init(|| in_order(rows()))
        .iter()
        .map(|c| crate::registry_alias::fixture::with_aliases(c))
}

/// `rows` in registry order.
fn in_order(rows: impl Iterator<Item = &'static Command>) -> Vec<&'static Command> {
    let mut list: Vec<&'static Command> = rows.collect();
    list.sort_by_key(|c| (c.ord, c.name));
    list
}

/// The feature modules (`registry/<feature>.rs`) and their generated index (`pnpm regen`).
mod index_gen;

/// Every declared row, in no particular order (the feature modules, then the tables not yet
/// moved into one).
fn rows() -> impl Iterator<Item = &'static Command> {
    index_gen::COMMANDS
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .chain(legacy_rows())
}

/// Every command's RPC row ([`crate::registry_rpcs::Row`]).
pub fn rpc_rows() -> impl Iterator<Item = &'static crate::registry_rpcs::Row> {
    index_gen::ROWS
        .iter()
        .flat_map(|rows| rows.iter())
        .chain(crate::registry_rpcs::ROWS)
        .chain(crate::registry_rpcs_edit::EDIT_ROWS)
        .chain(crate::registry_inspect::INSPECT_ROWS)
}

fn legacy_rows() -> impl Iterator<Item = &'static Command> {
    crate::registry_core::CORE_COMMANDS
        .iter()
        .chain(crate::registry_edit::EDIT_COMMANDS)
        .chain(crate::registry_settings::SETTINGS_COMMANDS)
        .chain(crate::registry_inspect::INSPECT_COMMANDS)
        .chain(crate::registry_plugins::PLUGIN_COMMANDS)
        .chain(crate::registry_plugins::JOB_COMMANDS)
        .chain(crate::registry_library::LIBRARY_COMMANDS)
        .chain(crate::registry_plugins::APPROVAL_COMMANDS)
        .chain(crate::registry_plugins::AGENT_COMMANDS)
        .chain(crate::registry_agent::AGENT7G_COMMANDS)
        .chain(COMMANDS)
}

/// Group names in registry order, without duplicates.
pub fn groups() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for c in commands() {
        if !out.contains(&c.group) {
            out.push(c.group);
        }
    }
    out
}

/// Finds a command by dotted name.
pub fn find(name: &str) -> Option<&'static Command> {
    commands().find(|c| c.name == name)
}

pub fn names() -> Vec<&'static str> {
    commands().map(|c| c.name).collect()
}

#[cfg(test)]
#[path = "registry_names_tests.rs"]
mod names_tests;

#[cfg(test)]
#[path = "registry_order_tests.rs"]
mod order_tests;
