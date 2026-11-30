//! The host's closed media-type table (plan 8L Decision 2): the types a file command may accept
//! or produce, each with its file extensions. An extension is lowercase without a dot and maps to
//! exactly one type, so the host can tell a file's type from its name (an import's input, an
//! export's output) with no sniffing. A type not here is `PLUGIN_MANIFEST_INVALID {reason:
//! mediaType}`; a new type is a new row (a host change, never a plugin's).

/// `(media type, extensions)`, every row distinct in both.
pub const MEDIA_TYPES: &[(&str, &[&str])] = &[
    // Subtitles and captions.
    ("text/vtt", &["vtt"]),
    ("application/x-subrip", &["srt"]),
    ("text/x-ssa", &["ass", "ssa"]),
    // Edit interchange.
    ("text/x-edl", &["edl"]),
    ("application/x-fcpxml", &["fcpxml"]),
    ("application/x-otio+json", &["otio"]),
    ("application/x-aaf", &["aaf"]),
    // Media.
    ("video/mp4", &["mp4", "m4v"]),
    ("video/quicktime", &["mov"]),
    ("video/webm", &["webm"]),
    ("audio/wav", &["wav"]),
    ("audio/flac", &["flac"]),
    ("audio/mpeg", &["mp3"]),
    ("image/png", &["png"]),
    ("image/jpeg", &["jpg", "jpeg"]),
    // Data.
    ("application/json", &["json"]),
    ("text/csv", &["csv"]),
    ("text/plain", &["txt"]),
];

/// Whether `t` is a row of [`MEDIA_TYPES`] (compared exactly: the table is lowercase).
pub fn is_media_type(t: &str) -> bool {
    extensions(t).is_some()
}

/// The extensions of media type `t`, when it is in the table.
pub fn extensions(t: &str) -> Option<&'static [&'static str]> {
    MEDIA_TYPES
        .iter()
        .find(|(name, _)| *name == t)
        .map(|(_, exts)| *exts)
}

/// The media type whose extensions include `ext` (lowercase, no dot), when one does.
pub fn type_of_extension(ext: &str) -> Option<&'static str> {
    MEDIA_TYPES
        .iter()
        .find(|(_, exts)| exts.contains(&ext))
        .map(|(name, _)| *name)
}
