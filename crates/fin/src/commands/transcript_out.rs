//! The transcript commands' answers (arch D54 outputs; plan 8C Task 20a): `transcript show`, the
//! paper edits' and `caption resync`'s `resolved` parts, and the answer of a transcript builder
//! that changes nothing ([`EditOrNoop`]: `kind: noop`, owner question 8 (a)). fin-core's echoes
//! (`WordEcho`, a paper edit's removed pieces) are renamed to the output conventions' one type
//! per key (`transcript::words_out`): `fromWord`/`toWord` for a range's words, `span` for its
//! timeline span.

use fin_core::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::analysis::out::{Making, RunReply};
use super::super::edit::out::{Committed, Planned};
use super::super::item::out::resolved;

/// `fin transcript show`: the words shown (`state: ready`) or, with `--no-wait` and none cached,
/// the analysis started (`state: making`, the run's answer: its `job`, or the `models` it
/// downloads first).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TranscriptShowAnswer {
    Shown(TranscriptShowOutput),
    Making(RunReply<Making>),
}

/// The one `state` of a transcript shown.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Shown {
    Ready,
}

/// A transcript builder's answer: the commit, `noop` (nothing to change: no commit, no record;
/// `rev` the head as read), or with `--dry-run` the plan; `kind` says which.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    bound(deserialize = "R: Deserialize<'de>")
)]
pub enum EditOrNoop<R> {
    Committed(Committed<R>),
    Noop(Noop<R>),
    Planned(Planned<R>),
}

/// Nothing to change: the head as read and what the command resolved.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    bound(deserialize = "R: Deserialize<'de>")
)]
pub struct Noop<R> {
    pub rev: u64,
    pub resolved: R,
}

resolved! {
    /// `fin transcript show` (`state: ready`): the transcript's ref, analyzer and models, the clip (`null` for an
    /// asset) and asset it is of, the words shown (`shown`, `null` for none; `lines`, one per
    /// word) and `next`, the range of the words past this page (`null` after the last).
    TranscriptShowOutput {
        pub state: Shown,
        pub rev: u64,
        pub artifact: String,
        pub analyzer: String,
        pub analyzer_version: String,
        pub language: String,
        /// The models it was made with (fin-core's `TranscriptModels`; `models` is a list
        /// elsewhere).
        pub made_with: Models,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub clip: Option<String>,
        pub asset: String,
        pub word_count: u64,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub shown: Option<String>,
        pub lines: Vec<ShownWord>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub next: Option<String>,
    }

    /// The models a transcript was made with (fin-core's `TranscriptModels`).
    Models {
        pub asr: String,
        pub aligner: String,
        pub corrector: String,
    }

    /// One word shown: its index in the transcript (`w:<w>`), its text (paths scrubbed), its
    /// source span in milliseconds and, for a clip, its `span` on the timeline; `filler` when it
    /// is one.
    ShownWord {
        pub w: u32,
        pub text: String,
        pub source_ms: [u64; 2],
        #[serde(default)]
        pub span: Option<[Rational; 2]>,
        #[serde(default)]
        pub filler: Option<bool>,
    }

    /// `transcript.cut` and `transcript.keep`: the clip, the mode, each range as resolved, each
    /// removed piece (`cuts`), the transcript read and, when there are any, the caption tracks
    /// the edit left behind (`leftBehind`, #728 O4); `outcome: noop` when nothing is removed.
    PaperEdit {
        pub clip: String,
        pub mode: String,
        pub ranges: Vec<Words>,
        pub cuts: Vec<Cut>,
        pub artifact: String,
        #[serde(default)]
        pub left_behind: Option<Vec<LeftBehind>>,
        #[serde(default)]
        pub outcome: Option<String>,
    }

    /// A caption track the paper edit left behind (#728 O4): no member of the edit is on it and
    /// it holds captions citing the transcript read; `captions` are those ending after the first
    /// removed piece starts, which may no longer match (by the artifact they cite, not by clip:
    /// fin-core `compose::paper_edit`). The edit never moves them.
    LeftBehind {
        pub track: String,
        pub captions: Vec<String>,
    }

    /// Words `fromWord` to `toWord` (inclusive) as resolved (fin-core's `WordEcho`): their text (one
    /// space between words), source span in milliseconds and, for a clip, timeline `span`.
    Words {
        pub from_word: u32,
        pub to_word: u32,
        pub text: String,
        pub source_ms: [u64; 2],
        #[serde(default)]
        pub span: Option<[Rational; 2]>,
    }

    /// A removed piece: its words, `fromWord` to `toWord`, and its `span` on the timeline.
    Cut {
        pub from_word: u32,
        pub to_word: u32,
        pub span: [Rational; 2],
    }

    /// `caption.resync`: each caption's resync; `outcome: noop` when none changes.
    CaptionResync {
        pub captions: Vec<Resynced>,
        #[serde(default)]
        pub outcome: Option<String>,
        /// The font pins the server planned for the new words.
        #[serde(default)]
        pub fonts: Option<super::super::caption::out::FontsEcho>,
    }

    /// A caption resynced: the transcript it now cites (`artifact`), the one it cited (`from`),
    /// whether its words were remapped by time and the words it now holds; `outcome: noop` when
    /// it did not change. A caption with no source (a merged one, #728) is skipped: only `item`,
    /// `outcome: noop` and `reason: noSource`.
    Resynced {
        pub item: String,
        #[serde(default)]
        pub artifact: Option<String>,
        #[serde(default)]
        pub from: Option<String>,
        #[serde(default)]
        pub remapped: Option<bool>,
        #[serde(default)]
        pub range: Option<Words>,
        #[serde(default)]
        pub outcome: Option<String>,
        /// Why a caption was skipped: `noSource`.
        #[serde(default)]
        pub reason: Option<String>,
    }

    /// `caption.import --from-transcript`: the clip, the transcript read and the words imported
    /// (`null` when the clip shows none).
    FromTranscript {
        pub clip: String,
        pub artifact: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub range: Option<Words>,
    }
}

/// `fin transcript cut|keep`.
pub type PaperOutput = EditOrNoop<PaperEdit>;
/// `fin caption resync`.
pub type ResyncOutput = EditOrNoop<CaptionResync>;
