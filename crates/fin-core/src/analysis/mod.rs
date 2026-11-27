//! Analysis artifacts (plan 8C Decisions 1–3, pl §3.9, §8.1, §8.3).
//!
//! Artifacts are **not project state**: they live in the host's analysis cache, keyed by the
//! recipe that made them. This module holds the pure, wasm32-clean types and functions every
//! side agrees on:
//!
//! - [`ArtifactRef`] (`ar:<kind>:<hex16>`) and [`ArtifactKind`]: a closed
//!   [`BuiltinArtifactKind`] or a pack's publisher-qualified kind (arch D47);
//! - the [`Recipe`] (portable [`RecipeSpec`], machine-local [`RecipeInput`] and
//!   [`RuntimeClass`]), its canonical JSON and its id (the first 16 hex digits of BLAKE3);
//! - the [`Transcript`] artifact (kv [`TRANSCRIPT_KV`]) and its validation;
//! - [`marks`], the windowed, decimated mark projections for overlays and the console;
//! - word addressing (Decision 4): [`WordRange`] (`w:<a>..w:<b>`), [`find_quote`] and the
//!   [`echo`] every resolution answers with.
//! - the analysis cache's wire values ([`AnalysisEntry`], [`AnalysisCacheStatus`], …; the cache
//!   itself is `fin-node`'s).
//!
//! No op and no model field: a caption's `CaptionSource.artifact` stays a `String` carrying an
//! [`ArtifactRef`]'s text (pl §3.9).

mod artifact;
mod cache;
mod kind;
mod language;
mod marks;
mod recipe;
mod transcript;
mod words;

pub use artifact::ArtifactRef;
pub use cache::{AnalysisCacheStatus, AnalysisCommitted, AnalysisEntry, AnalysisGcResult};
pub use kind::{
    ArtifactKind, BuiltinArtifactKind, RESERVED_DEVICE_NAMES, decode_pack_kind_dir,
    encode_pack_kind_dir, is_device_name, pack_kind_name_ok, plugin_id_ok,
};
pub use language::{canonical_language, language_tag_ok};
pub use marks::{Mark, MarkSet, Marks, RESERVED_MARK_SETS, marks};
pub use recipe::{
    FeedRef, Provider, Recipe, RecipeInput, RecipeSpec, RuntimeClass, canonical_json,
};
pub use transcript::{
    MAX_JSON_BYTES, MAX_WORD_BYTES, MAX_WORDS, Segment, Span, TRANSCRIPT_KV, TWord, Transcript,
    TranscriptModels, WordTiming, forbidden_char,
};
pub(crate) use words::invalid as range_invalid;
pub use words::{
    MAX_QUOTE_CANDIDATES, SourceRange, WordEcho, WordRange, check_range, clip_span, echo,
    find_quote, normalise, parse_words, words_within,
};

use schemars::SchemaGenerator;

/// Names this module's wire types in a schema generator (`fin-store`'s `export_schema`, so
/// `@finisher/core-types` carries them).
pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<BuiltinArtifactKind>();
    g.subschema_for::<ArtifactKind>();
    g.subschema_for::<ArtifactRef>();
    g.subschema_for::<Provider>();
    g.subschema_for::<FeedRef>();
    g.subschema_for::<RecipeSpec>();
    g.subschema_for::<RecipeInput>();
    g.subschema_for::<RuntimeClass>();
    g.subschema_for::<Recipe>();
    g.subschema_for::<WordTiming>();
    g.subschema_for::<TWord>();
    g.subschema_for::<Segment>();
    g.subschema_for::<Span>();
    g.subschema_for::<TranscriptModels>();
    g.subschema_for::<Transcript>();
    g.subschema_for::<MarkSet>();
    g.subschema_for::<Mark>();
    g.subschema_for::<Marks>();
    g.subschema_for::<WordRange>();
    g.subschema_for::<WordEcho>();
    g.subschema_for::<AnalysisEntry>();
    g.subschema_for::<AnalysisCommitted>();
    g.subschema_for::<AnalysisCacheStatus>();
    g.subschema_for::<AnalysisGcResult>();
}
