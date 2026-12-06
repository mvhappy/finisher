//! The plugin test harness (sub-project 8 spec §7.4; plan 8B Task 14).
//!
//! A fake host ([`fake_host`]) that starts a plugin as the real host does (its runtime's
//! program, a trailing `--warm` for a warm process, the environment allow-list, a private temp
//! directory as its working directory) and speaks the host side of the `fin-jobs` envelope:
//! `hello`, `start` with a [`PluginContext`](fin_plugin_api::protocol::PluginContext) in
//! `extra`, `call` → `reply`, `cancel`, `ready`, `shutdown`. It serves `project.snapshot` and
//! `project.view` from a fixture snapshot ([`fixtures`]), `net.fetch`/`net.read` from a fake
//! HTTPS API on loopback with a certificate made for the run ([`fake_https`]): the fake host is
//! the broker, so the plugin never connects itself. It records every call.
//!
//! A conformance profile ([`profiles`]) runs a plugin through it and reports findings: the
//! `command` profile in 8B, the `hook` profile in 7F, the `analyzer` profile in 8C, the `file`
//! profile in 8L, the `codec` profile's decoder and encoder checks in 8H; `provider` and `matte` arrive with
//! their batches (8G, 8H).
//! `fin-plugin test` is its command line.

pub mod calls;
pub mod fake_host;
pub mod fake_https;
pub mod fixtures;
pub mod plugin;
pub mod process;
pub mod profiles;
pub mod report;
pub mod scan;

use std::path::PathBuf;

use serde::Serialize;
use serde_json::{Map, Value};

pub use report::{ContentReport, Finding, HookReport, Report, UiReport, UiSurfaceReport};

/// A profile `fin-plugin test --profile` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Commands (spec §3.8): every declared command answers in time, with valid output.
    Command,
    /// Hook handlers (7F Task 9): every declared handler answers a sample request of its event
    /// in time with one valid reply (`allow`, `block`, `context`).
    Hook,
    /// Analyzers (8C Task 26): every declared analyzer runs cold on a synthetic input, writes
    /// its artifact with the declared size, reports progress at the kind's cadence and honours
    /// a cancel.
    Analyzer,
    /// File commands (8L Task 9): every declared import and export runs cold on a sample input
    /// and the fixture snapshot, answers a result of its direction, and leaves in `out/` exactly
    /// the files it declares, of the types it declared; an import or export has no egress.
    File,
    /// Content packs (8J Task 15, fc §7.3): every definition validates with its consumer's check,
    /// names are qualified and collide with nothing reserved, message keys exist and agent-facing
    /// text passes the scrubber.
    Content,
    /// Headless UI (8K Task 13, fc §7.3): surfaces validate against the closed vocabulary, state
    /// documents match their schemas under a fixture context, every button/tool/card/keybinding
    /// names an existing command, themes pass token and contrast checks, keybindings avoid
    /// reserved chords, and U7 agent parity and label lints hold.
    Ui,
    /// Codec backends (8H Tasks 29 and 30, media §13.5): every declared decoder decodes the
    /// generated fixtures to the right frame ids (T3 where it claims bit-exactness), seeks
    /// within its declared cost, reports its capabilities truthfully, survives truncated and
    /// corrupt input with typed errors, answers a cancel within 2 s and keeps `fin-shm`'s ring
    /// rules; every declared encoder round-trips within T5 with exact frame counts and the
    /// requested GOP.
    Codec,
}

impl Profile {
    pub fn name(self) -> &'static str {
        match self {
            Profile::Command => "command",
            Profile::Hook => "hook",
            Profile::Analyzer => "analyzer",
            Profile::File => "file",
            Profile::Content => "content",
            Profile::Ui => "ui",
            Profile::Codec => "codec",
        }
    }

    /// `command`, `hook`, `analyzer`, `file`, `content`, `ui` or `codec`; a later batch's
    /// profile is refused with the batch it arrives in.
    pub fn parse(name: &str) -> Result<Profile, HarnessError> {
        let later = match name {
            "command" => return Ok(Profile::Command),
            "hook" => return Ok(Profile::Hook),
            "analyzer" => return Ok(Profile::Analyzer),
            "file" => return Ok(Profile::File),
            "content" => return Ok(Profile::Content),
            "ui" => return Ok(Profile::Ui),
            "codec" => return Ok(Profile::Codec),
            "provider" => "8G",
            "matte" => "8H",
            _ => {
                return Err(HarnessError::new(
                    "USAGE",
                    format!(
                        "unknown profile {name:?}; the profiles are: command, hook, analyzer, file, content, ui, codec"
                    ),
                ));
            }
        };
        Err(HarnessError::new(
            "USAGE",
            format!(
                "the {name} profile arrives with sub-project {later}; this harness has: command, hook, analyzer, file, content, ui, codec"
            ),
        )
        .with("profile", name)
        .with("availableFrom", later))
    }
}

/// What to test and how.
#[derive(Debug, Clone)]
pub struct Options {
    /// The plugin's folder (its `finisher-plugin.json`).
    pub dir: PathBuf,
    pub profile: Profile,
    /// A snapshot (a fin-core project as JSON) in place of the built-in fixture.
    pub fixture: Option<PathBuf>,
    /// A native plugin's executable for this host, in place of the manifest's (a source tree
    /// has no build outputs under `bin/`).
    pub exec: Option<PathBuf>,
    /// The Node that runs a `node` plugin (`node` on `PATH` when absent).
    pub node: Option<PathBuf>,
    /// For the `ui` profile: host-context path overrides merged onto the snapshot's fixture context.
    pub ui_context: Option<Map<String, Value>>,
    /// For the `ui` profile: render only this named status item or pane (`UI_SURFACE_UNKNOWN` if
    /// the manifest does not declare it; `None` renders every declared stateful surface).
    pub ui_surface: Option<String>,
    /// Validation provenance class (defaults to `fin_plugin_api::provenance::publishable()`).
    pub source: Option<fin_plugin_api::SourceClass>,
}

impl Options {
    pub fn new(dir: impl Into<PathBuf>) -> Options {
        Options {
            dir: dir.into(),
            profile: Profile::Command,
            fixture: None,
            exec: None,
            node: None,
            ui_context: None,
            ui_surface: None,
            source: None,
        }
    }
}

/// Why a run could not happen at all (as opposed to a [`Finding`]): `{code, message, details,
/// fix?}` with the codes `fin-plugin` uses.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HarnessError {
    pub code: String,
    pub message: String,
    pub details: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl HarnessError {
    pub fn new(code: &str, message: impl Into<String>) -> HarnessError {
        HarnessError {
            code: code.into(),
            message: message.into(),
            details: Map::new(),
            fix: None,
        }
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> HarnessError {
        self.details.insert(key.into(), value.into());
        self
    }

    pub fn fix(mut self, fix: &str) -> HarnessError {
        self.fix = Some(fix.into());
        self
    }
}

impl std::fmt::Display for HarnessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for HarnessError {}

/// Loads the plugin and the fixture and runs the profile. `Err` only when nothing could be
/// tested (the manifest, the runtime, the fixture); a plugin that fails the profile is an
/// `Ok` report with `ok: false` and its findings.
pub fn run(opts: &Options) -> Result<Report, HarnessError> {
    if opts.profile == Profile::Content {
        return profiles::content::run(&opts.dir);
    }
    let snapshot = match &opts.fixture {
        Some(path) => fixtures::Snapshot::load(path)?,
        None => fixtures::Snapshot::builtin(),
    };
    if opts.profile == Profile::Ui {
        return profiles::ui::run(opts, &snapshot);
    }
    if opts.profile == Profile::Codec {
        // The profile tests what the host consumes from Task 31 on: it loads the manifest as a
        // host that advertises `kind:codecBackends` would.
        let plugin = plugin::load_with(
            &opts.dir,
            opts.exec.as_deref(),
            opts.node.as_deref(),
            &["kind:codecBackends"],
        )?;
        return profiles::codec::run(&plugin);
    }
    let plugin = plugin::load(&opts.dir, opts.exec.as_deref(), opts.node.as_deref())?;
    let mut report = match opts.profile {
        Profile::Command => profiles::command::run(&plugin, &snapshot),
        Profile::Hook => profiles::hook::run(&plugin, &snapshot),
        Profile::Analyzer => profiles::analyzer::run(&plugin, &snapshot),
        Profile::File => profiles::file::run(&plugin, &snapshot),
        Profile::Content | Profile::Ui | Profile::Codec => unreachable!(),
    }?;
    scrub_findings(&mut report.findings, &plugin);
    Ok(report)
}

/// No finding names a path (an error's text may carry one: a spawn error its program's): the
/// plugin's folder, its program and the temp folder become `<path>`, as does any other path.
pub(crate) fn scrub_findings(findings: &mut [Finding], plugin: &plugin::Plugin) {
    let mut roots = vec![plugin.dir.display().to_string()];
    match &plugin.program {
        plugin::Program::Native { exe } => roots.push(exe.display().to_string()),
        plugin::Program::Node { node, main } => {
            roots.push(node.display().to_string());
            roots.push(main.display().to_string());
        }
    }
    roots.push(std::env::temp_dir().display().to_string());
    // Longest first, so a root inside another is not left half replaced.
    roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
    for f in findings {
        f.message = scan::scrub(&f.message, &roots);
        scrub_value(&mut f.details, &roots);
    }
}

/// Every string in `v` scrubbed ([`scan::scrub`]).
fn scrub_value(v: &mut serde_json::Value, roots: &[String]) {
    match v {
        serde_json::Value::String(s) => *s = scan::scrub(s, roots),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|v| scrub_value(v, roots)),
        serde_json::Value::Object(m) => m.values_mut().for_each(|v| scrub_value(v, roots)),
        _ => {}
    }
}
