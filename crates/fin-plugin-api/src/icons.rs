//! The host's closed icon name table (first-class spec §3.8, §5.3; plan 8K Task 5, Decided here #2).
//!
//! Plugins name icons by these identifiers; the host maps them to its own vector glyphs. Marked
//! `preview` ([`ICONS_STABILITY`]) like every UI table (fc §3.14, owner decision Q6): sub-project 9
//! may extend or adjust the seeded set in a minor before promotion.

use crate::contribution::Stability;

/// Stability of the host icon table: `preview` until promoted by a recorded decision (fc §3.14).
pub const ICONS_STABILITY: Stability = Stability::Preview;

/// The closed set of host icon names (sorted, lowercase kebab-case).
pub const HOST_ICONS: &[&str] = &[
    "alert",
    "bookmark",
    "bot",
    "camera",
    "captions",
    "check",
    "clock",
    "code",
    "contrast",
    "copy",
    "crop",
    "cut",
    "download",
    "external-link",
    "eye",
    "eye-off",
    "file",
    "film",
    "filter",
    "flag",
    "folder",
    "image",
    "import",
    "info",
    "layers",
    "layout",
    "link",
    "lock",
    "mic",
    "minus",
    "move",
    "music",
    "palette",
    "panel-bottom",
    "panel-left",
    "panel-right",
    "paste",
    "pause",
    "pin",
    "play",
    "plug",
    "plus",
    "redo",
    "refresh",
    "save",
    "scissors",
    "search",
    "settings",
    "share",
    "skip-back",
    "skip-forward",
    "sliders",
    "sparkles",
    "split",
    "star",
    "stop",
    "tag",
    "terminal",
    "text",
    "trash",
    "trim",
    "type",
    "undo",
    "unlock",
    "upload",
    "video",
    "volume",
    "volume-off",
    "wand",
    "waveform",
    "x",
];

/// Whether `name` is in [`HOST_ICONS`].
pub fn is_host_icon(name: &str) -> bool {
    HOST_ICONS.contains(&name)
}
