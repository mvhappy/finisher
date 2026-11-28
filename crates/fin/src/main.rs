//! `fin`: the agent-only Finisher CLI (spec §9). One JSON document on stdout, stable exit
//! codes, no prompts, pagers or colour.

mod addr;
mod agent_env;
mod agent_paths;
mod agent_session;
mod auth;
mod backend;
mod budget;
mod busy_retry;
mod client;
mod client_fonts;
mod commands;
mod config;
mod conn;
mod deadline;
mod diag;
mod durations;
mod endpoint;
mod error_bounds;
mod flag_guard;
mod follow;
mod images;
mod interrupt;
mod limits;
mod map;
mod output;
mod paths;
#[cfg(windows)]
mod pipe_client;
#[cfg(windows)]
mod private_windows;
mod probed;
mod proxy_tunnel;
mod registry;
mod registry_alias;
mod registry_output;
mod registry_rpcs;
mod registry_rpcs_edit;
mod seen;
mod transcripts;
mod values;

use std::ffi::OsString;
use std::io::Read;

use clap::error::{ContextKind, ContextValue};
use clap::{Command, CommandFactory, FromArgMatches, Parser, Subcommand};
use fin_core::CoreError;
use serde_json::{Map, Value, json};

use commands::agent::AgentCmd;
use commands::approval::ApprovalCmd;
use commands::asset::AssetCmd;
use commands::bin::BinCmd;
use commands::branch::BranchCmd;
use commands::cache::CacheCmd;
use commands::caption::CaptionCmd;
use commands::clip::ClipCmd;
use commands::diagnostics::DiagnosticsCmd;
use commands::drop::DropArgs;
use commands::effect::EffectCmd;
use commands::eval::EvalCmd;
use commands::fonts::FontsCmd;
use commands::history::{CheckpointArgs, CherryPickArgs, MergeArgs, RevertArgs, UndoArgs};
use commands::item::ItemCmd;
use commands::job::{JobCmd, WaitArgs};
use commands::keyframe::KeyframeCmd;
use commands::library::LibraryCmd;
use commands::listen::ListenArgs;
use commands::log::LogArgs;
use commands::look::LookArgs;
use commands::marker::MarkerCmd;
use commands::mask::MaskCmd;
use commands::media::{GraphicCmd, ImageCmd};
use commands::media_caps::MediaCmd;
use commands::param::ParamCmd;
use commands::plugin::{PluginCmd, RegistryCmd};
use commands::project::ProjectCmd;
use commands::render::RenderArgs;
use commands::review::ReviewCmd;
use commands::search::SearchArgs;
use commands::server::ServerCmd;
use commands::style::StyleCmd;
use commands::timeline::TimelineCmd;
use commands::track::TrackCmd;
use commands::transition::TransitionCmd;
use commands::try_cmd::TryArgs;
use commands::view::ViewArgs;
use commands::{Globals, Write};

/// The command line; `Cli::command()` also parses `batch` and `apply` lines
/// (`commands::lines`, plan 7G Decision 3).
#[derive(Debug, Parser)]
#[command(name = "fin")]
pub(crate) struct Cli {
    #[command(flatten)]
    pub(crate) globals: Globals,
    /// `--seen-rev` (arch D41): beside `Globals`, read by the write path.
    #[command(flatten)]
    pub(crate) seen: commands::seen_flag::SeenFlag,
    #[command(subcommand)]
    pub(crate) command: Option<Cmd>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Cmd {
    #[command(subcommand)]
    Project(ProjectCmd),
    Status,
    View(ViewArgs),
    #[command(subcommand)]
    Asset(AssetCmd),
    #[command(subcommand)]
    Clip(ClipCmd),
    #[command(subcommand)]
    Image(ImageCmd),
    #[command(subcommand)]
    Graphic(GraphicCmd),
    #[command(subcommand)]
    Item(ItemCmd),
    #[command(subcommand)]
    Transition(TransitionCmd),
    #[command(subcommand)]
    Track(TrackCmd),
    #[command(subcommand)]
    Timeline(TimelineCmd),
    #[command(subcommand)]
    Marker(MarkerCmd),
    #[command(subcommand)]
    Bin(BinCmd),
    #[command(subcommand)]
    Param(ParamCmd),
    #[command(subcommand)]
    Keyframe(KeyframeCmd),
    #[command(subcommand)]
    Effect(EffectCmd),
    #[command(subcommand)]
    Mask(MaskCmd),
    #[command(subcommand)]
    Caption(CaptionCmd),
    #[command(subcommand)]
    Transcript(commands::transcript::TranscriptCmd),
    #[command(subcommand)]
    Analysis(commands::analysis::AnalysisCmd),
    #[command(subcommand)]
    Models(commands::analysis::models::ModelsCmd),
    #[command(subcommand)]
    Style(StyleCmd),
    #[command(subcommand)]
    Eval(EvalCmd),
    Look(LookArgs),
    Listen(ListenArgs),
    Render(RenderArgs),
    #[command(subcommand)]
    Job(JobCmd),
    Wait(WaitArgs),
    #[command(subcommand)]
    Approval(ApprovalCmd),
    #[command(subcommand)]
    Agent(AgentCmd),
    Guide(commands::guide::GuideArgs),
    #[command(subcommand)]
    Library(LibraryCmd),
    Search(SearchArgs),
    #[command(subcommand)]
    Media(MediaCmd),
    #[command(subcommand)]
    Cache(CacheCmd),
    #[command(subcommand)]
    Server(ServerCmd),
    #[command(subcommand)]
    Fonts(FontsCmd),
    #[command(subcommand)]
    Diagnostics(DiagnosticsCmd),
    #[command(subcommand)]
    Plugin(PluginCmd),
    #[command(subcommand)]
    Registry(RegistryCmd),
    #[command(subcommand)]
    Branch(BranchCmd),
    Log(LogArgs),
    Undo(UndoArgs),
    Redo,
    Checkpoint(CheckpointArgs),
    Merge(MergeArgs),
    CherryPick(CherryPickArgs),
    Drop(DropArgs),
    #[command(subcommand)]
    Review(ReviewCmd),
    Revert(RevertArgs),
    Try(TryArgs),
    Batch,
    Apply(commands::apply::ApplyArgs),
    Whoami,
    Context,
    Budget,
    Note(commands::note::NoteArgs),
    #[command(subcommand)]
    Workspace(commands::workspace::WorkspaceCmd),
    Help {
        topic: Option<String>,
    },
    Schema {
        command: Vec<String>,
        /// `fin schema param` only: a scope, item kind or effect kind.
        #[arg(long, value_name = "scope")]
        scope: Option<String>,
        /// `fin schema param` only: keep the paths it starts.
        #[arg(long, value_name = "prefix")]
        path: Option<String>,
        /// Every command, the RPCs it sends and what identifies it (committed as
        /// `packages/contracts/registry.json`).
        #[arg(long)]
        registry: bool,
        /// `fin schema <cmd> --output`: the schema of the command's answer (arch D54).
        #[arg(long)]
        output: bool,
        /// Every declared output (committed as `packages/contracts/fin-outputs.json`).
        #[arg(long)]
        outputs: bool,
        /// Every long flag of the command line (committed as `packages/contracts/fin-flags.json`).
        #[arg(long)]
        flags: bool,
    },
}

/// No clap help/version flags, help subcommand or help-on-missing-subcommand anywhere in the
/// tree: every parse problem becomes a `USAGE` document. Colour is compiled out (clap is built
/// without its `color` feature, so the colour choice is always `Never`).
pub(crate) fn configure(cmd: Command) -> Command {
    cmd.disable_help_flag(true)
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .arg_required_else_help(false)
        .mut_subcommands(configure)
}

fn context_value(v: &ContextValue) -> Value {
    match v {
        ContextValue::None => Value::Null,
        ContextValue::Bool(b) => json!(b),
        ContextValue::String(s) => json!(s),
        ContextValue::Strings(s) => json!(s),
        ContextValue::StyledStr(s) => json!(s.to_string()),
        ContextValue::StyledStrs(s) => json!(s.iter().map(ToString::to_string).collect::<Vec<_>>()),
        ContextValue::Number(n) => json!(n),
        _ => json!(v.to_string()),
    }
}

pub(crate) fn clap_usage(err: &clap::Error) -> CoreError {
    let rendered = err.render().to_string();
    let message = rendered
        .lines()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim_start_matches("error: ").to_string())
        .unwrap_or_else(|| format!("{:?}", err.kind()));
    let usage_line = rendered
        .lines()
        .find_map(|l| l.trim().strip_prefix("Usage: "))
        .map(str::to_string);
    let mut context = Map::new();
    for (kind, value) in err.context() {
        let value = context_value(value);
        if kind == ContextKind::Usage || value.as_array().is_some_and(Vec::is_empty) {
            continue;
        }
        let name = format!("{kind:?}");
        let mut chars = name.chars();
        let key = chars
            .next()
            .map(|c| c.to_ascii_lowercase().to_string() + chars.as_str())
            .unwrap_or_default();
        context.insert(key, value);
    }
    let mut details = json!({ "kind": format!("{:?}", err.kind()), "context": context });
    let suggested = [
        ContextKind::SuggestedArg,
        ContextKind::SuggestedSubcommand,
        ContextKind::ValidSubcommand,
    ]
    .iter()
    .filter_map(|k| err.get(*k).map(context_value))
    .find(|v| v.as_array().is_none_or(|a| !a.is_empty()));
    if let Some(alternatives) = suggested {
        details["alternatives"] = alternatives;
    }
    let fix = match &usage_line {
        Some(u) => format!("usage: {u}; run `fin` for the command map"),
        None => "run `fin` for the command map or `fin help <group>`".to_string(),
    };
    output::usage(message, details, fix)
}

/// The parsed command line, the registry name of its command as clap's subcommand chain gives
/// it (what the flag guard and `FIN_CALL` key on: `fin schema param` is `schema`), and the
/// registry row it runs (what the output check names it by: `schema.param`, #571).
type Named = (Cli, Option<String>, Option<String>);

fn parse_named(args: Vec<OsString>) -> Result<Named, CoreError> {
    let mut cmd = configure(Cli::command());
    let matches = cmd
        .try_get_matches_from_mut(&args)
        .map_err(|e| clap_usage(&e))?;
    diag::note_matches(&cmd, &matches);
    let cli = Cli::from_arg_matches(&matches).map_err(|e| clap_usage(&e))?;
    let name = agent_env::command_name(&matches);
    let row = diag::command_row(&cmd, &matches);
    // Under an agent credential, file arguments are confined before anything opens them (14c).
    agent_paths::check_project(cli.globals.project.as_deref())?;
    agent_paths::check_matches(&matches, name.as_deref(), cli.globals.project.as_deref())?;
    Ok((cli, name, row))
}

#[cfg(test)]
fn parse(args: Vec<OsString>) -> Result<Cli, CoreError> {
    parse_named(args).map(|(cli, ..)| cli)
}

fn run(args: Vec<OsString>) -> Result<Value, CoreError> {
    // `fin @<id> <command> …` (sp8b Task 10): a plugin command, not a clap one.
    if let Some(inv) = commands::plugin_cmd::split(&args) {
        let inv = inv?;
        agent_paths::check_project(inv.project.as_deref())?;
        let backend = backend::select(inv.project.as_deref())?;
        return commands::plugin_cmd::run(backend.as_ref(), &inv);
    }
    // The output check's own fixtures (test-hooks only, arch D54).
    if let Some(answer) = registry_output::fixture::run() {
        return answer;
    }
    // Every row's sample command line (test-hooks only, arch D54 Task 6).
    if let Some(answer) = registry::samples_hook() {
        return answer;
    }
    // A command alias's words become the current command's before anything reads them (D54).
    let args = registry_alias::rewrite(args)?;
    // `--help` (or `-h`) anywhere before `--`: the help of the command or group it follows
    // (CLI-8), never a USAGE error.
    if let Some(help) = help_for(&args) {
        return help;
    }
    let (mut cli, name, row) = parse_named(args)?;
    // `--dry-run` and `--idem-key` only where the command honours them (D3, CLI-1).
    flag_guard::check(&cli.globals, name.as_deref())?;
    commands::seen_flag::check(&cli.seen, name.as_deref())?;
    commands::seen_flag::set(cli.seen);
    // What the command's own row declares it answers, checked in tests (arch D54).
    output::begin(row.as_deref())?;
    agent_env::apply(&mut cli.globals, name.as_deref())?;
    follow::set(&cli.globals);
    let g = &cli.globals;
    let backend = || backend::select(g.project.as_deref());
    // Every write a line may also hold, through the one mapping lines use (7G Decision 3).
    let command = match cli.command.map(Write::from_cmd) {
        Some(Ok(step)) => {
            let b = backend()?;
            // A refusal only the caller's own records caused is planned again (arch D41).
            let write = || commands::write(b.as_ref(), g, step.clone());
            return seen::write::replanned(b.as_ref(), write);
        }
        Some(Err(other)) => Some(*other),
        None => None,
    };
    match command {
        None | Some(Cmd::Help { topic: None }) => Ok(map::map()),
        Some(Cmd::Help { topic: Some(t) }) if t.starts_with('@') => {
            // `plugin.commands`' answer, tagged as `help`'s plugin branch (#571 item 5).
            commands::plugin_cmd::list(backend()?.as_ref(), Some(&t)).map(|mut doc| {
                doc["kind"] = serde_json::json!("plugin");
                doc
            })
        }
        Some(Cmd::Help { topic: Some(t) }) => commands::schema::help(&t),
        Some(Cmd::Schema {
            command,
            scope,
            path,
            registry,
            output: out,
            outputs,
            flags,
        }) => match command.as_slice() {
            [] if flags && !outputs && !registry && !out && scope.is_none() && path.is_none() => {
                Ok(commands::schema::flag_names(&configure(Cli::command())))
            }
            _ if flags => Err(output::usage(
                "--flags takes no command, --output, --outputs, --registry, --scope or --path",
                json!({ "command": command }),
                "run fin schema --flags alone",
            )),
            [] if outputs && !registry && !out && scope.is_none() && path.is_none() => {
                Ok(registry_output::outputs())
            }
            _ if outputs => Err(output::usage(
                "--outputs takes no command, --output, --registry, --scope or --path",
                json!({ "command": command }),
                "run fin schema --outputs alone",
            )),
            [] if registry && !out && scope.is_none() && path.is_none() => {
                Ok(commands::schema_registry::registry())
            }
            _ if registry => Err(output::usage(
                "--registry takes no command, --output, --scope or --path",
                json!({ "command": command }),
                "run fin schema --registry alone",
            )),
            _ if out && (command.is_empty() || scope.is_some() || path.is_some()) => {
                Err(output::usage(
                    "--output takes one command and nothing else",
                    json!({ "command": command }),
                    "run fin schema <cmd> --output, e.g. fin schema status --output",
                ))
            }
            _ if out => commands::schema::output(&command),
            [p] if p == "param" => commands::schema::params(scope.as_deref(), path.as_deref()),
            [c] if c == "commands" && scope.is_none() && path.is_none() => {
                Ok(commands::schema::index(&configure(Cli::command())))
            }
            _ if scope.is_some() || path.is_some() => Err(output::usage(
                "--scope and --path belong to fin schema param",
                json!({ "command": command }),
                "run fin schema param [--scope <s>] [--path <p>], or fin schema <cmd> alone",
            )),
            _ => commands::schema::schema(&command),
        },
        Some(Cmd::Status) => commands::view::status(backend()?.as_ref(), g),
        Some(Cmd::View(a)) => commands::view::view(backend()?.as_ref(), g, &a),
        Some(Cmd::Project(ProjectCmd::Create(a))) => {
            commands::project::create(backend()?.as_ref(), g, &a)
        }
        Some(Cmd::Project(ProjectCmd::Open(a))) => commands::project::open(backend()?.as_ref(), &a),
        Some(Cmd::Project(ProjectCmd::List(_))) => commands::project::list(backend()?.as_ref()),
        Some(Cmd::Project(cmd)) => commands::project::storage(backend()?.as_ref(), g, &cmd),
        Some(Cmd::Asset(AssetCmd::Ls(a))) => commands::inspect::assets(backend()?.as_ref(), g, &a),
        Some(Cmd::Track(TrackCmd::Ls(a))) => commands::inspect::tracks(backend()?.as_ref(), g, &a),
        Some(Cmd::Bin(BinCmd::Ls(a))) => commands::inspect::bins(backend()?.as_ref(), g, &a),
        Some(Cmd::Effect(EffectCmd::Ls(a))) => {
            commands::inspect::effects(backend()?.as_ref(), g, &a)
        }
        Some(Cmd::Mask(MaskCmd::Ls(a))) => commands::inspect::masks(backend()?.as_ref(), g, &a),
        Some(Cmd::Asset(c)) if c.served() => commands::asset::served(backend()?.as_ref(), g, &c),
        Some(Cmd::Style(StyleCmd::Ls)) => commands::style::ls(backend()?.as_ref(), g),
        Some(Cmd::Eval(c)) => commands::eval::run(backend()?.as_ref(), g, &c),
        Some(Cmd::Look(a)) => commands::look::run(backend()?.as_ref(), g, &a),
        Some(Cmd::Listen(a)) => commands::listen::run(backend()?.as_ref(), g, &a),
        Some(Cmd::Render(a)) => commands::render::run(backend()?.as_ref(), g, &a),
        Some(Cmd::Job(c)) => commands::job::run(backend()?.as_ref(), &c),
        Some(Cmd::Wait(a)) => commands::job::wait(backend()?.as_ref(), &a),
        Some(Cmd::Approval(c)) => commands::approval::run(backend()?.as_ref(), &c),
        Some(Cmd::Agent(c)) => commands::agent::run(backend()?.as_ref(), &c, g.project.as_deref()),
        Some(Cmd::Guide(a)) => commands::guide::run(backend()?.as_ref(), &a),
        Some(Cmd::Library(c)) => commands::library::run(backend()?.as_ref(), &c),
        Some(Cmd::Search(a)) => commands::search::run(backend()?.as_ref(), &a),
        Some(Cmd::Media(c)) => commands::media_caps::run(backend()?.as_ref(), g, &c),
        Some(Cmd::Cache(c)) => commands::cache::run(backend()?.as_ref(), &c),
        Some(Cmd::Transcript(commands::transcript::TranscriptCmd::Show(a))) => {
            commands::transcript::show(backend()?.as_ref(), g, &a)
        }
        Some(Cmd::Analysis(c)) => commands::analysis::run(backend()?.as_ref(), g, &c),
        Some(Cmd::Models(c)) => commands::analysis::models::run(backend()?.as_ref(), &c),
        Some(Cmd::Server(c)) => commands::server::run(&c),
        Some(Cmd::Fonts(c)) => commands::fonts::read(backend()?.as_ref(), g, &c),
        Some(Cmd::Diagnostics(c)) => commands::diagnostics::run(backend()?.as_ref(), g, &c),
        Some(Cmd::Plugin(PluginCmd::Commands(a))) => {
            commands::plugin_cmd::list(backend()?.as_ref(), a.id.as_deref())
        }
        Some(Cmd::Plugin(c)) => commands::plugin::plugin(backend()?.as_ref(), &c),
        Some(Cmd::Registry(c)) => commands::plugin::registry(backend()?.as_ref(), &c),
        Some(Cmd::Branch(cmd)) => commands::branch::run(backend()?.as_ref(), g, &cmd),
        Some(Cmd::Log(a)) => commands::log::run(backend()?.as_ref(), g, &a),
        Some(Cmd::Undo(a)) => commands::history::undo(backend()?.as_ref(), g, &a),
        Some(Cmd::Redo) => commands::history::redo(backend()?.as_ref(), g),
        Some(Cmd::Checkpoint(a)) => commands::history::checkpoint(backend()?.as_ref(), g, &a),
        Some(Cmd::Merge(a)) => commands::history::merge(backend()?.as_ref(), g, &a),
        Some(Cmd::CherryPick(a)) => commands::history::cherry_pick(backend()?.as_ref(), g, &a),
        Some(Cmd::Review(c)) => commands::review::run(backend()?.as_ref(), g, &c),
        Some(Cmd::Drop(a)) => commands::drop::run(backend()?.as_ref(), g, &a),
        Some(Cmd::Revert(a)) => commands::history::revert(backend()?.as_ref(), g, &a),
        Some(Cmd::Try(a)) => commands::try_cmd::run(backend()?.as_ref(), g, &a),
        Some(Cmd::Whoami) => commands::whoami::run(),
        Some(Cmd::Context) => commands::context::context(backend()?.as_ref(), g),
        Some(Cmd::Note(a)) => commands::note::run(backend()?.as_ref(), &a),
        Some(Cmd::Workspace(c)) => commands::workspace::run(backend()?.as_ref(), g, &c),
        Some(Cmd::Budget) => commands::context::budget(backend()?.as_ref()),
        Some(Cmd::Apply(a)) => commands::apply::run(backend()?.as_ref(), g, &a),
        // Taken by `Write::from_cmd` above; listed so a new command still has to be placed.
        Some(
            c @ (Cmd::Asset(_)
            | Cmd::Clip(_)
            | Cmd::Image(_)
            | Cmd::Graphic(_)
            | Cmd::Item(_)
            | Cmd::Transition(_)
            | Cmd::Track(_)
            | Cmd::Timeline(_)
            | Cmd::Marker(_)
            | Cmd::Bin(_)
            | Cmd::Param(_)
            | Cmd::Keyframe(_)
            | Cmd::Effect(_)
            | Cmd::Mask(_)
            | Cmd::Caption(_)
            | Cmd::Transcript(_)
            | Cmd::Style(_)),
        ) => no_handler(&c),
        Some(Cmd::Batch) => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input).map_err(|e| {
                output::usage(
                    format!("cannot read stdin: {e}"),
                    json!({}),
                    "pipe UTF-8 JSONL to `fin batch`",
                )
            })?;
            let b = backend()?;
            seen::write::replanned(b.as_ref(), || commands::batch(b.as_ref(), g, &input))
        }
    }
}

/// `fin … --help`: `fin help <command or group>` for the longest run of words naming one (the
/// map when none does). `None` without `--help`/`-h` before `--`.
fn help_for(args: &[OsString]) -> Option<Result<Value, CoreError>> {
    let words: Vec<&str> = args
        .iter()
        .skip(1)
        .filter_map(|a| a.to_str())
        .take_while(|a| *a != "--")
        .collect();
    if !words.iter().any(|w| *w == "--help" || *w == "-h") {
        return None;
    }
    let plain: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !w.starts_with('-'))
        .collect();
    let named = (0..plain.len()).find_map(|start| {
        (start + 1..=plain.len()).rev().find_map(|end| {
            let topic = plain[start..end].join(" ");
            let dotted = topic.replace(' ', ".");
            (registry::find(&dotted).is_some() || registry::groups().contains(&dotted.as_str()))
                .then_some(topic)
        })
    });
    Some(match named {
        Some(topic) => commands::schema::help(&topic),
        None => Ok(map::map()),
    })
}

/// A write command [`Write::from_cmd`] did not take: never reached (it takes every one).
fn no_handler(cmd: &Cmd) -> Result<Value, CoreError> {
    Err(output::internal(
        "no handler for this command",
        json!({ "command": format!("{cmd:?}") }),
    ))
}

fn main() {
    diag::begin();
    diag::install_panic_hook();
    // `FIN_TEST_PANIC` (test builds only) before anything else; the overall deadline
    // (5A Decision 36) bounds the command, not D6's recording, which has its own budget.
    diag::test_panic();
    let result = harden()
        .and_then(|()| deadline::start())
        .and_then(|()| run(std::env::args_os().collect()));
    let code = match &result {
        // Ctrl-C while following a job (`fin render`, 6E Decision 21): 130 whatever the answer,
        // also when the job had already finished and its report is printed.
        Ok(doc) if interrupt::requested() => {
            output::ok(doc);
            interrupt::EXIT
        }
        Ok(doc) => output::ok(doc),
        Err(e) if interrupt::requested() => {
            output::error(e);
            interrupt::EXIT
        }
        Err(e) => output::error(e),
    };
    diag::finish(&result, code);
    std::process::exit(code);
}

/// Windows, a person's `fin` (no `FIN_CREDENTIAL`, so it may read `local.key`): this process,
/// its token and its threads closed to the user SID before the key is read, so the restricted
/// agent CLI tree cannot read it from this process's memory (#189 option B). A session's or a
/// hook's `fin` holds its own credential only and is left as it is.
fn harden() -> Result<(), CoreError> {
    #[cfg(windows)]
    if std::env::var_os("FIN_CREDENTIAL").is_none() {
        fin_sandbox::windows::harden::current_process().map_err(|e| {
            CoreError::new(
                "SANDBOX_UNAVAILABLE",
                format!("cannot protect this process before it reads the local key: {e}"),
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "guide_topics_tests.rs"]
mod guide_topics_tests;
