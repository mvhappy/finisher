//! The settings edits' `resolved` parts and `style ls` (arch D54 outputs, #325 Task 4b):
//! `param`, `keyframe`, `effect`, `mask`, `caption` and `style`. A caption's or a style's
//! write carries `fonts`, the pins the server planned for it (plan 4C Decision 35). Values of
//! the project model are `fin_core`'s types; a `ParamValue` (untagged by design) is a stored
//! type, typed by its reference and outside the conventions' member rules (#740).

use std::collections::BTreeMap;

use fin_core::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::item::out::resolved;

resolved! {
    /// The font pins a write's captions or styles need (`resolved.fonts` of one command, the
    /// document's `fonts` of a batch): `measured` false offline, where nothing is planned.
    FontsEcho {
        pub planned: Vec<PlannedPin>,
        #[serde(default)]
        pub notes: Option<Vec<fin_core::CoreError>>,
        #[serde(default)]
        pub measured: Option<bool>,
    }

    /// One planned `font.pin` op: its key and `fontSource` (`fin_core`'s `FontSource`).
    PlannedPin {
        pub op: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub key: Option<String>,
        pub font_source: fin_core::FontSource,
    }

    /// `param.set`: `value` is `fin_core`'s `ParamValue` (`null` for `--reset`).
    ParamSet {
        pub item: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::stored_or_null::<fin_core::ParamValue>")]
        pub value: Option<fin_core::ParamValue>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub unit: Option<String>,
    }

    /// `keyframe.set`: the key written (`null` when the commit cannot tell), `interp`
    /// `fin_core`'s `Interp`.
    KeyframeSet {
        pub item: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub key: Option<String>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::stored_or_null::<fin_core::ParamValue>")]
        pub value: Option<fin_core::ParamValue>,
        pub interp: fin_core::Interp,
    }

    /// `keyframe.remove`.
    KeyframeRemove {
        pub item: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub key: Option<String>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
    }

    /// `effect.add`: `params` are `fin_core`'s `ParamValue`s.
    EffectAdd {
        pub item: String,
        pub kind: String,
        pub effect: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub index: Option<u32>,
        #[schemars(extend("x-stored" = true))]
        pub params: BTreeMap<String, fin_core::ParamValue>,
    }

    /// `effect.remove`.
    EffectRemove {
        pub item: String,
        pub effect: String,
    }

    /// `effect.move`.
    EffectMove {
        pub item: String,
        pub effect: String,
        pub index: u32,
    }

    /// `mask.set`: `mask` is `fin_core`'s `Mask`.
    MaskSet {
        pub item: String,
        pub mask: fin_core::Mask,
    }

    /// `mask.remove`.
    MaskRemove {
        pub item: String,
    }

    /// `mask.add` (arch D47): `id` the entry's (`$mk` until applied), `spec` its
    /// `fin_core` `MaskSpec`.
    MaskAdd {
        pub item: String,
        pub id: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub index: Option<u32>,
        #[schemars(extend("x-stored" = true))]
        pub spec: fin_core::MaskSpec,
    }

    /// `mask.update`: entry `id`; `source` is `fin_core`'s `MaskSource`.
    MaskUpdate {
        pub item: String,
        pub id: String,
        #[schemars(extend("x-stored" = true))]
        pub source: fin_core::MaskSource,
    }

    /// `mask.move`: entry `id`.
    MaskMove {
        pub item: String,
        pub id: String,
        pub index: u32,
    }

    /// `mask.drop`: entry `id`.
    MaskDrop {
        pub item: String,
        pub id: String,
    }

    /// `caption.import`: the caption items made (`blocks` of them, overwriting), the words
    /// read and an SRT's warnings, or the transcript they came from.
    CaptionImport {
        pub track: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        pub style: String,
        pub words: usize,
        pub items: Vec<String>,
        pub mode: String,
        pub blocks: usize,
        #[serde(default)]
        pub warnings: Option<Vec<SrtWarning>>,
        /// `--from-transcript` (8C Task 20a): the clip and the transcript's words imported.
        #[serde(default)]
        pub from_transcript: Option<super::super::transcript::out::FromTranscript>,
        /// `noop` when the clip shows no word (nothing imported).
        #[serde(default)]
        pub outcome: Option<String>,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// A cue an SRT import read leniently, in the one warning shape (#571): `details.line`.
    SrtWarning {
        pub code: String,
        pub message: String,
        pub details: SrtWarningDetails,
    }

    /// Where an SRT warning's cue starts.
    SrtWarningDetails {
        pub line: usize,
    }

    /// `caption.set-text`: the caption's word count after it.
    CaptionSetText {
        pub item: String,
        pub text: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub words: Option<usize>,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// `caption.split`: the right part's id.
    CaptionSplit {
        pub item: String,
        pub word: u32,
        pub id: String,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// `caption.merge`.
    CaptionMerge {
        pub item: String,
        pub with: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub words: Option<usize>,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// `caption.style`: `overrides` (`ParamValue`s) as set, `{}` for `--clear`, `null` kept.
    CaptionStyle {
        pub item: String,
        pub style: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        #[schemars(extend("x-stored" = true))]
        pub overrides: Option<BTreeMap<String, fin_core::ParamValue>>,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// `style.add`: the style, what it was copied from (`pack`, a pack's; `origin`, the preset
    /// or pack style a copy records, with its copied `safeArea`, #316) and its font key.
    StyleAdd {
        pub style: String,
        pub name: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub from: Option<String>,
        #[schemars(extend("x-stored" = true))]
        pub set: BTreeMap<String, fin_core::ParamValue>,
        #[serde(default)]
        pub safe_area: Option<fin_core::SafeArea>,
        #[serde(default)]
        pub origin: Option<String>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub font: Option<String>,
        #[serde(default)]
        pub pack: Option<StylePack>,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// The pack a `style.add --from @pub/pack:name` copied from, as the registry names it.
    StylePack {
        pub id: String,
        pub version: String,
        pub name: String,
    }

    /// `style.set`: `value` a `ParamValue` (a `safeArea`'s as written), the style's copied
    /// `safeArea` and `font` key after it.
    StyleSet {
        pub style: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::stored_or_null::<fin_core::ParamValue>")]
        pub value: Option<fin_core::ParamValue>,
        #[serde(default)]
        pub safe_area: Option<fin_core::SafeArea>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub font: Option<String>,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// `style.remove`.
    StyleRemove {
        pub style: String,
        #[serde(default)]
        pub fonts: Option<FontsEcho>,
    }

    /// `fin style ls`: the presets and the project's styles.
    StyleLsOutput {
        pub rev: u64,
        pub presets: Vec<StyleLine>,
        pub styles: Vec<StyleLine>,
    }

    /// One style: its font key (and whether the project pins it), size, safe zone and line
    /// limits; `captions` using it, for a project style.
    StyleLine {
        pub id: String,
        pub name: String,
        pub font: String,
        pub pinned: bool,
        pub size: f64,
        pub safe_zone: String,
        pub max_chars: u32,
        pub max_lines: u32,
        #[serde(default)]
        pub safe_area: Option<fin_core::SafeArea>,
        #[serde(default)]
        pub origin: Option<String>,
        #[serde(default)]
        pub captions: Option<Vec<String>>,
    }
}
