//! The plugin name tables (sub-project 8 spec §11): the bundled plugins and the
//! `plugin.lifecycle` actions, re-exported by [`super::names`].

use super::class::Name;
use super::names::NameTable;

/// Bundled plugins (sub-project 8 spec §11): the ids of the plugins the app ships, without
/// the leading `@` (a [`Name`] starts with a letter). `fin-node`'s compiled-in
/// `BUNDLED_PLUGINS` list (8A Task 10) must be a subset; any other plugin is a keyed `Hashed`.
pub static BUNDLED_PLUGINS: NameTable = NameTable::new(
    "BUNDLED_PLUGINS",
    &[
        "finisher/agents",
        "finisher/captions-basic",
        "finisher/formats",
        "finisher/speech",
    ],
);

/// Bundled analyzers (sub-project 8C Decision 26): the qualified id `@<plugin>:<analyzer>`
/// with the `@` dropped and `:` written `/`. An analyzer is a [`Name`] only when its plugin is
/// in [`BUNDLED_PLUGINS`] and it is listed here, else a keyed `Hashed`.
pub static ANALYZERS: NameTable = NameTable::new("ANALYZERS", &["finisher/speech/speech"]);

/// Bundled models (8C Decision 26), by manifest id. A model is a [`Name`] only when its
/// declaring plugin is in [`BUNDLED_PLUGINS`] and it is listed here, else a keyed `Hashed`
/// (a registry plugin declaring `silero-vad` is hashed).
pub static MODELS: NameTable = NameTable::new(
    "MODELS",
    &[
        "silero-vad",
        "parakeet-tdt-0.6b-v2",
        "whisper-large-v3-turbo",
        "wav2vec2-base-960h",
        "finisher/boundary-start",
    ],
);

/// Analysis languages (8C Decision 26): the primary subtags the bundled speech analyzer
/// supports, and `und` (not yet known). Any other tag reads as `other`.
pub static LANGUAGES: NameTable =
    NameTable::new("LANGUAGES", &["en", "uk", "de", "es", "fr", "pt", "und"]);

/// `plugin.lifecycle` actions (sub-project 8 spec §11).
pub static PLUGIN_ACTIONS: NameTable = NameTable::new(
    "PLUGIN_ACTIONS",
    &[
        "plan",
        "install",
        "update",
        "downgrade",
        "remove",
        "enable",
        "disable",
        "revoke",
    ],
);

/// The method families `plugin.stats` counts per plugin (sp8b Task 15): the host API's
/// namespaces (`project.snapshot` → `project`, `net.fetch` → `net`, `log`), `command` for
/// `plugin.command` jobs, `other` for any other name.
pub static PLUGIN_METHOD_FAMILIES: NameTable = NameTable::new(
    "PLUGIN_METHOD_FAMILIES",
    &["command", "project", "net", "log"],
);

/// The [`BUNDLED_PLUGINS`] name of plugin id `@publisher/name`, if the table lists it.
pub fn bundled_plugin_name(id: &str) -> Option<Name> {
    id.strip_prefix('@')
        .and_then(|rest| BUNDLED_PLUGINS.get(rest))
}

/// The [`ANALYZERS`] name of analyzer `analyzer` of plugin `plugin_id` (`@publisher/name`),
/// when the plugin is bundled and the analyzer listed.
pub fn bundled_analyzer_name(plugin_id: &str, analyzer: &str) -> Option<Name> {
    bundled_plugin_name(plugin_id)?;
    ANALYZERS.get(&format!("{}/{analyzer}", plugin_id.strip_prefix('@')?))
}

/// The [`MODELS`] name of model `model` declared by plugin `plugin_id`, when the plugin is
/// bundled and the model listed.
pub fn bundled_model_name(plugin_id: &str, model: &str) -> Option<Name> {
    bundled_plugin_name(plugin_id)?;
    MODELS.get(model)
}
