//! The static name tables (plan D, Decision 4): the only values a [`Name`] can hold besides
//! literals in code. Each table is a `&'static [&'static str]`; a value not in it reads as
//! `"other"` (except a media extension, which reads as absent). Drift tests keep them honest:
//! `CLI_COMMANDS`/`CLI_FLAGS` are generated from `fin`'s exports, which `fin` checks its parse
//! against; `finisherd` checks `RPC_METHODS` against its RPCs; `OP_KINDS` is `Op::NAMES` itself.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

use super::class::Name;
use super::names_cli_gen::{CLI_COMMAND_NAMES, CLI_FLAG_NAMES};
use super::payloads::Counts;

/// A closed list of names.
#[derive(Debug)]
pub struct NameTable {
    /// The table's own name (`"CLI_COMMANDS"`), for tests and messages.
    pub table: &'static str,
    entries: &'static [&'static str],
}

impl NameTable {
    /// A table; every entry must match [`super::class::NAME_PATTERN`], checked when the
    /// `static` is evaluated (a compile error).
    pub(crate) const fn new(table: &'static str, entries: &'static [&'static str]) -> NameTable {
        let mut i = 0;
        while i < entries.len() {
            assert!(
                super::class::is_valid_name(entries[i]),
                "a NameTable entry must match NAME_PATTERN"
            );
            i += 1;
        }
        NameTable { table, entries }
    }

    /// The table's [`Name`] for `s`, if it holds it.
    pub fn get(&self, s: &str) -> Option<Name> {
        self.entries()
            .iter()
            .find(|e| **e == s)
            .map(|e| Name::from_static(e))
    }

    /// [`NameTable::get`], or [`Name::OTHER`].
    pub fn get_or_other(&self, s: &str) -> Name {
        self.get(s).unwrap_or(Name::OTHER)
    }

    pub fn entries(&self) -> &'static [&'static str] {
        #[cfg(feature = "test-hooks")]
        if EMPTY_CLI_MIRROR.with(std::cell::Cell::get)
            && (std::ptr::eq(self, &CLI_COMMANDS) || std::ptr::eq(self, &CLI_FLAGS))
        {
            return &["other"];
        }
        self.entries
    }
}

#[cfg(feature = "test-hooks")]
thread_local! {
    /// [`empty_cli_mirror`].
    static EMPTY_CLI_MIRROR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// With `on`, [`CLI_COMMANDS`] and [`CLI_FLAGS`] read on this thread as if their generated
/// mirror were empty (nothing but `"other"`), so `fin`'s tests can show its exports never
/// consult them (arch D54 Task 6). Only in the test-only `test-hooks` build.
#[cfg(feature = "test-hooks")]
#[doc(hidden)]
pub fn empty_cli_mirror(on: bool) {
    EMPTY_CLI_MIRROR.with(|c| c.set(on));
}

/// `entries` then `"other"` (the value of a name not in the table).
const fn with_other<const N: usize>(entries: &[&'static str]) -> [&'static str; N] {
    let mut all = ["other"; N];
    let mut i = 0;
    while i < entries.len() {
        all[i] = entries[i];
        i += 1;
    }
    all
}

const CLI_COMMAND_ENTRIES: [&str; CLI_COMMAND_NAMES.len() + 1] = with_other(CLI_COMMAND_NAMES);
const CLI_FLAG_ENTRIES: [&str; CLI_FLAG_NAMES.len() + 1] = with_other(CLI_FLAG_NAMES);

/// `fin` commands by registry id (arch D54: the first shipped name, dotted; equal to the name
/// until a command is renamed after the first public release), plus `"other"` (`fin @<id>
/// <command>` is no registry command). Generated into `names_cli_gen.rs` from
/// `packages/contracts/registry.json` (`pnpm regen`, arch D54 Task 6): a new command is a row in
/// its feature module under `crates/fin/src/registry/`, never a line here.
pub static CLI_COMMANDS: NameTable = NameTable::new("CLI_COMMANDS", &CLI_COMMAND_ENTRIES);

/// `fin` long flag names, without the dashes, plus `"other"`. Generated into `names_cli_gen.rs`
/// from `packages/contracts/fin-flags.json` (`fin schema --flags`; `pnpm regen`).
pub static CLI_FLAGS: NameTable = NameTable::new("CLI_FLAGS", &CLI_FLAG_ENTRIES);

/// Media file extensions a [`super::class::PathRef`] may keep (lower case, no dot).
pub static MEDIA_EXTS: NameTable = NameTable::new(
    "MEDIA_EXTS",
    &[
        "aac", "aif", "aiff", "ass", "avi", "bmp", "cube", "flac", "gif", "heic", "jpeg", "jpg",
        "json", "lottie", "m2ts", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "mts", "mxf", "ogg",
        "opus", "otf", "png", "srt", "svg", "tif", "tiff", "ttf", "vtt", "wav", "webm", "webp",
        "woff", "woff2",
    ],
);

/// `eval.stats` keys: the three timed calls of `fin-node/src/eval.rs`.
pub static EVAL_KEYS: NameTable = NameTable::new(
    "EVAL_KEYS",
    &["eval.frame", "eval.audio", "fonts.plan", "other"],
);

/// Blob media types.
pub static MEDIA_TYPES: NameTable = NameTable::new(
    "MEDIA_TYPES",
    &[
        "image/webp",
        "image/png",
        "audio/opus",
        "audio/wav",
        "application/json",
        "other",
    ],
);

/// Op kinds (`log.commit.ops`): `fin-core`'s own op names.
pub static OP_KINDS: NameTable = NameTable::new("OP_KINDS", crate::ops::Op::NAMES);

pub use super::names_details::{DETAIL_KEYS, REDACTED_DETAIL, SECRET_DETAIL_KEYS, detail_names};

pub use super::agent_names::{
    AGENT_HARNESSES, AGENT_MODELS, AGENT_PROVIDERS, AGENT_ROLES, AGENT_TOOLS, AGENT_TRIGGERS,
    AGENT_UPSTREAMS, AGENT_WEIGHTS, APPROVAL_KINDS, MAX_TOOL_COMMANDS, agent_upstream,
    cli_commands_capped,
};
pub(crate) use super::agent_names::{
    stored_agent_tool, stored_approval_kind, stored_cli_commands, stored_harness, stored_trigger,
    stored_weights,
};
pub use super::names_rpc::RPC_METHODS;

pub use super::plugin_names::{
    ANALYZERS, BUNDLED_PLUGINS, LANGUAGES, MODELS, PLUGIN_ACTIONS, PLUGIN_METHOD_FAMILIES,
    bundled_analyzer_name, bundled_model_name, bundled_plugin_name,
};

/// Every table, for the pattern test.
pub static TABLES: &[&NameTable] = &[
    &CLI_COMMANDS,
    &CLI_FLAGS,
    &RPC_METHODS,
    &MEDIA_EXTS,
    &EVAL_KEYS,
    &MEDIA_TYPES,
    &OP_KINDS,
    &DETAIL_KEYS,
    &AGENT_PROVIDERS,
    &AGENT_MODELS,
    &AGENT_ROLES,
    &AGENT_TOOLS,
    &AGENT_UPSTREAMS,
    &AGENT_HARNESSES,
    &AGENT_WEIGHTS,
    &AGENT_TRIGGERS,
    &APPROVAL_KINDS,
    &super::names_jobs::JOB_KINDS,
    &super::names_jobs::WORKER_FAMILIES,
    &super::names_jobs::SIGNALS,
    &super::names_media::MEDIA_CODECS,
    &super::names_media::MEDIA_BACKENDS,
    &super::names_media::MEDIA_PROFILES,
    &super::names_media::MEDIA_AUDIO_CODECS,
    &BUNDLED_PLUGINS,
    &PLUGIN_ACTIONS,
    &PLUGIN_METHOD_FAMILIES,
    &ANALYZERS,
    &MODELS,
    &LANGUAGES,
];

// `deserialize_with` helpers: a `Name` field reads through its table.

fn one<'de, D: Deserializer<'de>>(d: D, t: &NameTable) -> Result<Name, D::Error> {
    Ok(t.get_or_other(&String::deserialize(d)?))
}

fn many<'de, D: Deserializer<'de>>(d: D, t: &NameTable) -> Result<Vec<Name>, D::Error> {
    let raw = Vec::<String>::deserialize(d)?;
    Ok(raw.iter().map(|s| t.get_or_other(s)).collect())
}

fn counts<'de, D: Deserializer<'de>>(d: D, t: &NameTable) -> Result<Counts<Name>, D::Error> {
    let raw = BTreeMap::<String, u64>::deserialize(d)?;
    let mut out: BTreeMap<Name, u64> = BTreeMap::new();
    for (k, n) in raw {
        *out.entry(t.get_or_other(&k)).or_default() += n;
    }
    Ok(Counts(out))
}

macro_rules! table_fns {
    ($helper:ident -> $out:ty: $($f:ident => $table:ident),* $(,)?) => {$(
        pub fn $f<'de, D: Deserializer<'de>>(d: D) -> Result<$out, D::Error> {
            $helper(d, &$table)
        }
    )*};
}

table_fns!(one -> Name:
    cli_command => CLI_COMMANDS,
    rpc_method => RPC_METHODS,
    eval_key => EVAL_KEYS,
    media_type => MEDIA_TYPES,
    agent_provider => AGENT_PROVIDERS,
    agent_model => AGENT_MODELS,
    agent_tool => AGENT_TOOLS,
    bundled_plugin => BUNDLED_PLUGINS,
    plugin_action => PLUGIN_ACTIONS,
    plugin_method_family => PLUGIN_METHOD_FAMILIES,
    analyzer => ANALYZERS,
    model => MODELS,
    language => LANGUAGES,
);
table_fns!(many -> Vec<Name>: cli_flags => CLI_FLAGS, detail_keys => DETAIL_KEYS);
table_fns!(counts -> Counts<Name>: op_counts => OP_KINDS);

/// A session's role as `finisherd` sends it: its qualified id (8J Task 5), or a bare local name
/// (a session recorded before agent 0022, when only the bundled roles existed). A bundled role
/// (`@finisher/agents:<name>`) is its table name; any other qualified id is `other`, whatever its
/// local name, so a person's own `critic` is never counted as the bundled one (plugins-first-class
/// §3.2).
pub fn agent_role<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    let raw = String::deserialize(d)?;
    Ok(match raw.split_once(':') {
        Some((pack, local)) if pack == super::agent_names::BUNDLED_ROLES_PACK => {
            AGENT_ROLES.get_or_other(local)
        }
        Some(_) => Name::OTHER,
        None => AGENT_ROLES.get_or_other(&raw),
    })
}

fn one_opt<'de, D: Deserializer<'de>>(d: D, t: &NameTable) -> Result<Option<Name>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(|s| t.get_or_other(&s)))
}

table_fns!(one_opt -> Option<Name>:
    cli_command_opt => CLI_COMMANDS,
    agent_provider_opt => AGENT_PROVIDERS,
    agent_upstream_opt => AGENT_UPSTREAMS,
);

/// A media extension: kept only when `MEDIA_EXTS` holds it (lower-cased), else absent.
pub fn media_ext_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Name>, D::Error> {
    let raw = Option::<String>::deserialize(d)?;
    Ok(raw.and_then(|e| MEDIA_EXTS.get(&e.to_ascii_lowercase())))
}
