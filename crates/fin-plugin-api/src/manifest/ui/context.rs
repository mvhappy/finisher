//! Host context and live sources (first-class spec §5.4, §5.13; plan 8K Decision 3): two closed
//! path tables, owned here.
//!
//! **Host context** is what a `when` clause, a binding and a `ui.render` job's `context` may
//! read: settled values the client evaluates without a plugin process. **Live sources** tick at
//! frame or meter rate and are only drawn: a `progress`, `meter` or `text` element may bind one,
//! and nothing else may name one. They never enter host-supplied context, a binding's resolved
//! arguments, `ui.render`'s inputs (its `context` or a dependency that reruns it) or any job
//! payload the host builds (fc §5.13, revision 17's enforceable boundary).
//!
//! Path grammar, segment by segment (each `<…>` below):
//! - `<kind>` of `jobs.<kind>.progress`: a job kind, dot-separated `[a-z][A-Za-z0-9]*` segments
//!   (`media.render`);
//! - `<kind>` of `artifact.<kind>.present`: an artifact kind as `ArtifactKind::parse` reads one,
//!   a built-in's name (`scenes`) or a pack's `@<publisher>/<name>:<kind>`;
//! - `<key>` of `settings.<key>`: one of the plugin's settings keys, dot-separated
//!   `[a-z][A-Za-z0-9]*` segments;
//! - `slot.<qualified><pointer>`: a qualified slot `@<publisher>/<name>:<slot>` and an optional
//!   RFC 6901 pointer into its value, written straight after it with no separator, since a
//!   pointer starts with `/` (`slot.@acme/look:grade/levels/0`); the pointer is the one a
//!   path-level `slot.set` takes (fc §3.7);
//! - `<track|master>` of `audio.levels.<track|master>`: a track id (`t3`, `t3_7kq3`) or `master`.

use fin_core::analysis::ArtifactKind;
use fin_core::ids::{IdKind, parse_id};

use crate::manifest::PluginId;

/// The host-context paths, as the spec writes them.
pub const CONTEXT_PATHS: &[&str] = &[
    "selection.kinds",
    "selection.count",
    "selection.ids",
    "playhead",
    "project.id",
    "branch.id",
    "jobs.<kind>.progress",
    "artifact.<kind>.present",
    "settings.<key>",
    "slot.<qualified><pointer>",
];

/// Host-context paths that carry ids only (fc §5.5: menu entry `args` may bind only these).
pub const CONTEXT_ID_PATHS: &[&str] = &["selection.ids", "project.id", "branch.id"];

/// Whether `path` is one of [`CONTEXT_ID_PATHS`].
pub fn is_context_id_path(path: &str) -> bool {
    CONTEXT_ID_PATHS.contains(&path)
}

/// The live sources, as the spec writes them.
pub const LIVE_SOURCES: &[&str] = &[
    "transport.time",
    "transport.playing",
    "audio.levels.<track|master>",
    "job.progress",
    "render.progress",
];

/// Which table a path is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathClass {
    /// Host context: readable by expressions and bindings.
    Context,
    /// A live source: drawn by `progress`, `meter` and `text` only.
    Live,
}

/// The table `path` is in; `None` for a path in neither.
pub fn classify(path: &str) -> Option<PathClass> {
    if is_context(path) {
        Some(PathClass::Context)
    } else if is_live(path) {
        Some(PathClass::Live)
    } else {
        None
    }
}

fn is_context(p: &str) -> bool {
    const FIXED: &[&str] = &[
        "selection.kinds",
        "selection.count",
        "selection.ids",
        "playhead",
        "project.id",
        "branch.id",
    ];
    if FIXED.contains(&p) {
        return true;
    }
    if let Some(kind) = p
        .strip_prefix("jobs.")
        .and_then(|r| r.strip_suffix(".progress"))
    {
        return dotted(kind);
    }
    if let Some(kind) = p
        .strip_prefix("artifact.")
        .and_then(|r| r.strip_suffix(".present"))
    {
        return ArtifactKind::parse(kind).is_ok();
    }
    if let Some(key) = p.strip_prefix("settings.") {
        return dotted(key);
    }
    if let Some(rest) = p.strip_prefix("slot.") {
        return slot_target(rest);
    }
    false
}

fn is_live(p: &str) -> bool {
    if [
        "transport.time",
        "transport.playing",
        "job.progress",
        "render.progress",
    ]
    .contains(&p)
    {
        return true;
    }
    p.strip_prefix("audio.levels.")
        .is_some_and(|t| t == "master" || parse_id(t, IdKind::Track.prefix()).is_some())
}

/// `[a-z][A-Za-z0-9]*`.
pub(crate) fn segment(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b[0].is_ascii_lowercase() && b.iter().all(u8::is_ascii_alphanumeric)
}

/// One or more [`segment`]s joined by `.`.
pub(crate) fn dotted(s: &str) -> bool {
    s.split('.').all(segment)
}

/// `@<publisher>/<name>:<n>`, `<n>` `[a-z][A-Za-z0-9]{0,63}`: a pack's qualified kind or slot.
pub(crate) fn qualified(s: &str) -> bool {
    s.split_once(':').is_some_and(|(id, n)| {
        id.starts_with('@') && PluginId::parse(id).is_ok() && n.len() <= 64 && segment(n)
    })
}

/// `<qualified>` and an optional JSON pointer into the slot's value: the first `/` after the
/// `:` starts the pointer, since neither a slot name nor its `:` holds one.
pub(crate) fn slot_target(s: &str) -> bool {
    let colon = s.find(':').unwrap_or(s.len());
    let (q, pointer) = match s[colon..].find('/') {
        Some(i) => s.split_at(colon + i),
        None => (s, ""),
    };
    qualified(q) && json_pointer(pointer)
}

/// The plugin id of a [`slot_target`] (`@acme/look` of `@acme/look:grade/levels`).
pub(crate) fn slot_plugin(s: &str) -> Option<&str> {
    s.split_once(':').map(|(id, _)| id)
}

/// A JSON pointer: empty, or `/`-led segments whose `~` is `~0` or `~1`.
pub(crate) fn json_pointer(p: &str) -> bool {
    if p.is_empty() {
        return true;
    }
    p.starts_with('/')
        && p.split('/').skip(1).all(|seg| {
            let mut it = seg.chars();
            while let Some(c) = it.next() {
                if c == '~' && !matches!(it.next(), Some('0' | '1')) {
                    return false;
                }
            }
            true
        })
}
